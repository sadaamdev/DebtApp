use app_lib::db::Database;
use app_lib::error::AppError;
use app_lib::services::auth::{self, SecurityState};
use app_lib::services::contacts::ContactInput;
use app_lib::services::{customers, guarantors};
use sqlx::SqliteConnection;
use tempfile::TempDir;

const TEST_KEY: [u8; 32] = [11u8; 32];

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

fn input(name: &str) -> ContactInput {
    ContactInput {
        name: name.to_string(),
        phone: None,
        address: None,
        notes: None,
    }
}

async fn audit_actions(database: &Database) -> Vec<String> {
    sqlx::query_scalar("SELECT action FROM activity_logs ORDER BY created_at, rowid")
        .fetch_all(database.pool())
        .await
        .expect("read audit actions")
}

async fn seed_debt(
    database: &Database,
    customer_id: &str,
    debt_id: &str,
    original_cents: i64,
    balance_cents: i64,
    status: &str,
    due_date: Option<&str>,
) {
    let customer_id = customer_id.to_string();
    let debt_id = debt_id.to_string();
    let status = status.to_string();
    let due_date = due_date.map(str::to_string);
    database
        .write_session::<(), _>(move |connection: &mut SqliteConnection| {
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
                     VALUES (?, ?, NULL, ?, ?, '2020-01-01', ?, ?, 'new', '2020-01-01', NULL, NULL, '2020-01-01T00:00:00Z', '2020-01-01T00:00:00Z')",
                )
                .bind(&debt_id)
                .bind(&customer_id)
                .bind(original_cents)
                .bind(balance_cents)
                .bind(&due_date)
                .bind(&status)
                .execute(&mut *connection)
                .await?;
                Ok(())
            })
        })
        .await
        .expect("seed debt");
}

async fn link_guarantor(database: &Database, debt_id: &str, guarantor_id: &str) {
    let debt_id = debt_id.to_string();
    let guarantor_id = guarantor_id.to_string();
    database
        .write_session::<(), _>(move |connection: &mut SqliteConnection| {
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO debt_guarantors (debt_id, guarantor_id, created_at) VALUES (?, ?, '2020-01-01T00:00:00Z')",
                )
                .bind(&debt_id)
                .bind(&guarantor_id)
                .execute(&mut *connection)
                .await?;
                Ok(())
            })
        })
        .await
        .expect("link guarantor");
}

#[tokio::test]
async fn create_update_and_audit_guarantors() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let guarantor = guarantors::create(
        &database,
        &state,
        ContactInput {
            name: "  Test Guarantor  ".to_string(),
            phone: Some("+961 (70) 123-456".to_string()),
            address: Some("  Beirut  ".to_string()),
            notes: Some("  Reference only  ".to_string()),
        },
    )
    .await
    .expect("create guarantor");

    assert_eq!(guarantor.name, "Test Guarantor");
    assert_eq!(guarantor.phone.as_deref(), Some("+961 (70) 123-456"));
    assert_eq!(guarantor.address.as_deref(), Some("Beirut"));
    assert_eq!(guarantor.notes.as_deref(), Some("Reference only"));
    assert_eq!(guarantor.linked_debt_count, 0);
    assert_eq!(guarantor.linked_customer_count, 0);

    let row = sqlx::query("SELECT phone_normalized FROM guarantors WHERE id = ?")
        .bind(&guarantor.id)
        .fetch_one(database.pool())
        .await
        .expect("read stored guarantor");
    let phone_normalized: Option<String> =
        sqlx::Row::try_get(&row, "phone_normalized").expect("phone normalized");
    assert_eq!(phone_normalized.as_deref(), Some("96170123456"));

    let updated = guarantors::update(
        &database,
        &state,
        &guarantor.id,
        ContactInput {
            name: "Updated Guarantor".to_string(),
            phone: Some("03 987 654".to_string()),
            address: None,
            notes: Some("Updated".to_string()),
        },
    )
    .await
    .expect("update guarantor");
    assert_eq!(updated.name, "Updated Guarantor");
    assert_eq!(updated.phone.as_deref(), Some("03 987 654"));
    assert_eq!(updated.address, None);

    let actions = audit_actions(&database).await;
    assert!(actions.contains(&"guarantor_created".to_string()));
    assert!(actions.contains(&"guarantor_updated".to_string()));

    let missing = guarantors::update(&database, &state, "missing-id", input("Nobody")).await;
    assert!(matches!(missing, Err(AppError::NotFound(_))));
}

#[tokio::test]
async fn guarantors_can_be_archived_while_linked_and_restored() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer = customers::create(&database, &state, input("Customer"))
        .await
        .expect("create customer");
    let guarantor = guarantors::create(&database, &state, input("Linked Guarantor"))
        .await
        .expect("create guarantor");
    seed_debt(
        &database,
        &customer.id,
        "debt-linked",
        500,
        500,
        "active",
        None,
    )
    .await;
    link_guarantor(&database, "debt-linked", &guarantor.id).await;

    let archived = guarantors::archive(&database, &state, &guarantor.id)
        .await
        .expect("archive linked guarantor");
    assert_eq!(archived.status, "archived");
    assert!(archived.archived_at.is_some());
    assert_eq!(archived.linked_debt_count, 1);

    let active = guarantors::list(&database, &state, None, Some("active".to_string()))
        .await
        .expect("list active guarantors");
    assert!(!active.iter().any(|value| value.id == guarantor.id));

    let archived_list = guarantors::list(&database, &state, None, Some("archived".to_string()))
        .await
        .expect("list archived guarantors");
    assert!(archived_list.iter().any(|value| value.id == guarantor.id));

    let restored = guarantors::restore(&database, &state, &guarantor.id)
        .await
        .expect("restore guarantor");
    assert_eq!(restored.status, "active");
    assert_eq!(restored.archived_at, None);

    let actions = audit_actions(&database).await;
    assert!(actions.contains(&"guarantor_archived".to_string()));
    assert!(actions.contains(&"guarantor_restored".to_string()));
}

#[tokio::test]
async fn list_search_and_status_filters_work() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    guarantors::create(
        &database,
        &state,
        ContactInput {
            name: "Zaid Guarantor".to_string(),
            phone: Some("+961 70 111 222".to_string()),
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create Zaid");

    let omar = guarantors::create(
        &database,
        &state,
        ContactInput {
            name: "Omar Guarantor".to_string(),
            phone: Some("03 333 444".to_string()),
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create Omar");
    guarantors::archive(&database, &state, &omar.id)
        .await
        .expect("archive Omar");

    let default_list = guarantors::list(&database, &state, None, None)
        .await
        .expect("list default");
    assert_eq!(default_list.len(), 1);
    assert_eq!(default_list[0].name, "Zaid Guarantor");

    let by_name = guarantors::list(&database, &state, Some("zaid".to_string()), None)
        .await
        .expect("search by name");
    assert_eq!(by_name.len(), 1);

    let by_phone = guarantors::list(&database, &state, Some("111222".to_string()), None)
        .await
        .expect("search by phone");
    assert_eq!(by_phone.len(), 1);

    let archived = guarantors::list(&database, &state, None, Some("archived".to_string()))
        .await
        .expect("list archived");
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].name, "Omar Guarantor");

    let all = guarantors::list(&database, &state, None, Some("all".to_string()))
        .await
        .expect("list all");
    assert_eq!(all.len(), 2);

    let invalid = guarantors::list(&database, &state, None, Some("deleted".to_string())).await;
    assert!(matches!(invalid, Err(AppError::Validation(_))));
}

#[tokio::test]
async fn profile_lists_linked_debts_and_distinct_customers() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let first_customer = customers::create(&database, &state, input("First Customer"))
        .await
        .expect("create first customer");
    let second_customer = customers::create(&database, &state, input("Second Customer"))
        .await
        .expect("create second customer");
    let guarantor = guarantors::create(&database, &state, input("Profile Guarantor"))
        .await
        .expect("create guarantor");

    seed_debt(
        &database,
        &first_customer.id,
        "debt-first-a",
        500,
        500,
        "active",
        Some("2020-01-01"),
    )
    .await;
    seed_debt(
        &database,
        &first_customer.id,
        "debt-first-b",
        300,
        300,
        "active",
        None,
    )
    .await;
    seed_debt(
        &database,
        &second_customer.id,
        "debt-second",
        700,
        700,
        "active",
        None,
    )
    .await;
    link_guarantor(&database, "debt-first-a", &guarantor.id).await;
    link_guarantor(&database, "debt-first-b", &guarantor.id).await;
    link_guarantor(&database, "debt-second", &guarantor.id).await;

    let profile = guarantors::get(&database, &state, &guarantor.id)
        .await
        .expect("read guarantor profile");
    assert_eq!(profile.guarantor.linked_debt_count, 3);
    assert_eq!(profile.guarantor.linked_customer_count, 2);
    assert_eq!(profile.debts.len(), 3);
    assert!(
        profile
            .debts
            .iter()
            .any(|debt| debt.customer_name == "First Customer"
                && debt.current_balance_cents == 500)
    );
    assert!(
        profile.debts.iter().any(
            |debt| debt.customer_name == "Second Customer" && debt.current_balance_cents == 700
        )
    );
}
