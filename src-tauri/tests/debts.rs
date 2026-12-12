use app_lib::db::Database;
use app_lib::error::AppError;
use app_lib::services::auth::{self, SecurityState};
use app_lib::services::contacts::ContactInput;
use app_lib::services::crypto;
use app_lib::services::customers;
use app_lib::services::debts::{self, DebtInput};
use app_lib::services::guarantors;
use sqlx::{Row, SqliteConnection};
use tempfile::TempDir;

const TEST_KEY: [u8; 32] = [9u8; 32];

async fn test_database() -> (TempDir, Database) {
    let temp_dir = tempfile::tempdir().expect("create temporary directory");
    let path = temp_dir.path().join("test.db");
    let database = Database::connect(&path)
        .await
        .expect("connect test database");
    (temp_dir, database)
}

fn security_state() -> SecurityState {
    SecurityState::new(TEST_KEY.to_vec())
}

async fn setup_admin(database: &Database, state: &SecurityState) {
    auth::setup(
        database,
        state,
        "correct-horse-battery".to_string(),
        "Owner".to_string(),
    )
    .await
    .expect("set up administrator");
}

async fn create_customer(database: &Database, state: &SecurityState, name: &str) -> String {
    customers::create(
        database,
        state,
        ContactInput {
            name: name.to_string(),
            phone: None,
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create customer")
    .id
}

async fn create_guarantor(database: &Database, state: &SecurityState, name: &str) -> String {
    guarantors::create(
        database,
        state,
        ContactInput {
            name: name.to_string(),
            phone: None,
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create guarantor")
    .id
}

fn debt_input(customer_id: &str, original_amount_cents: i64, debt_date: &str) -> DebtInput {
    DebtInput {
        customer_id: customer_id.to_string(),
        description: Some("Tuition".to_string()),
        original_amount_cents,
        debt_date: debt_date.to_string(),
        due_date: None,
        notes: None,
        guarantor_ids: Vec::new(),
    }
}

fn date_after(days: i64) -> String {
    let today = chrono::NaiveDate::parse_from_str(&crypto::business_date(), "%Y-%m-%d")
        .expect("parse business date");
    (today + chrono::Duration::days(days))
        .format("%Y-%m-%d")
        .to_string()
}

#[allow(clippy::too_many_arguments)]
async fn seed_debt(
    database: &Database,
    customer_id: &str,
    debt_id: &str,
    description: Option<&str>,
    original_cents: i64,
    balance_cents: i64,
    debt_date: &str,
    due_date: Option<&str>,
    status: &str,
) {
    let customer_id = customer_id.to_string();
    let debt_id = debt_id.to_string();
    let description = description.map(str::to_string);
    let debt_date = debt_date.to_string();
    let due_date = due_date.map(str::to_string);
    let recorded_business_date = debt_date.clone();
    let status = status.to_string();
    let created_at = format!("{debt_date}T00:00:00Z");

    database
        .write_session::<(), _>(move |connection: &mut SqliteConnection| {
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'new', ?, NULL, NULL, ?, ?)",
                )
                .bind(&debt_id)
                .bind(&customer_id)
                .bind(&description)
                .bind(original_cents)
                .bind(balance_cents)
                .bind(&debt_date)
                .bind(&due_date)
                .bind(&status)
                .bind(&recorded_business_date)
                .bind(&created_at)
                .bind(&created_at)
                .execute(&mut *connection)
                .await?;

                if balance_cents < original_cents {
                    sqlx::query(
                        "INSERT INTO financial_adjustments (id, debt_id, type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at) \
                         VALUES (?, ?, 'decrease', ?, 'Seeded balance adjustment', ?, ?, 'Administrator', ?, ?)",
                    )
                    .bind(format!("adjustment-{debt_id}"))
                    .bind(&debt_id)
                    .bind(original_cents - balance_cents)
                    .bind(original_cents)
                    .bind(balance_cents)
                    .bind(&debt_date)
                    .bind(&created_at)
                    .execute(&mut *connection)
                    .await?;
                }

                Ok(())
            })
        })
        .await
        .expect("seed debt");
}

#[tokio::test]
async fn create_validates_amounts_dates_customer_and_guarantors() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Valid Customer").await;
    let guarantor_id = create_guarantor(&database, &state, "Valid Guarantor").await;
    let past = date_after(-30);

    for amount in [0, -1, debts::MAX_DEBT_CENTS + 1] {
        let result =
            debts::create(&database, &state, debt_input(&customer_id, amount, &past)).await;
        assert!(
            matches!(result, Err(AppError::Validation(_))),
            "amount {amount} should be rejected: {result:?}"
        );
    }

    let tomorrow = date_after(1);
    let result = debts::create(&database, &state, debt_input(&customer_id, 1000, &tomorrow)).await;
    assert!(matches!(result, Err(AppError::Validation(_))));

    let mut input = debt_input(&customer_id, 1000, &past);
    input.due_date = Some(date_after(-31));
    let result = debts::create(&database, &state, input).await;
    assert!(matches!(result, Err(AppError::Validation(_))));

    let archived_customer_id = create_customer(&database, &state, "Archived Customer").await;
    customers::archive(&database, &state, &archived_customer_id)
        .await
        .expect("archive customer");
    let result = debts::create(
        &database,
        &state,
        debt_input(&archived_customer_id, 1000, &past),
    )
    .await;
    assert!(matches!(result, Err(AppError::Conflict(_))));

    let archived_guarantor_id = create_guarantor(&database, &state, "Archived Guarantor").await;
    guarantors::archive(&database, &state, &archived_guarantor_id)
        .await
        .expect("archive guarantor");
    let mut input = debt_input(&customer_id, 1000, &past);
    input.guarantor_ids = vec![archived_guarantor_id];
    let result = debts::create(&database, &state, input).await;
    assert!(matches!(result, Err(AppError::Conflict(_))));

    let mut boundary = debt_input(&customer_id, 1000, &past);
    boundary.due_date = Some(past.clone());
    let boundary_debt = debts::create(&database, &state, boundary)
        .await
        .expect("due date equal to debt date is allowed");
    assert_eq!(boundary_debt.due_date.as_deref(), Some(past.as_str()));

    let mut input = debt_input(&customer_id, 1000, &past);
    input.due_date = Some(date_after(30));
    input.guarantor_ids = vec![guarantor_id];
    let debt = debts::create(&database, &state, input)
        .await
        .expect("create valid debt");
    assert_eq!(debt.status, "active");
    assert_eq!(debt.current_balance_cents, 1000);
    assert_eq!(debt.paid_cents, 0);
    assert!(!debt.overdue);
}

#[tokio::test]
async fn create_records_debt_event_audit_and_guarantor_links() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Event Customer").await;
    let first_guarantor = create_guarantor(&database, &state, "Alpha Guarantor").await;
    let second_guarantor = create_guarantor(&database, &state, "Beta Guarantor").await;
    let debt_date = date_after(-10);

    let mut input = debt_input(&customer_id, 2500, &debt_date);
    input.guarantor_ids = vec![
        first_guarantor.clone(),
        second_guarantor.clone(),
        first_guarantor.clone(),
    ];
    let debt = debts::create(&database, &state, input)
        .await
        .expect("create debt with links");
    assert_eq!(debt.guarantor_count, 2);

    let event = sqlx::query(
        "SELECT event_type, balance_effect_cents, balance_before_cents, balance_after_cents, business_date, activity_log_id \
         FROM financial_events WHERE debt_id = ?",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("read debt event");
    let event_type: String = event.try_get("event_type").expect("event type");
    let effect: i64 = event.try_get("balance_effect_cents").expect("effect");
    let before: i64 = event.try_get("balance_before_cents").expect("before");
    let after: i64 = event.try_get("balance_after_cents").expect("after");
    let event_date: String = event.try_get("business_date").expect("event date");
    let activity_log_id: String = event.try_get("activity_log_id").expect("activity log id");
    assert_eq!(event_type, "debt_created");
    assert_eq!(effect, 2500);
    assert_eq!(before, 0);
    assert_eq!(after, 2500);
    assert_eq!(event_date, debt_date);
    assert!(!activity_log_id.is_empty());

    let audit =
        sqlx::query("SELECT action, entity_type, entity_id FROM activity_logs WHERE id = ?")
            .bind(&activity_log_id)
            .fetch_one(database.pool())
            .await
            .expect("read debt audit");
    let action: String = audit.try_get("action").expect("action");
    let entity_type: String = audit.try_get("entity_type").expect("entity type");
    let entity_id: String = audit.try_get("entity_id").expect("entity id");
    assert_eq!(action, "debt_created");
    assert_eq!(entity_type, "debt");
    assert_eq!(entity_id, debt.id);

    let links: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM debt_guarantors WHERE debt_id = ?")
        .bind(&debt.id)
        .fetch_one(database.pool())
        .await
        .expect("count guarantor links");
    assert_eq!(links, 2);

    let profile = debts::get(&database, &state, &debt.id)
        .await
        .expect("load debt profile");
    assert_eq!(profile.guarantors.len(), 2);
    assert_eq!(profile.guarantors[0].name, "Alpha Guarantor");
    assert_eq!(profile.events.len(), 1);
    assert!(profile.adjustments.is_empty());
}

#[tokio::test]
async fn list_filters_status_due_search_and_customer() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_a = create_customer(&database, &state, "Customer A").await;
    let customer_b = create_customer(&database, &state, "Customer B").await;
    let debt_date = date_after(-60);
    let overdue_due = date_after(-30);
    let future_due = date_after(30);

    seed_debt(
        &database,
        &customer_a,
        "debt-overdue",
        Some("School fees"),
        1000,
        1000,
        &debt_date,
        Some(&overdue_due),
        "active",
    )
    .await;
    seed_debt(
        &database,
        &customer_a,
        "debt-no-due",
        Some("Rent"),
        2000,
        2000,
        &debt_date,
        None,
        "active",
    )
    .await;
    seed_debt(
        &database,
        &customer_a,
        "debt-paid",
        Some("Paid tuition"),
        3000,
        0,
        &debt_date,
        Some(&overdue_due),
        "paid",
    )
    .await;
    seed_debt(
        &database,
        &customer_a,
        "debt-cancelled",
        Some("Cancelled"),
        4000,
        0,
        &debt_date,
        None,
        "cancelled",
    )
    .await;
    seed_debt(
        &database,
        &customer_b,
        "debt-future",
        Some("Loan"),
        5000,
        5000,
        &debt_date,
        Some(&future_due),
        "active",
    )
    .await;

    let all = debts::list(&database, &state, None, Some("all".to_string()), None, None)
        .await
        .expect("list all debts");
    assert_eq!(all.len(), 5);

    let active = debts::list(&database, &state, None, None, None, None)
        .await
        .expect("list active debts");
    assert_eq!(active.len(), 3);

    let paid = debts::list(
        &database,
        &state,
        None,
        Some("paid".to_string()),
        None,
        None,
    )
    .await
    .expect("list paid debts");
    assert_eq!(paid.len(), 1);
    assert_eq!(paid[0].id, "debt-paid");

    let cancelled = debts::list(
        &database,
        &state,
        None,
        Some("cancelled".to_string()),
        None,
        None,
    )
    .await
    .expect("list cancelled debts");
    assert_eq!(cancelled.len(), 1);
    assert_eq!(cancelled[0].id, "debt-cancelled");

    let overdue = debts::list(
        &database,
        &state,
        None,
        None,
        Some("overdue".to_string()),
        None,
    )
    .await
    .expect("list overdue debts");
    assert_eq!(overdue.len(), 1);
    assert_eq!(overdue[0].id, "debt-overdue");
    assert!(overdue[0].overdue);

    let has_due = debts::list(
        &database,
        &state,
        None,
        None,
        Some("has_due_date".to_string()),
        None,
    )
    .await
    .expect("list debts with due dates");
    assert_eq!(has_due.len(), 2);

    let no_due = debts::list(
        &database,
        &state,
        None,
        None,
        Some("no_due_date".to_string()),
        None,
    )
    .await
    .expect("list debts without due dates");
    assert_eq!(no_due.len(), 1);
    assert_eq!(no_due[0].id, "debt-no-due");

    let by_description = debts::list(
        &database,
        &state,
        Some("school".to_string()),
        Some("all".to_string()),
        None,
        None,
    )
    .await
    .expect("search debt descriptions");
    assert_eq!(by_description.len(), 1);
    assert_eq!(by_description[0].id, "debt-overdue");

    let by_customer_name = debts::list(
        &database,
        &state,
        Some("customer a".to_string()),
        Some("all".to_string()),
        None,
        None,
    )
    .await
    .expect("search customer names");
    assert_eq!(by_customer_name.len(), 4);

    let customer_only = debts::list(
        &database,
        &state,
        None,
        Some("all".to_string()),
        None,
        Some(customer_a.clone()),
    )
    .await
    .expect("filter by customer");
    assert_eq!(customer_only.len(), 4);
}
