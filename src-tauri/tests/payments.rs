use app_lib::db::Database;
use app_lib::error::AppError;
use app_lib::services::auth::{self, SecurityState};
use app_lib::services::contacts::ContactInput;
use app_lib::services::crypto;
use app_lib::services::customers;
use app_lib::services::payments;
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

fn date_after(days: i64) -> String {
    let today = chrono::NaiveDate::parse_from_str(&crypto::business_date(), "%Y-%m-%d")
        .expect("parse business date");
    (today + chrono::Duration::days(days))
        .format("%Y-%m-%d")
        .to_string()
}

#[allow(clippy::too_many_arguments)]
async fn insert_debt(
    database: &Database,
    id: &str,
    customer_id: &str,
    description: &str,
    original_amount_cents: i64,
    current_balance_cents: i64,
    debt_date: &str,
    status: &str,
    created_at: &str,
) {
    sqlx::query(
        "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, NULL, ?, 'new', ?, NULL, NULL, ?, ?)",
    )
    .bind(id)
    .bind(customer_id)
    .bind(description)
    .bind(original_amount_cents)
    .bind(current_balance_cents)
    .bind(debt_date)
    .bind(status)
    .bind(debt_date)
    .bind(created_at)
    .bind(created_at)
    .execute(database.pool())
    .await
    .expect("insert debt");
}

#[allow(clippy::too_many_arguments)]
async fn insert_payment(
    database: &Database,
    id: &str,
    customer_id: &str,
    payment_date: &str,
    amount_cents: i64,
    method: &str,
    reference: Option<&str>,
    receipt_number: Option<&str>,
    source_type: &str,
    status: &str,
    reversed_at: Option<&str>,
    created_at: &str,
) {
    sqlx::query(
        "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, NULL, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(format!("request-{id}"))
    .bind(customer_id)
    .bind(payment_date)
    .bind(amount_cents)
    .bind(method)
    .bind(reference)
    .bind(receipt_number)
    .bind(source_type)
    .bind(status)
    .bind(reversed_at)
    .bind(created_at)
    .bind(created_at)
    .execute(database.pool())
    .await
    .expect("insert payment");
}

#[allow(clippy::too_many_arguments)]
async fn insert_allocation(
    database: &Database,
    id: &str,
    payment_id: &str,
    debt_id: &str,
    amount_cents: i64,
    previous_balance_cents: i64,
    new_balance_cents: i64,
    created_at: &str,
) {
    sqlx::query(
        "INSERT INTO payment_allocations (id, payment_id, debt_id, amount_cents, previous_balance_cents, new_balance_cents, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(payment_id)
    .bind(debt_id)
    .bind(amount_cents)
    .bind(previous_balance_cents)
    .bind(new_balance_cents)
    .bind(created_at)
    .execute(database.pool())
    .await
    .expect("insert allocation");
}

#[tokio::test]
async fn test_13_suggestions_follow_oldest_first_order() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;

    let oldest_date = date_after(-80);
    let recent_date = date_after(-60);
    insert_debt(
        &database,
        "debt-c",
        &customer_id,
        "Oldest",
        10000,
        10000,
        &oldest_date,
        "active",
        "2026-01-01T00:00:00Z",
    )
    .await;
    insert_debt(
        &database,
        "debt-a",
        &customer_id,
        "Second A",
        50000,
        50000,
        &recent_date,
        "active",
        "2026-01-02T00:00:00Z",
    )
    .await;
    insert_debt(
        &database,
        "debt-b",
        &customer_id,
        "Second B",
        30000,
        30000,
        &recent_date,
        "active",
        "2026-01-03T00:00:00Z",
    )
    .await;
    insert_debt(
        &database,
        "debt-d",
        &customer_id,
        "Second D",
        20000,
        20000,
        &recent_date,
        "active",
        "2026-01-03T00:00:00Z",
    )
    .await;

    let suggestions = payments::suggest_allocations(
        &database,
        &state,
        &customer_id,
        70000,
        &crypto::business_date(),
    )
    .await
    .expect("suggest allocations");
    let summary: Vec<(&str, i64)> = suggestions
        .iter()
        .map(|suggestion| {
            (
                suggestion.debt_id.as_str(),
                suggestion.suggested_amount_cents,
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("debt-c", 10000),
            ("debt-a", 50000),
            ("debt-b", 10000),
            ("debt-d", 0)
        ]
    );

    let earlier_payment_date = date_after(-70);
    let suggestions =
        payments::suggest_allocations(&database, &state, &customer_id, 70000, &earlier_payment_date)
            .await
            .expect("suggest allocations for an earlier date");
    assert_eq!(suggestions.len(), 1);
    assert_eq!(suggestions[0].debt_id, "debt-c");
    assert_eq!(suggestions[0].suggested_amount_cents, 10000);
}

#[tokio::test]
async fn suggestions_reject_invalid_input_without_writes() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let archived_customer_id = create_customer(&database, &state, "Archived Customer").await;
    customers::archive(&database, &state, &archived_customer_id)
        .await
        .expect("archive customer");

    let today = crypto::business_date();
    let tomorrow = date_after(1);

    let unknown =
        payments::suggest_allocations(&database, &state, "missing-customer", 1000, &today).await;
    assert!(matches!(unknown, Err(AppError::NotFound(_))));

    let archived =
        payments::suggest_allocations(&database, &state, &archived_customer_id, 1000, &today).await;
    assert!(matches!(archived, Err(AppError::Conflict(_))));

    let zero = payments::suggest_allocations(&database, &state, &customer_id, 0, &today).await;
    assert!(matches!(zero, Err(AppError::Validation(_))));

    let malformed =
        payments::suggest_allocations(&database, &state, &customer_id, 1000, "2026-1-1").await;
    assert!(matches!(malformed, Err(AppError::Validation(_))));

    let future =
        payments::suggest_allocations(&database, &state, &customer_id, 1000, &tomorrow).await;
    assert!(matches!(future, Err(AppError::Validation(_))));

    let payment_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM payments")
        .fetch_one(database.pool())
        .await
        .expect("count payments");
    let allocation_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM payment_allocations")
        .fetch_one(database.pool())
        .await
        .expect("count allocations");
    let sequence_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM receipt_sequences")
        .fetch_one(database.pool())
        .await
        .expect("count receipt sequences");
    assert_eq!(payment_count, 0);
    assert_eq!(allocation_count, 0);
    assert_eq!(sequence_count, 0);
}

#[tokio::test]
async fn payment_list_filters_and_profile_include_allocations_and_reversal() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let other_customer_id = create_customer(&database, &state, "Other Customer").await;

    insert_debt(
        &database,
        "debt-1",
        &customer_id,
        "January debt",
        5000,
        0,
        "2026-01-01",
        "paid",
        "2025-12-01T00:00:00Z",
    )
    .await;
    insert_debt(
        &database,
        "debt-2",
        &customer_id,
        "February debt",
        3000,
        0,
        "2026-01-02",
        "paid",
        "2025-12-02T00:00:00Z",
    )
    .await;

    insert_payment(
        &database,
        "pay-rev",
        &customer_id,
        "2026-01-05",
        8000,
        "cash",
        Some("INV-9"),
        None,
        "imported",
        "reversed",
        Some("2026-02-10T00:00:00Z"),
        "2026-01-05T10:00:00Z",
    )
    .await;
    insert_allocation(
        &database,
        "alloc-1",
        "pay-rev",
        "debt-1",
        5000,
        5000,
        0,
        "2026-01-05T10:00:00Z",
    )
    .await;
    insert_allocation(
        &database,
        "alloc-2",
        "pay-rev",
        "debt-2",
        3000,
        3000,
        0,
        "2026-01-05T10:00:00Z",
    )
    .await;
    sqlx::query(
        "INSERT INTO payment_reversals (id, payment_id, reason, reversed_business_date, administrator, created_at) \
         VALUES ('rev-1', 'pay-rev', 'Wrong allocation', '2026-02-10', 'Owner', '2026-02-10T00:00:00Z')",
    )
    .execute(database.pool())
    .await
    .expect("insert reversal");

    insert_payment(
        &database,
        "pay-valid",
        &customer_id,
        "2026-02-01",
        2000,
        "evc_plus",
        None,
        Some("RCPT-2026-000001"),
        "new",
        "valid",
        None,
        "2026-02-01T10:00:00Z",
    )
    .await;
    insert_payment(
        &database,
        "pay-other",
        &other_customer_id,
        "2026-02-02",
        1000,
        "cash",
        Some("OTHER"),
        None,
        "imported",
        "valid",
        None,
        "2026-02-02T10:00:00Z",
    )
    .await;

    let all_customer_payments =
        payments::list(&database, &state, None, None, Some(customer_id.clone()))
            .await
            .expect("list customer payments");
    let ids: Vec<&str> = all_customer_payments
        .iter()
        .map(|payment| payment.id.as_str())
        .collect();
    assert_eq!(ids, vec!["pay-valid", "pay-rev"]);
    assert_eq!(all_customer_payments[1].allocation_count, 2);

    let all_payments = payments::list(&database, &state, None, None, None)
        .await
        .expect("list all payments");
    let ids: Vec<&str> = all_payments
        .iter()
        .map(|payment| payment.id.as_str())
        .collect();
    assert_eq!(ids, vec!["pay-other", "pay-valid", "pay-rev"]);

    let valid_only = payments::list(
        &database,
        &state,
        None,
        Some("valid".to_string()),
        Some(customer_id.clone()),
    )
    .await
    .expect("list valid payments");
    let ids: Vec<&str> = valid_only
        .iter()
        .map(|payment| payment.id.as_str())
        .collect();
    assert_eq!(ids, vec!["pay-valid"]);

    let reversed_only = payments::list(
        &database,
        &state,
        None,
        Some("reversed".to_string()),
        Some(customer_id.clone()),
    )
    .await
    .expect("list reversed payments");
    let ids: Vec<&str> = reversed_only
        .iter()
        .map(|payment| payment.id.as_str())
        .collect();
    assert_eq!(ids, vec!["pay-rev"]);

    let by_receipt = payments::list(
        &database,
        &state,
        Some("rcpt-2026-000001".to_string()),
        None,
        Some(customer_id.clone()),
    )
    .await
    .expect("search by receipt");
    let ids: Vec<&str> = by_receipt
        .iter()
        .map(|payment| payment.id.as_str())
        .collect();
    assert_eq!(ids, vec!["pay-valid"]);

    let by_name = payments::list(&database, &state, Some("acme".to_string()), None, None)
        .await
        .expect("search by customer name");
    let ids: Vec<&str> = by_name
        .iter()
        .map(|payment| payment.id.as_str())
        .collect();
    assert_eq!(ids, vec!["pay-valid", "pay-rev"]);

    let by_reference = payments::list(
        &database,
        &state,
        Some("inv-9".to_string()),
        None,
        Some(customer_id.clone()),
    )
    .await
    .expect("search by reference");
    let ids: Vec<&str> = by_reference
        .iter()
        .map(|payment| payment.id.as_str())
        .collect();
    assert_eq!(ids, vec!["pay-rev"]);

    let other_customer_payments = payments::list(
        &database,
        &state,
        None,
        None,
        Some(other_customer_id.clone()),
    )
    .await
    .expect("list other customer payments");
    let ids: Vec<&str> = other_customer_payments
        .iter()
        .map(|payment| payment.id.as_str())
        .collect();
    assert_eq!(ids, vec!["pay-other"]);

    let profile = payments::get(&database, &state, "pay-rev")
        .await
        .expect("load payment profile");
    assert_eq!(profile.payment.id, "pay-rev");
    assert_eq!(profile.allocations.len(), 2);
    assert_eq!(profile.allocations[0].debt_id, "debt-1");
    assert_eq!(profile.allocations[0].debt_description.as_deref(), Some("January debt"));
    assert_eq!(profile.allocations[0].amount_cents, 5000);
    assert_eq!(profile.allocations[0].previous_balance_cents, 5000);
    assert_eq!(profile.allocations[0].new_balance_cents, 0);
    assert_eq!(profile.allocations[1].debt_id, "debt-2");
    let reversal = profile.reversal.expect("reversal row");
    assert_eq!(reversal.reason, "Wrong allocation");
    assert_eq!(reversal.reversed_business_date, "2026-02-10");
    assert_eq!(reversal.administrator, "Owner");

    let missing = payments::get(&database, &state, "missing-payment").await;
    assert!(matches!(missing, Err(AppError::NotFound(_))));
}
