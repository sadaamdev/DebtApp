use app_lib::db::Database;
use app_lib::error::AppError;
use app_lib::services::auth::{self, SecurityState};
use app_lib::services::contacts::ContactInput;
use app_lib::services::crypto;
use app_lib::services::customers;
use app_lib::services::debts::{self, DebtInput, DebtUpdateInput};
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
async fn seed_payment(
    database: &Database,
    customer_id: &str,
    debt_id: &str,
    payment_id: &str,
    amount_cents: i64,
    previous_balance_cents: i64,
    new_balance_cents: i64,
    debt_balance_cents: i64,
    debt_status: &str,
) {
    let customer_id = customer_id.to_string();
    let debt_id = debt_id.to_string();
    let payment_id = payment_id.to_string();
    let allocation_id = format!("allocation-{payment_id}");
    let request_id = format!("request-{payment_id}");
    let debt_status = debt_status.to_string();
    let payment_date = crypto::business_date();
    let now = crypto::now_iso();

    database
        .write_session::<(), _>(move |connection: &mut SqliteConnection| {
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
                     VALUES (?, ?, ?, ?, ?, 'cash', NULL, NULL, NULL, 'imported', 'valid', NULL, ?, ?)",
                )
                .bind(&payment_id)
                .bind(&request_id)
                .bind(&customer_id)
                .bind(&payment_date)
                .bind(amount_cents)
                .bind(&now)
                .bind(&now)
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO payment_allocations (id, payment_id, debt_id, amount_cents, previous_balance_cents, new_balance_cents, created_at) \
                     VALUES (?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(&allocation_id)
                .bind(&payment_id)
                .bind(&debt_id)
                .bind(amount_cents)
                .bind(previous_balance_cents)
                .bind(new_balance_cents)
                .bind(&now)
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "UPDATE debts SET current_balance_cents = ?, status = ?, updated_at = ? WHERE id = ?",
                )
                .bind(debt_balance_cents)
                .bind(&debt_status)
                .bind(&now)
                .bind(&debt_id)
                .execute(&mut *connection)
                .await?;
                Ok(())
            })
        })
        .await
        .expect("seed payment");
}

async fn reverse_seeded_payment(
    database: &Database,
    debt_id: &str,
    payment_id: &str,
    restored_balance_cents: i64,
) {
    let debt_id = debt_id.to_string();
    let payment_id = payment_id.to_string();
    let now = crypto::now_iso();

    database
        .write_session::<(), _>(move |connection: &mut SqliteConnection| {
            Box::pin(async move {
                sqlx::query(
                    "UPDATE payments SET status = 'reversed', reversed_at = ?, updated_at = ? WHERE id = ?",
                )
                .bind(&now)
                .bind(&now)
                .bind(&payment_id)
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "UPDATE debts SET current_balance_cents = ?, status = 'active', updated_at = ? WHERE id = ?",
                )
                .bind(restored_balance_cents)
                .bind(&now)
                .bind(&debt_id)
                .execute(&mut *connection)
                .await?;
                Ok(())
            })
        })
        .await
        .expect("reverse seeded payment");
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

#[tokio::test]
async fn update_changes_metadata_and_guarantor_links_with_audit() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Update Customer").await;
    let first_guarantor = create_guarantor(&database, &state, "First Guarantor").await;
    let second_guarantor = create_guarantor(&database, &state, "Second Guarantor").await;
    let debt_date = date_after(-20);
    let due_date = date_after(10);

    let mut input = debt_input(&customer_id, 1000, &debt_date);
    input.description = Some("Original description".to_string());
    input.guarantor_ids = vec![first_guarantor.clone()];
    let debt = debts::create(&database, &state, input)
        .await
        .expect("create debt");

    let updated = debts::update(
        &database,
        &state,
        &debt.id,
        DebtUpdateInput {
            description: Some("Updated description".to_string()),
            due_date: Some(due_date.clone()),
            notes: Some("Updated notes".to_string()),
            guarantor_ids: vec![second_guarantor.clone()],
        },
    )
    .await
    .expect("update debt");
    assert_eq!(updated.description.as_deref(), Some("Updated description"));
    assert_eq!(updated.due_date.as_deref(), Some(due_date.as_str()));
    assert_eq!(updated.notes.as_deref(), Some("Updated notes"));
    assert_eq!(updated.guarantor_count, 1);

    let profile = debts::get(&database, &state, &debt.id)
        .await
        .expect("load updated profile");
    assert_eq!(profile.guarantors.len(), 1);
    assert_eq!(profile.guarantors[0].id, second_guarantor);

    let audit = sqlx::query(
        "SELECT details_json FROM activity_logs WHERE action = 'debt_updated' AND entity_id = ?",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("read update audit");
    let details: String = audit.try_get("details_json").expect("audit details");
    assert!(details.contains(&first_guarantor));
    assert!(details.contains(&second_guarantor));

    let archived_guarantor = create_guarantor(&database, &state, "Archived Guarantor").await;
    guarantors::archive(&database, &state, &archived_guarantor)
        .await
        .expect("archive guarantor");
    let result = debts::update(
        &database,
        &state,
        &debt.id,
        DebtUpdateInput {
            description: Some("Blocked".to_string()),
            due_date: None,
            notes: None,
            guarantor_ids: vec![second_guarantor.clone(), archived_guarantor],
        },
    )
    .await;
    assert!(matches!(result, Err(AppError::Conflict(_))));
    let after_blocked = debts::get(&database, &state, &debt.id)
        .await
        .expect("load profile after blocked update");
    assert_eq!(
        after_blocked.debt.description.as_deref(),
        Some("Updated description")
    );

    let cleared = debts::update(
        &database,
        &state,
        &debt.id,
        DebtUpdateInput {
            description: Some("Updated description".to_string()),
            due_date: None,
            notes: None,
            guarantor_ids: vec![second_guarantor.clone()],
        },
    )
    .await
    .expect("clear optional fields");
    assert!(cleared.due_date.is_none());
    assert!(cleared.notes.is_none());

    let cancellable = debts::create(&database, &state, debt_input(&customer_id, 500, &debt_date))
        .await
        .expect("create cancellable debt");
    debts::cancel(&database, &state, &cancellable.id, "No longer owed")
        .await
        .expect("cancel debt");
    let result = debts::update(
        &database,
        &state,
        &cancellable.id,
        DebtUpdateInput {
            description: Some("Cancelled edit".to_string()),
            due_date: None,
            notes: None,
            guarantor_ids: Vec::new(),
        },
    )
    .await;
    assert!(matches!(result, Err(AppError::Conflict(_))));
}

#[tokio::test]
async fn update_keeps_existing_archived_guarantor_links_and_allows_removal() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Archived Link Customer").await;
    let guarantor_id = create_guarantor(&database, &state, "Linked Guarantor").await;
    let debt_date = date_after(-10);
    let mut input = debt_input(&customer_id, 1000, &debt_date);
    input.guarantor_ids = vec![guarantor_id.clone()];
    let debt = debts::create(&database, &state, input)
        .await
        .expect("create debt");
    guarantors::archive(&database, &state, &guarantor_id)
        .await
        .expect("archive linked guarantor");

    let updated = debts::update(
        &database,
        &state,
        &debt.id,
        DebtUpdateInput {
            description: Some("Description after archive".to_string()),
            due_date: None,
            notes: None,
            guarantor_ids: vec![guarantor_id.clone()],
        },
    )
    .await
    .expect("keep archived link while editing metadata");
    assert_eq!(
        updated.description.as_deref(),
        Some("Description after archive")
    );
    assert_eq!(updated.guarantor_count, 1);

    let removed = debts::update(
        &database,
        &state,
        &debt.id,
        DebtUpdateInput {
            description: Some("Description after archive".to_string()),
            due_date: None,
            notes: None,
            guarantor_ids: Vec::new(),
        },
    )
    .await
    .expect("remove archived link");
    assert_eq!(removed.guarantor_count, 0);
}

#[tokio::test]
async fn original_amount_corrections_require_no_allocations_ever() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Correction Customer").await;
    let debt_date = date_after(-30);
    let debt = debts::create(
        &database,
        &state,
        debt_input(&customer_id, 1000, &debt_date),
    )
    .await
    .expect("create debt");

    let increased = debts::correct_original(
        &database,
        &state,
        &debt.id,
        1200,
        "Corrected original amount",
    )
    .await
    .expect("increase original");
    assert_eq!(increased.original_amount_cents, 1200);
    assert_eq!(increased.current_balance_cents, 1200);
    assert_eq!(increased.status, "active");

    let adjustment = sqlx::query(
        "SELECT type, amount_cents, previous_balance_cents, new_balance_cents, reason \
         FROM financial_adjustments WHERE debt_id = ? ORDER BY rowid LIMIT 1",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("read correction adjustment");
    let adjustment_type: String = adjustment.try_get("type").expect("adjustment type");
    let adjustment_amount: i64 = adjustment.try_get("amount_cents").expect("amount");
    let previous: i64 = adjustment
        .try_get("previous_balance_cents")
        .expect("previous balance");
    let new: i64 = adjustment
        .try_get("new_balance_cents")
        .expect("new balance");
    let reason: String = adjustment.try_get("reason").expect("reason");
    assert_eq!(adjustment_type, "original_amount_correction");
    assert_eq!(adjustment_amount, 200);
    assert_eq!(previous, 1000);
    assert_eq!(new, 1200);
    assert_eq!(reason, "Corrected original amount");

    let event = sqlx::query(
        "SELECT event_type, balance_effect_cents FROM financial_events \
         WHERE debt_id = ? AND event_type LIKE 'adjustment%' ORDER BY rowid LIMIT 1",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("read correction event");
    let event_type: String = event.try_get("event_type").expect("event type");
    let effect: i64 = event.try_get("balance_effect_cents").expect("effect");
    assert_eq!(event_type, "adjustment_increase");
    assert_eq!(effect, 200);

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM activity_logs WHERE action = 'debt_original_corrected' AND entity_id = ?",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("count correction audits");
    assert_eq!(audit_count, 1);

    let decreased = debts::correct_original(&database, &state, &debt.id, 900, "Corrected down")
        .await
        .expect("decrease original");
    assert_eq!(decreased.original_amount_cents, 900);
    assert_eq!(decreased.current_balance_cents, 900);
    assert_eq!(decreased.status, "active");

    let adjustment = sqlx::query(
        "SELECT type, amount_cents FROM financial_adjustments \
         WHERE debt_id = ? ORDER BY rowid DESC LIMIT 1",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("read lowered adjustment");
    let adjustment_type: String = adjustment.try_get("type").expect("adjustment type");
    let adjustment_amount: i64 = adjustment.try_get("amount_cents").expect("amount");
    assert_eq!(adjustment_type, "original_amount_correction");
    assert_eq!(adjustment_amount, -300);

    let event = sqlx::query(
        "SELECT event_type, balance_effect_cents FROM financial_events \
         WHERE debt_id = ? AND event_type LIKE 'adjustment%' ORDER BY rowid DESC LIMIT 1",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("read lowered event");
    let event_type: String = event.try_get("event_type").expect("event type");
    let effect: i64 = event.try_get("balance_effect_cents").expect("effect");
    assert_eq!(event_type, "adjustment_decrease");
    assert_eq!(effect, -300);

    for amount in [0, -1, debts::MAX_DEBT_CENTS + 1] {
        let result =
            debts::correct_original(&database, &state, &debt.id, amount, "Bad amount").await;
        assert!(matches!(result, Err(AppError::Validation(_))));
    }
    let result = debts::correct_original(&database, &state, &debt.id, 900, "Unchanged").await;
    assert!(matches!(result, Err(AppError::Conflict(_))));
    let result = debts::correct_original(&database, &state, &debt.id, 1000, "   ").await;
    assert!(matches!(result, Err(AppError::Validation(_))));

    let allocated = debts::create(&database, &state, debt_input(&customer_id, 500, &debt_date))
        .await
        .expect("create allocated debt");
    seed_payment(
        &database,
        &customer_id,
        &allocated.id,
        "pay-correction",
        200,
        500,
        300,
        300,
        "active",
    )
    .await;
    let result =
        debts::correct_original(&database, &state, &allocated.id, 600, "After payment").await;
    assert!(matches!(result, Err(AppError::Conflict(_))));
    let allocated_state = debts::get(&database, &state, &allocated.id)
        .await
        .expect("read allocated debt");
    assert_eq!(allocated_state.debt.original_amount_cents, 500);
    assert_eq!(allocated_state.debt.allocation_count, 1);

    let reversed = debts::create(
        &database,
        &state,
        debt_input(&customer_id, 1000, &debt_date),
    )
    .await
    .expect("create reversed debt");
    seed_payment(
        &database,
        &customer_id,
        &reversed.id,
        "pay-reversed",
        200,
        1000,
        800,
        800,
        "active",
    )
    .await;
    reverse_seeded_payment(&database, &reversed.id, "pay-reversed", 1000).await;
    let result =
        debts::correct_original(&database, &state, &reversed.id, 1200, "After reversal").await;
    assert!(matches!(result, Err(AppError::Conflict(_))));
    let reversed_state = debts::get(&database, &state, &reversed.id)
        .await
        .expect("read reversed debt");
    assert_eq!(reversed_state.debt.original_amount_cents, 1000);
    assert_eq!(reversed_state.debt.allocation_count, 1);

    let cancellable = debts::create(&database, &state, debt_input(&customer_id, 800, &debt_date))
        .await
        .expect("create cancellable debt");
    debts::cancel(&database, &state, &cancellable.id, "Cancelled debt")
        .await
        .expect("cancel debt");
    let result = debts::correct_original(
        &database,
        &state,
        &cancellable.id,
        900,
        "Cancelled correction",
    )
    .await;
    assert!(matches!(result, Err(AppError::Conflict(_))));
}

#[tokio::test]
async fn correction_that_would_make_the_balance_negative_is_rejected() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Correction Floor Customer").await;
    let debt_date = date_after(-30);
    let debt = debts::create(
        &database,
        &state,
        debt_input(&customer_id, 1000, &debt_date),
    )
    .await
    .expect("create debt");
    debts::decrease(&database, &state, &debt.id, 900, "Write-down")
        .await
        .expect("decrease to 100");

    let result = debts::correct_original(&database, &state, &debt.id, 500, "Below balance").await;
    assert!(matches!(result, Err(AppError::Conflict(_))));

    let profile = debts::get(&database, &state, &debt.id)
        .await
        .expect("load debt after rejected correction");
    assert_eq!(profile.debt.original_amount_cents, 1000);
    assert_eq!(profile.debt.current_balance_cents, 100);

    let corrections: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM financial_adjustments WHERE debt_id = ? AND type = 'original_amount_correction'",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("count correction adjustments");
    assert_eq!(corrections, 0);
    let adjustment_events: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM financial_events WHERE debt_id = ? AND event_type IN ('adjustment_increase', 'adjustment_decrease')",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("count adjustment events");
    assert_eq!(adjustment_events, 1);
    let correction_audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM activity_logs WHERE entity_id = ? AND action = 'debt_original_corrected'",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("count correction audits");
    assert_eq!(correction_audits, 0);
}

#[tokio::test]
async fn increase_and_decrease_adjustments_follow_status_transitions() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Adjustment Customer").await;
    let debt_date = date_after(-30);
    let debt = debts::create(
        &database,
        &state,
        debt_input(&customer_id, 1000, &debt_date),
    )
    .await
    .expect("create debt");

    let increased = debts::increase(&database, &state, &debt.id, 250, "Late fee")
        .await
        .expect("increase debt");
    assert_eq!(increased.current_balance_cents, 1250);
    assert_eq!(increased.status, "active");

    let decreased = debts::decrease(&database, &state, &debt.id, 1250, "Write-off")
        .await
        .expect("decrease debt to zero");
    assert_eq!(decreased.current_balance_cents, 0);
    assert_eq!(decreased.status, "paid");

    let reactivated = debts::increase(&database, &state, &debt.id, 100, "Restored charge")
        .await
        .expect("increase paid debt");
    assert_eq!(reactivated.current_balance_cents, 100);
    assert_eq!(reactivated.status, "active");

    let result = debts::increase(&database, &state, &debt.id, 0, "Zero").await;
    assert!(matches!(result, Err(AppError::Validation(_))));
    let result = debts::decrease(&database, &state, &debt.id, 0, "Zero").await;
    assert!(matches!(result, Err(AppError::Validation(_))));
    let result = debts::decrease(&database, &state, &debt.id, 101, "Too much").await;
    assert!(matches!(result, Err(AppError::Conflict(_))));
    let result = debts::increase(&database, &state, &debt.id, 10, "   ").await;
    assert!(matches!(result, Err(AppError::Validation(_))));

    let profile = debts::get(&database, &state, &debt.id)
        .await
        .expect("load adjustment profile");
    assert_eq!(profile.adjustments.len(), 3);
    assert_eq!(profile.adjustments[0].adjustment_type, "increase");
    assert_eq!(profile.adjustments[0].amount_cents, 250);
    assert_eq!(profile.adjustments[1].adjustment_type, "decrease");
    assert_eq!(profile.adjustments[1].amount_cents, 1250);
    assert_eq!(profile.adjustments[2].adjustment_type, "increase");
    assert_eq!(profile.adjustments[2].amount_cents, 100);
    assert_eq!(profile.events.len(), 4);
    assert_eq!(profile.events[0].event_type, "debt_created");
    assert_eq!(profile.events[1].event_type, "adjustment_increase");
    assert_eq!(profile.events[2].event_type, "adjustment_decrease");
    assert_eq!(profile.events[3].event_type, "adjustment_increase");
    assert_eq!(profile.debt.current_balance_cents, 100);
}

#[tokio::test]
async fn test_11_decrease_below_paid_amount_is_rejected() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Test 11 Customer").await;
    let debt_date = date_after(-30);
    let debt = debts::create(&database, &state, debt_input(&customer_id, 500, &debt_date))
        .await
        .expect("create debt");
    seed_payment(
        &database,
        &customer_id,
        &debt.id,
        "pay-test-11",
        200,
        500,
        300,
        300,
        "active",
    )
    .await;

    let result = debts::decrease(&database, &state, &debt.id, 301, "Below paid amount").await;
    assert!(matches!(result, Err(AppError::Conflict(_))));
    let blocked = debts::get(&database, &state, &debt.id)
        .await
        .expect("read blocked debt");
    assert_eq!(blocked.debt.current_balance_cents, 300);
    assert_eq!(blocked.debt.status, "active");
    assert!(blocked.adjustments.is_empty());

    let paid = debts::decrease(
        &database,
        &state,
        &debt.id,
        300,
        "Remaining balance cleared",
    )
    .await
    .expect("decrease to paid");
    assert_eq!(paid.current_balance_cents, 0);
    assert_eq!(paid.status, "paid");
}

#[tokio::test]
async fn test_10_cancel_with_valid_allocations_is_rejected() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Test 10 Customer").await;
    let debt_date = date_after(-30);
    let debt = debts::create(&database, &state, debt_input(&customer_id, 500, &debt_date))
        .await
        .expect("create debt");
    seed_payment(
        &database,
        &customer_id,
        &debt.id,
        "pay-test-10",
        200,
        500,
        300,
        300,
        "active",
    )
    .await;

    let result = debts::cancel(&database, &state, &debt.id, "Cancel with allocation").await;
    assert!(matches!(result, Err(AppError::Conflict(_))));

    let profile = debts::get(&database, &state, &debt.id)
        .await
        .expect("read uncancelled debt");
    assert_eq!(profile.debt.status, "active");
    assert_eq!(profile.debt.current_balance_cents, 300);
    assert!(profile.adjustments.is_empty());

    let cancelled_events: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM financial_events WHERE debt_id = ? AND event_type = 'debt_cancelled'",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("count cancellation events");
    assert_eq!(cancelled_events, 0);

    let cancelled_audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM activity_logs WHERE entity_id = ? AND action = 'debt_cancelled'",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("count cancellation audits");
    assert_eq!(cancelled_audits, 0);
}

#[tokio::test]
async fn cancel_clears_the_balance_and_preserves_history() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Cancellation Customer").await;
    let debt_date = date_after(-30);
    let debt = debts::create(
        &database,
        &state,
        debt_input(&customer_id, 5000, &debt_date),
    )
    .await
    .expect("create debt");
    debts::increase(&database, &state, &debt.id, 500, "Late fee")
        .await
        .expect("increase debt");

    let cancelled = debts::cancel(&database, &state, &debt.id, "Customer dispute resolved")
        .await
        .expect("cancel debt");
    assert_eq!(cancelled.status, "cancelled");
    assert_eq!(cancelled.current_balance_cents, 0);

    let profile = debts::get(&database, &state, &debt.id)
        .await
        .expect("load cancelled profile");
    assert_eq!(profile.adjustments.len(), 2);
    let cancellation_adjustment = &profile.adjustments[1];
    assert_eq!(cancellation_adjustment.adjustment_type, "decrease");
    assert_eq!(cancellation_adjustment.amount_cents, 5500);
    assert_eq!(cancellation_adjustment.previous_balance_cents, 5500);
    assert_eq!(cancellation_adjustment.new_balance_cents, 0);
    assert_eq!(cancellation_adjustment.reason, "Customer dispute resolved");

    assert_eq!(profile.events.len(), 3);
    let cancellation_event = &profile.events[2];
    assert_eq!(cancellation_event.event_type, "debt_cancelled");
    assert_eq!(cancellation_event.balance_effect_cents, -5500);
    assert_eq!(cancellation_event.balance_before_cents, 5500);
    assert_eq!(cancellation_event.balance_after_cents, 0);
    assert_eq!(
        cancellation_event.reference_type.as_deref(),
        Some("adjustment")
    );
    assert_eq!(
        cancellation_event.reference_id.as_deref(),
        Some(cancellation_adjustment.id.as_str())
    );

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM activity_logs WHERE entity_id = ? AND action = 'debt_cancelled'",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("count cancellation audits");
    assert_eq!(audit_count, 1);

    let second = debts::cancel(&database, &state, &debt.id, "Cancel again").await;
    assert!(matches!(second, Err(AppError::Conflict(_))));
    let after_second = debts::get(&database, &state, &debt.id)
        .await
        .expect("load debt after second cancel");
    assert_eq!(after_second.adjustments.len(), 2);
    assert_eq!(after_second.events.len(), 3);
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM activity_logs WHERE entity_id = ? AND action = 'debt_cancelled'",
    )
    .bind(&debt.id)
    .fetch_one(database.pool())
    .await
    .expect("count cancellation audits after second cancel");
    assert_eq!(audit_count, 1);
}

#[tokio::test]
async fn profile_lists_adjustments_events_and_guarantors() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Profile Customer").await;
    let guarantor_id = create_guarantor(&database, &state, "Profile Guarantor").await;
    let debt_date = date_after(-30);
    let mut input = debt_input(&customer_id, 1000, &debt_date);
    input.guarantor_ids = vec![guarantor_id];
    let debt = debts::create(&database, &state, input)
        .await
        .expect("create debt");
    debts::increase(&database, &state, &debt.id, 100, "Fee")
        .await
        .expect("increase debt");

    let profile = debts::get(&database, &state, &debt.id)
        .await
        .expect("load profile");
    assert_eq!(profile.debt.customer_name, "Profile Customer");
    assert_eq!(profile.debt.customer_phone, None);
    assert_eq!(profile.debt.paid_cents, 0);
    assert_eq!(profile.guarantors.len(), 1);
    assert_eq!(profile.guarantors[0].name, "Profile Guarantor");
    assert_eq!(profile.adjustments.len(), 1);
    assert_eq!(profile.adjustments[0].adjustment_type, "increase");
    assert_eq!(profile.adjustments[0].amount_cents, 100);
    assert_eq!(profile.adjustments[0].administrator, "Owner");
    assert_eq!(profile.events.len(), 2);
    assert_eq!(profile.events[0].event_type, "debt_created");
    assert_eq!(profile.events[0].balance_effect_cents, 1000);
    assert_eq!(profile.events[1].event_type, "adjustment_increase");
    assert_eq!(profile.events[1].balance_effect_cents, 100);
    assert_eq!(profile.events[1].balance_before_cents, 1000);
    assert_eq!(profile.events[1].balance_after_cents, 1100);
}
