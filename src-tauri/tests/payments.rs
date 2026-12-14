use app_lib::db::Database;
use app_lib::error::AppError;
use app_lib::services::auth::{self, SecurityState};
use app_lib::services::contacts::ContactInput;
use app_lib::services::customers;
use app_lib::services::debts::{self, DebtInput};
use app_lib::services::payments;
use app_lib::services::{company, crypto};
use sqlx::Row;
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
    sqlx::query(
        "INSERT INTO app_settings (key, value, updated_at) VALUES ('company.name', 'Test Company', ?) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(crypto::now_iso())
    .execute(database.pool())
    .await
    .expect("seed company name");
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

fn payment_input(
    request_id: &str,
    customer_id: &str,
    payment_date: &str,
    amount_cents: i64,
    method: &str,
    allocations: Vec<(&str, i64)>,
) -> payments::PaymentInput {
    payments::PaymentInput {
        request_id: request_id.to_string(),
        customer_id: customer_id.to_string(),
        payment_date: payment_date.to_string(),
        amount_cents,
        method: method.to_string(),
        reference: None,
        notes: None,
        allocations: allocations
            .into_iter()
            .map(
                |(debt_id, allocation_cents)| payments::PaymentAllocationInput {
                    debt_id: debt_id.to_string(),
                    amount_cents: allocation_cents,
                },
            )
            .collect(),
    }
}

async fn count(database: &Database, sql: &str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(database.pool())
        .await
        .expect("run count query")
}

async fn debt_balance(database: &Database, debt_id: &str) -> i64 {
    sqlx::query_scalar("SELECT current_balance_cents FROM debts WHERE id = ?")
        .bind(debt_id)
        .fetch_one(database.pool())
        .await
        .expect("read debt balance")
}

async fn debt_status(database: &Database, debt_id: &str) -> String {
    sqlx::query_scalar("SELECT status FROM debts WHERE id = ?")
        .bind(debt_id)
        .fetch_one(database.pool())
        .await
        .expect("read debt status")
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
    let suggestions = payments::suggest_allocations(
        &database,
        &state,
        &customer_id,
        70000,
        &earlier_payment_date,
    )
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
    let ids: Vec<&str> = by_name.iter().map(|payment| payment.id.as_str()).collect();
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
    assert_eq!(
        profile.allocations[0].debt_description.as_deref(),
        Some("January debt")
    );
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

#[tokio::test]
async fn test_01_partial_payment_reduces_balance_and_stays_active() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let today = crypto::business_date();
    let debt = debts::create(&database, &state, debt_input(&customer_id, 50000, &today))
        .await
        .expect("create debt");

    let input = payment_input(
        "req-1",
        &customer_id,
        &today,
        20000,
        "cash",
        vec![(&debt.id, 20000)],
    );
    let profile = payments::record(&database, &state, input)
        .await
        .expect("record payment");

    assert_eq!(debt_balance(&database, &debt.id).await, 30000);
    assert_eq!(debt_status(&database, &debt.id).await, "active");

    assert_eq!(profile.allocations.len(), 1);
    assert_eq!(profile.allocations[0].previous_balance_cents, 50000);
    assert_eq!(profile.allocations[0].new_balance_cents, 30000);

    let expected_receipt = format!("RCPT-{}-000001", &today[..4]);
    assert_eq!(
        profile.payment.receipt_number.as_deref(),
        Some(expected_receipt.as_str())
    );

    let event = sqlx::query(
        "SELECT balance_effect_cents, business_date FROM financial_events WHERE event_type = 'payment_allocated'",
    )
    .fetch_one(database.pool())
    .await
    .expect("read payment event");
    let effect: i64 = event.try_get("balance_effect_cents").expect("effect");
    let event_date: String = event.try_get("business_date").expect("event date");
    assert_eq!(effect, -20000);
    assert_eq!(event_date, today);

    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM activity_logs WHERE action = 'payment.recorded'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn test_02_second_payment_clears_debt_and_marks_paid() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let today = crypto::business_date();
    let debt = debts::create(&database, &state, debt_input(&customer_id, 50000, &today))
        .await
        .expect("create debt");

    let first = payment_input(
        "req-1",
        &customer_id,
        &today,
        20000,
        "cash",
        vec![(&debt.id, 20000)],
    );
    payments::record(&database, &state, first)
        .await
        .expect("record first payment");

    let second = payment_input(
        "req-2",
        &customer_id,
        &today,
        30000,
        "cash",
        vec![(&debt.id, 30000)],
    );
    let profile = payments::record(&database, &state, second)
        .await
        .expect("record second payment");

    assert_eq!(debt_balance(&database, &debt.id).await, 0);
    assert_eq!(debt_status(&database, &debt.id).await, "paid");

    let expected_receipt = format!("RCPT-{}-000002", &today[..4]);
    assert_eq!(
        profile.payment.receipt_number.as_deref(),
        Some(expected_receipt.as_str())
    );
    let allocation_total =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM payment_allocations WHERE debt_id = ?")
            .bind(&debt.id)
            .fetch_one(database.pool())
            .await
            .expect("count debt allocations");
    assert_eq!(allocation_total, 2);
}

#[tokio::test]
async fn test_03_one_payment_splits_across_two_debts() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let today = crypto::business_date();
    let older = debts::create(
        &database,
        &state,
        debt_input(&customer_id, 50000, &date_after(-30)),
    )
    .await
    .expect("create older debt");
    let newer = debts::create(&database, &state, debt_input(&customer_id, 30000, &today))
        .await
        .expect("create newer debt");

    let input = payment_input(
        "req-1",
        &customer_id,
        &today,
        80000,
        "cash",
        vec![(&older.id, 50000), (&newer.id, 30000)],
    );
    let profile = payments::record(&database, &state, input)
        .await
        .expect("record payment");

    assert_eq!(debt_balance(&database, &older.id).await, 0);
    assert_eq!(debt_status(&database, &older.id).await, "paid");
    assert_eq!(debt_balance(&database, &newer.id).await, 0);
    assert_eq!(debt_status(&database, &newer.id).await, "paid");

    let allocated: i64 = profile.allocations.iter().map(|a| a.amount_cents).sum();
    assert_eq!(allocated, 80000);
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM financial_events WHERE event_type = 'payment_allocated'"
        )
        .await,
        2
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM activity_logs WHERE action = 'payment.recorded'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn test_04_allocation_above_debt_balance_is_rejected_without_writes() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let today = crypto::business_date();
    let first = debts::create(&database, &state, debt_input(&customer_id, 50000, &today))
        .await
        .expect("create first debt");
    let second = debts::create(&database, &state, debt_input(&customer_id, 50000, &today))
        .await
        .expect("create second debt");

    let input = payment_input(
        "req-1",
        &customer_id,
        &today,
        50001,
        "cash",
        vec![(&first.id, 50001)],
    );
    let result = payments::record(&database, &state, input).await;
    assert!(matches!(result, Err(AppError::Conflict(_))));

    assert_eq!(count(&database, "SELECT COUNT(*) FROM payments").await, 0);
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM payment_allocations").await,
        0
    );
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM receipt_sequences").await,
        0
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM financial_events WHERE event_type = 'payment_allocated'"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM activity_logs WHERE action = 'payment.recorded'"
        )
        .await,
        0
    );
    assert_eq!(debt_balance(&database, &first.id).await, 50000);
    assert_eq!(debt_balance(&database, &second.id).await, 50000);
}

#[tokio::test]
async fn test_05_payment_above_customer_total_is_rejected_without_writes() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let today = crypto::business_date();
    let first = debts::create(&database, &state, debt_input(&customer_id, 30000, &today))
        .await
        .expect("create first debt");
    let second = debts::create(&database, &state, debt_input(&customer_id, 20000, &today))
        .await
        .expect("create second debt");

    let input = payment_input(
        "req-1",
        &customer_id,
        &today,
        50001,
        "cash",
        vec![(&first.id, 30000), (&second.id, 20001)],
    );
    let result = payments::record(&database, &state, input).await;
    assert!(matches!(result, Err(AppError::Conflict(_))));

    assert_eq!(count(&database, "SELECT COUNT(*) FROM payments").await, 0);
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM payment_allocations").await,
        0
    );
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM receipt_sequences").await,
        0
    );
    assert_eq!(debt_balance(&database, &first.id).await, 30000);
    assert_eq!(debt_balance(&database, &second.id).await, 20000);
}

#[tokio::test]
async fn test_12_future_or_pre_debt_payment_date_is_rejected() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let today = crypto::business_date();
    let debt = debts::create(&database, &state, debt_input(&customer_id, 50000, &today))
        .await
        .expect("create debt");

    let tomorrow = date_after(1);
    let future = payment_input(
        "req-future",
        &customer_id,
        &tomorrow,
        20000,
        "cash",
        vec![(&debt.id, 20000)],
    );
    let result = payments::record(&database, &state, future).await;
    assert!(matches!(result, Err(AppError::Validation(_))));

    let before_debt = date_after(-1);
    let pre_debt = payment_input(
        "req-pre-debt",
        &customer_id,
        &before_debt,
        20000,
        "cash",
        vec![(&debt.id, 20000)],
    );
    let result = payments::record(&database, &state, pre_debt).await;
    assert!(matches!(result, Err(AppError::Validation(_))));

    assert_eq!(count(&database, "SELECT COUNT(*) FROM payments").await, 0);
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM payment_allocations").await,
        0
    );
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM receipt_sequences").await,
        0
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM financial_events WHERE event_type = 'payment_allocated'"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM activity_logs WHERE action = 'payment.recorded'"
        )
        .await,
        0
    );
}

#[tokio::test]
async fn record_validates_methods_references_and_allocation_structure() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let other_customer_id = create_customer(&database, &state, "Other Customer").await;
    let today = crypto::business_date();
    let debt = debts::create(&database, &state, debt_input(&customer_id, 50000, &today))
        .await
        .expect("create debt");
    let other_debt = debts::create(
        &database,
        &state,
        debt_input(&other_customer_id, 50000, &today),
    )
    .await
    .expect("create other customer debt");
    let cancelled_debt = debts::create(&database, &state, debt_input(&customer_id, 30000, &today))
        .await
        .expect("create cancellable debt");
    debts::cancel(&database, &state, &cancelled_debt.id, "No longer needed")
        .await
        .expect("cancel debt");

    let base = |request_id: &str| {
        payment_input(
            request_id,
            &customer_id,
            &today,
            20000,
            "cash",
            vec![(&debt.id, 20000)],
        )
    };

    let invalid_inputs: Vec<payments::PaymentInput> = vec![
        payments::PaymentInput {
            amount_cents: 0,
            allocations: Vec::new(),
            ..base("zero")
        },
        payments::PaymentInput {
            amount_cents: -1,
            allocations: Vec::new(),
            ..base("negative")
        },
        payments::PaymentInput {
            request_id: "   ".to_string(),
            ..base("blank-request")
        },
        payments::PaymentInput {
            payment_date: "2026-1-1".to_string(),
            ..base("malformed-date")
        },
        payments::PaymentInput {
            method: "card".to_string(),
            ..base("card")
        },
        payments::PaymentInput {
            method: "other".to_string(),
            ..base("other-no-reference")
        },
        payments::PaymentInput {
            allocations: Vec::new(),
            ..base("empty-allocations")
        },
        payments::PaymentInput {
            amount_cents: 20000,
            allocations: vec![payments::PaymentAllocationInput {
                debt_id: debt.id.clone(),
                amount_cents: 0,
            }],
            ..base("zero-allocation")
        },
        payments::PaymentInput {
            allocations: vec![
                payments::PaymentAllocationInput {
                    debt_id: debt.id.clone(),
                    amount_cents: 10000,
                },
                payments::PaymentAllocationInput {
                    debt_id: debt.id.clone(),
                    amount_cents: 10000,
                },
            ],
            ..base("duplicate-debt")
        },
        payments::PaymentInput {
            allocations: vec![payments::PaymentAllocationInput {
                debt_id: debt.id.clone(),
                amount_cents: 30000,
            }],
            ..base("sum-mismatch")
        },
        payments::PaymentInput {
            allocations: vec![payments::PaymentAllocationInput {
                debt_id: "missing-debt".to_string(),
                amount_cents: 20000,
            }],
            ..base("unknown-debt")
        },
        payments::PaymentInput {
            amount_cents: 50000,
            allocations: vec![payments::PaymentAllocationInput {
                debt_id: other_debt.id.clone(),
                amount_cents: 50000,
            }],
            ..base("wrong-customer")
        },
        payments::PaymentInput {
            amount_cents: 1,
            allocations: vec![payments::PaymentAllocationInput {
                debt_id: cancelled_debt.id.clone(),
                amount_cents: 1,
            }],
            ..base("cancelled-debt")
        },
        payments::PaymentInput {
            notes: Some("x".repeat(2001)),
            ..base("long-notes")
        },
    ];

    for input in invalid_inputs {
        let result = payments::record(&database, &state, input).await;
        assert!(result.is_err(), "payment must be rejected");
        assert_eq!(
            count(&database, "SELECT COUNT(*) FROM payments").await,
            0,
            "no payment may be written"
        );
    }

    let archived_customer_id = create_customer(&database, &state, "Archived Customer").await;
    customers::archive(&database, &state, &archived_customer_id)
        .await
        .expect("archive customer");
    let archived = payment_input(
        "req-archived",
        &archived_customer_id,
        &today,
        20000,
        "cash",
        vec![(&debt.id, 20000)],
    );
    let result = payments::record(&database, &state, archived).await;
    assert!(matches!(result, Err(AppError::Conflict(_))));

    assert_eq!(count(&database, "SELECT COUNT(*) FROM payments").await, 0);
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM payment_allocations").await,
        0
    );
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM receipt_sequences").await,
        0
    );
}

#[tokio::test]
async fn receipt_numbers_are_yearly_and_roll_over() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;

    let today = crypto::business_date();
    let current_year: i32 = today[..4].parse().expect("parse current year");
    let previous_year = current_year - 1;
    let debt_date = format!("{previous_year}-01-15");
    let debt = debts::create(
        &database,
        &state,
        debt_input(&customer_id, 2000, &debt_date),
    )
    .await
    .expect("create previous-year debt");

    let december_payment_date = format!("{previous_year}-12-31");
    let january_payment_date = format!("{current_year}-01-01");

    let december = payment_input(
        "req-december",
        &customer_id,
        &december_payment_date,
        1000,
        "cash",
        vec![(&debt.id, 1000)],
    );
    let december_profile = payments::record(&database, &state, december)
        .await
        .expect("record december payment");
    assert_eq!(
        december_profile.payment.receipt_number.as_deref(),
        Some(format!("RCPT-{previous_year}-000001").as_str())
    );

    let january = payment_input(
        "req-january",
        &customer_id,
        &january_payment_date,
        1000,
        "cash",
        vec![(&debt.id, 1000)],
    );
    let january_profile = payments::record(&database, &state, january)
        .await
        .expect("record january payment");
    assert_eq!(
        january_profile.payment.receipt_number.as_deref(),
        Some(format!("RCPT-{current_year}-000001").as_str())
    );

    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM receipt_sequences").await,
        2
    );
    let december_last: i64 =
        sqlx::query_scalar("SELECT last_value FROM receipt_sequences WHERE year = ?")
            .bind(previous_year)
            .fetch_one(database.pool())
            .await
            .expect("read previous-year sequence");
    let january_last: i64 =
        sqlx::query_scalar("SELECT last_value FROM receipt_sequences WHERE year = ?")
            .bind(current_year)
            .fetch_one(database.pool())
            .await
            .expect("read current-year sequence");
    assert_eq!(december_last, 1);
    assert_eq!(january_last, 1);
}

#[tokio::test]
async fn failed_audit_insert_rolls_back_payment_receipt_and_allocations() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let today = crypto::business_date();
    let debt = debts::create(&database, &state, debt_input(&customer_id, 50000, &today))
        .await
        .expect("create debt");

    sqlx::query(
        "CREATE TRIGGER test_fail_audit_insert BEFORE INSERT ON activity_logs \
         BEGIN SELECT RAISE(ABORT, 'forced audit failure'); END;",
    )
    .execute(database.pool())
    .await
    .expect("create failing trigger");

    let input = payment_input(
        "req-1",
        &customer_id,
        &today,
        20000,
        "cash",
        vec![(&debt.id, 20000)],
    );
    let result = payments::record(&database, &state, input).await;
    assert!(
        result.is_err(),
        "the forced audit failure must reject the payment"
    );

    sqlx::query("DROP TRIGGER test_fail_audit_insert")
        .execute(database.pool())
        .await
        .expect("drop failing trigger");

    assert_eq!(count(&database, "SELECT COUNT(*) FROM payments").await, 0);
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM payment_allocations").await,
        0
    );
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM receipt_sequences").await,
        0
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM financial_events WHERE event_type = 'payment_allocated'"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM activity_logs WHERE action = 'payment.recorded'"
        )
        .await,
        0
    );
    assert_eq!(debt_balance(&database, &debt.id).await, 50000);
    database.verify_invariant().await.expect("verify invariant");
}

#[tokio::test]
async fn concurrent_payments_cannot_over_allocate_one_debt() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let today = crypto::business_date();
    let debt = debts::create(&database, &state, debt_input(&customer_id, 50000, &today))
        .await
        .expect("create debt");

    let first = payment_input(
        "req-first",
        &customer_id,
        &today,
        30000,
        "cash",
        vec![(&debt.id, 30000)],
    );
    let second = payment_input(
        "req-second",
        &customer_id,
        &today,
        30000,
        "cash",
        vec![(&debt.id, 30000)],
    );

    let (first_result, second_result) = tokio::join!(
        payments::record(&database, &state, first),
        payments::record(&database, &state, second)
    );
    let successes = [&first_result, &second_result]
        .into_iter()
        .filter(|result| result.is_ok())
        .count();
    assert_eq!(successes, 1, "exactly one concurrent payment may succeed");

    assert_eq!(count(&database, "SELECT COUNT(*) FROM payments").await, 1);
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM payment_allocations").await,
        1
    );
    assert_eq!(debt_balance(&database, &debt.id).await, 20000);

    let current_year: i32 = today[..4].parse().expect("parse current year");
    let sequence: i64 =
        sqlx::query_scalar("SELECT last_value FROM receipt_sequences WHERE year = ?")
            .bind(current_year)
            .fetch_one(database.pool())
            .await
            .expect("read receipt sequence");
    assert_eq!(sequence, 1);
    database.verify_invariant().await.expect("verify invariant");
}

#[tokio::test]
async fn test_09_duplicate_request_id_returns_the_recorded_payment() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let today = crypto::business_date();
    let older = debts::create(
        &database,
        &state,
        debt_input(&customer_id, 50000, &date_after(-10)),
    )
    .await
    .expect("create older debt");
    let newer = debts::create(&database, &state, debt_input(&customer_id, 30000, &today))
        .await
        .expect("create newer debt");

    let first = payment_input(
        "req-dup",
        &customer_id,
        &today,
        60000,
        "cash",
        vec![(&older.id, 50000), (&newer.id, 10000)],
    );
    let first_profile = payments::record(&database, &state, first)
        .await
        .expect("record first payment");

    let second = payment_input(
        "req-dup",
        &customer_id,
        &today,
        60000,
        "cash",
        vec![(&older.id, 50000), (&newer.id, 10000)],
    );
    let second_profile = payments::record(&database, &state, second)
        .await
        .expect("duplicate request returns the recorded payment");

    assert_eq!(second_profile.payment.id, first_profile.payment.id);
    assert_eq!(
        second_profile.payment.receipt_number,
        first_profile.payment.receipt_number
    );

    let reversed = payment_input(
        "req-dup",
        &customer_id,
        &today,
        60000,
        "cash",
        vec![(&newer.id, 10000), (&older.id, 50000)],
    );
    let reversed_profile = payments::record(&database, &state, reversed)
        .await
        .expect("reversed-order duplicate returns the recorded payment");
    assert_eq!(reversed_profile.payment.id, first_profile.payment.id);

    assert_eq!(count(&database, "SELECT COUNT(*) FROM payments").await, 1);
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM payment_allocations").await,
        2
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM activity_logs WHERE action = 'payment.recorded'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM financial_events WHERE event_type = 'payment_allocated'"
        )
        .await,
        2
    );

    let current_year: i32 = today[..4].parse().expect("parse current year");
    let sequence: i64 =
        sqlx::query_scalar("SELECT last_value FROM receipt_sequences WHERE year = ?")
            .bind(current_year)
            .fetch_one(database.pool())
            .await
            .expect("read receipt sequence");
    assert_eq!(sequence, 1);
}

async fn setup_paid_debt() -> (TempDir, Database, SecurityState, String, String, String) {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let today = crypto::business_date();
    let debt = debts::create(&database, &state, debt_input(&customer_id, 50000, &today))
        .await
        .expect("create debt");
    let input = payment_input(
        "req-full",
        &customer_id,
        &today,
        50000,
        "cash",
        vec![(&debt.id, 50000)],
    );
    let profile = payments::record(&database, &state, input)
        .await
        .expect("record full payment");
    (
        _temp_dir,
        database,
        state,
        debt.id,
        profile.payment.id,
        today,
    )
}

#[tokio::test]
async fn test_06_reversal_restores_balances_and_records_once() {
    let (_temp_dir, database, state, debt_id, payment_id, today) = setup_paid_debt().await;

    let profile = payments::reverse(&database, &state, &payment_id, "Wrong allocation")
        .await
        .expect("reverse payment");

    assert_eq!(profile.payment.status, "reversed");
    assert!(profile.payment.reversed_at.is_some());
    let expected_receipt = format!("RCPT-{}-000001", &today[..4]);
    assert_eq!(
        profile.payment.receipt_number.as_deref(),
        Some(expected_receipt.as_str())
    );

    assert_eq!(debt_balance(&database, &debt_id).await, 50000);
    assert_eq!(debt_status(&database, &debt_id).await, "active");

    let allocation = sqlx::query(
        "SELECT amount_cents, previous_balance_cents, new_balance_cents FROM payment_allocations WHERE payment_id = ?",
    )
    .bind(&payment_id)
    .fetch_one(database.pool())
    .await
    .expect("read allocation");
    let amount: i64 = allocation.try_get("amount_cents").expect("amount");
    let previous: i64 = allocation
        .try_get("previous_balance_cents")
        .expect("previous");
    let new_balance: i64 = allocation.try_get("new_balance_cents").expect("new");
    assert_eq!((amount, previous, new_balance), (50000, 50000, 0));

    let reversal = sqlx::query(
        "SELECT reason, reversed_business_date, administrator FROM payment_reversals WHERE payment_id = ?",
    )
    .bind(&payment_id)
    .fetch_one(database.pool())
    .await
    .expect("read reversal row");
    let reason: String = reversal.try_get("reason").expect("reason");
    let business_date: String = reversal
        .try_get("reversed_business_date")
        .expect("business date");
    let administrator: String = reversal.try_get("administrator").expect("administrator");
    assert_eq!(reason, "Wrong allocation");
    assert_eq!(business_date, today);
    assert_eq!(administrator, "Owner");

    let event = sqlx::query(
        "SELECT balance_effect_cents, business_date FROM financial_events WHERE event_type = 'payment_reversed'",
    )
    .fetch_one(database.pool())
    .await
    .expect("read reversal event");
    let effect: i64 = event.try_get("balance_effect_cents").expect("effect");
    let event_date: String = event.try_get("business_date").expect("event date");
    assert_eq!(effect, 50000);
    assert_eq!(event_date, today);

    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM activity_logs WHERE action = 'payment.reversed'"
        )
        .await,
        1
    );

    let reloaded = payments::get(&database, &state, &payment_id)
        .await
        .expect("reload profile");
    let reversal = reloaded.reversal.expect("reversal row on profile");
    assert_eq!(reversal.reason, "Wrong allocation");
    assert_eq!(reversal.administrator, "Owner");

    database.verify_invariant().await.expect("verify invariant");
}

#[tokio::test]
async fn test_07_second_reversal_is_rejected() {
    let (_temp_dir, database, state, debt_id, payment_id, _today) = setup_paid_debt().await;

    payments::reverse(&database, &state, &payment_id, "Wrong allocation")
        .await
        .expect("first reversal");

    let second = payments::reverse(&database, &state, &payment_id, "Second attempt").await;
    assert!(matches!(second, Err(AppError::Conflict(_))));

    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM payment_reversals").await,
        1
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM financial_events WHERE event_type = 'payment_reversed'"
        )
        .await,
        1
    );
    assert_eq!(debt_balance(&database, &debt_id).await, 50000);
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM activity_logs WHERE action = 'payment.reversed'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn reverse_requires_a_reason_and_a_valid_payment() {
    let (_temp_dir, database, state, _debt_id, payment_id, _today) = setup_paid_debt().await;

    let blank = payments::reverse(&database, &state, &payment_id, "   ").await;
    assert!(matches!(blank, Err(AppError::Validation(_))));

    let missing = payments::reverse(&database, &state, "missing-payment", "Reason").await;
    assert!(matches!(missing, Err(AppError::NotFound(_))));

    payments::reverse(&database, &state, &payment_id, "Wrong allocation")
        .await
        .expect("valid reversal");

    let repeat = payments::reverse(&database, &state, &payment_id, "Again").await;
    assert!(matches!(repeat, Err(AppError::Conflict(_))));

    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM payment_reversals").await,
        1
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM activity_logs WHERE action = 'payment.reversed'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn duplicate_request_id_with_different_payload_is_rejected() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Acme Trading").await;
    let today = crypto::business_date();
    let older = debts::create(
        &database,
        &state,
        debt_input(&customer_id, 50000, &date_after(-10)),
    )
    .await
    .expect("create older debt");
    let newer = debts::create(&database, &state, debt_input(&customer_id, 30000, &today))
        .await
        .expect("create newer debt");

    let original = payment_input(
        "req-dup",
        &customer_id,
        &today,
        60000,
        "cash",
        vec![(&older.id, 50000), (&newer.id, 10000)],
    );
    payments::record(&database, &state, original)
        .await
        .expect("record original payment");

    let different = payment_input(
        "req-dup",
        &customer_id,
        &today,
        30000,
        "cash",
        vec![(&older.id, 30000)],
    );
    let result = payments::record(&database, &state, different).await;
    assert!(
        matches!(result, Err(AppError::Conflict(_))),
        "a reused request id with different details must be rejected"
    );

    assert_eq!(count(&database, "SELECT COUNT(*) FROM payments").await, 1);
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM payment_allocations").await,
        2
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM activity_logs WHERE action = 'payment.recorded'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM financial_events WHERE event_type = 'payment_allocated'"
        )
        .await,
        2
    );

    let current_year: i32 = today[..4].parse().expect("parse current year");
    let sequence: i64 =
        sqlx::query_scalar("SELECT last_value FROM receipt_sequences WHERE year = ?")
            .bind(current_year)
            .fetch_one(database.pool())
            .await
            .expect("read receipt sequence");
    assert_eq!(sequence, 1);
}

#[tokio::test]
async fn payment_snapshot_captures_company_customer_administrator_and_allocations() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    company::update(
        &database,
        &state,
        "Test Company".to_string(),
        Some("1 Test Road".to_string()),
        Some("555-0100".to_string()),
    )
    .await
    .expect("set company details");

    let customer_id = customers::create(
        &database,
        &state,
        ContactInput {
            name: "Snapshot Customer".to_string(),
            phone: Some("555-0123".to_string()),
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create customer")
    .id;

    let old_date = date_after(-30);
    let new_date = date_after(-10);
    insert_debt(
        &database,
        "debt-old",
        &customer_id,
        "Old Tuition",
        5000,
        5000,
        &old_date,
        "active",
        &format!("{old_date}T00:00:00Z"),
    )
    .await;
    insert_debt(
        &database,
        "debt-new",
        &customer_id,
        "Lab Fee",
        3000,
        3000,
        &new_date,
        "active",
        &format!("{new_date}T00:00:00Z"),
    )
    .await;

    let payment_date = crypto::business_date();
    let profile = payments::record(
        &database,
        &state,
        payment_input(
            "req-snapshot",
            &customer_id,
            &payment_date,
            4000,
            "cash",
            vec![("debt-new", 1000), ("debt-old", 3000)],
        ),
    )
    .await
    .expect("record payment");

    let snapshot = sqlx::query(
        "SELECT company_name, company_address, company_phone, company_logo_id, \
         customer_name, customer_phone, administrator, total_balance_after_cents, \
         backfilled FROM receipt_snapshots WHERE payment_id = ?",
    )
    .bind(&profile.payment.id)
    .fetch_one(database.pool())
    .await
    .expect("read receipt snapshot");

    assert_eq!(snapshot.get::<String, _>("company_name"), "Test Company");
    assert_eq!(
        snapshot.get::<Option<String>, _>("company_address"),
        Some("1 Test Road".to_string())
    );
    assert_eq!(
        snapshot.get::<Option<String>, _>("company_phone"),
        Some("555-0100".to_string())
    );
    assert_eq!(snapshot.get::<Option<String>, _>("company_logo_id"), None);
    assert_eq!(
        snapshot.get::<String, _>("customer_name"),
        "Snapshot Customer"
    );
    assert_eq!(
        snapshot.get::<Option<String>, _>("customer_phone"),
        Some("555-0123".to_string())
    );
    assert_eq!(snapshot.get::<String, _>("administrator"), "Owner");
    assert_eq!(snapshot.get::<i64, _>("total_balance_after_cents"), 4000);
    assert_eq!(snapshot.get::<i64, _>("backfilled"), 0);

    let rows = sqlx::query(
        "SELECT id, debt_id, description, debt_date, amount_cents, \
         previous_balance_cents, new_balance_cents, sequence \
         FROM receipt_snapshot_allocations WHERE payment_id = ? ORDER BY sequence",
    )
    .bind(&profile.payment.id)
    .fetch_all(database.pool())
    .await
    .expect("read snapshot allocations");
    assert_eq!(rows.len(), 2);

    let mut snapshot_allocation_ids: Vec<String> = rows.iter().map(|row| row.get("id")).collect();
    let mut payment_allocation_ids: Vec<String> =
        sqlx::query_scalar("SELECT id FROM payment_allocations WHERE payment_id = ?")
            .bind(&profile.payment.id)
            .fetch_all(database.pool())
            .await
            .expect("read payment allocation ids");
    snapshot_allocation_ids.sort();
    payment_allocation_ids.sort();
    assert_eq!(snapshot_allocation_ids, payment_allocation_ids);

    assert_eq!(rows[0].get::<String, _>("debt_id"), "debt-old");
    assert_eq!(
        rows[0].get::<Option<String>, _>("description"),
        Some("Old Tuition".to_string())
    );
    assert_eq!(rows[0].get::<String, _>("debt_date"), old_date);
    assert_eq!(rows[0].get::<i64, _>("amount_cents"), 3000);
    assert_eq!(rows[0].get::<i64, _>("previous_balance_cents"), 5000);
    assert_eq!(rows[0].get::<i64, _>("new_balance_cents"), 2000);
    assert_eq!(rows[0].get::<i64, _>("sequence"), 0);

    assert_eq!(rows[1].get::<String, _>("debt_id"), "debt-new");
    assert_eq!(
        rows[1].get::<Option<String>, _>("description"),
        Some("Lab Fee".to_string())
    );
    assert_eq!(rows[1].get::<String, _>("debt_date"), new_date);
    assert_eq!(rows[1].get::<i64, _>("amount_cents"), 1000);
    assert_eq!(rows[1].get::<i64, _>("previous_balance_cents"), 3000);
    assert_eq!(rows[1].get::<i64, _>("new_balance_cents"), 2000);
    assert_eq!(rows[1].get::<i64, _>("sequence"), 1);
}

#[tokio::test]
async fn payment_snapshot_total_balance_is_after_payment() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Total Customer").await;
    let debt_date = date_after(-5);
    insert_debt(
        &database,
        "debt-paid",
        &customer_id,
        "Tuition",
        7000,
        7000,
        &debt_date,
        "active",
        &format!("{debt_date}T00:00:00Z"),
    )
    .await;
    insert_debt(
        &database,
        "debt-other",
        &customer_id,
        "Books",
        2500,
        2500,
        &debt_date,
        "active",
        &format!("{debt_date}T01:00:00Z"),
    )
    .await;

    let payment_date = crypto::business_date();
    let profile = payments::record(
        &database,
        &state,
        payment_input(
            "req-total",
            &customer_id,
            &payment_date,
            2000,
            "cash",
            vec![("debt-paid", 2000)],
        ),
    )
    .await
    .expect("record payment");

    let total: i64 = sqlx::query_scalar(
        "SELECT total_balance_after_cents FROM receipt_snapshots WHERE payment_id = ?",
    )
    .bind(&profile.payment.id)
    .fetch_one(database.pool())
    .await
    .expect("read snapshot total");
    assert_eq!(total, 7500);
    assert_eq!(debt_balance(&database, "debt-paid").await, 5000);
    assert_eq!(debt_balance(&database, "debt-other").await, 2500);
}

#[tokio::test]
async fn payment_record_requires_company_name_without_writing_anything() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "No Company Customer").await;
    let debt_date = date_after(-5);
    insert_debt(
        &database,
        "debt-a",
        &customer_id,
        "Tuition",
        5000,
        5000,
        &debt_date,
        "active",
        &format!("{debt_date}T00:00:00Z"),
    )
    .await;
    sqlx::query("DELETE FROM app_settings WHERE key = 'company.name'")
        .execute(database.pool())
        .await
        .expect("remove company name");

    let payment_date = crypto::business_date();
    let error = payments::record(
        &database,
        &state,
        payment_input(
            "req-no-company",
            &customer_id,
            &payment_date,
            1000,
            "cash",
            vec![("debt-a", 1000)],
        ),
    )
    .await
    .expect_err("payment without a company name must fail");
    assert!(matches!(
        error,
        AppError::Validation(message) if message.contains("company name")
    ));

    assert_eq!(count(&database, "SELECT COUNT(*) FROM payments").await, 0);
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM payment_allocations").await,
        0
    );
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM receipt_snapshots").await,
        0
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM receipt_snapshot_allocations"
        )
        .await,
        0
    );
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM receipt_sequences").await,
        0
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM activity_logs WHERE action = 'payment.recorded'",
        )
        .await,
        0
    );
    assert_eq!(debt_balance(&database, "debt-a").await, 5000);
    assert_eq!(debt_status(&database, "debt-a").await, "active");
}

#[tokio::test]
async fn snapshot_failure_rolls_back_the_whole_payment() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Rollback Customer").await;
    let debt_date = date_after(-5);
    insert_debt(
        &database,
        "debt-rollback",
        &customer_id,
        "Tuition",
        5000,
        5000,
        &debt_date,
        "active",
        &format!("{debt_date}T00:00:00Z"),
    )
    .await;
    sqlx::query(
        "CREATE TRIGGER test_fail_receipt_snapshot \
         BEFORE INSERT ON receipt_snapshots \
         BEGIN SELECT RAISE(ABORT, 'forced snapshot failure'); END",
    )
    .execute(database.pool())
    .await
    .expect("create failing snapshot trigger");

    let payment_date = crypto::business_date();
    let result = payments::record(
        &database,
        &state,
        payment_input(
            "req-rollback",
            &customer_id,
            &payment_date,
            1000,
            "cash",
            vec![("debt-rollback", 1000)],
        ),
    )
    .await;
    assert!(result.is_err(), "snapshot failure must fail the payment");

    assert_eq!(count(&database, "SELECT COUNT(*) FROM payments").await, 0);
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM payment_allocations").await,
        0
    );
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM receipt_snapshots").await,
        0
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM receipt_snapshot_allocations"
        )
        .await,
        0
    );
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM receipt_sequences").await,
        0
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM activity_logs WHERE action = 'payment.recorded'",
        )
        .await,
        0
    );
    assert_eq!(debt_balance(&database, "debt-rollback").await, 5000);
    assert_eq!(debt_status(&database, "debt-rollback").await, "active");
}
