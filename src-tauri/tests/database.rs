use std::time::Duration;

use app_lib::db::Database;
use app_lib::error::AppError;
use sqlx::SqliteConnection;
use tempfile::TempDir;

async fn test_database() -> (TempDir, Database) {
    let temp_dir = tempfile::tempdir().expect("create temporary directory");
    let path = temp_dir.path().join("test.db");
    let database = Database::connect(&path)
        .await
        .expect("connect test database");
    (temp_dir, database)
}

async fn assert_blocked(database: &Database, statement: &str) {
    let result = sqlx::query(statement).execute(database.pool()).await;
    assert!(
        result.is_err(),
        "statement unexpectedly succeeded: {statement}"
    );
}

async fn insert_customer(
    connection: &mut SqliteConnection,
    id: &str,
    name: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO customers (id, name, phone, phone_normalized, address, notes, status, created_at, updated_at) \
         VALUES (?, ?, NULL, NULL, NULL, NULL, 'active', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .bind(id)
    .bind(name)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

#[tokio::test]
async fn schema_contains_all_tables_and_triggers() {
    let (_temp_dir, database) = test_database().await;

    let table_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name <> '_sqlx_migrations'",
    )
    .fetch_one(database.pool())
    .await
    .expect("count tables");
    assert_eq!(table_count, 15);

    let trigger_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger'")
            .fetch_one(database.pool())
            .await
            .expect("count triggers");
    assert_eq!(trigger_count, 21);
}

#[tokio::test]
async fn financial_history_guards_and_valid_reversal() {
    let (_temp_dir, database) = test_database().await;

    database
        .write_session::<(), _>(|connection: &mut SqliteConnection| {
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO customers (id, name, phone, phone_normalized, address, notes, status, archived_at, created_at, updated_at) \
                     VALUES ('cust-1', 'Test Customer', NULL, NULL, NULL, NULL, 'active', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO guarantors (id, name, phone, phone_normalized, address, notes, status, archived_at, created_at, updated_at) \
                     VALUES ('guar-1', 'Test Guarantor', NULL, NULL, NULL, NULL, 'active', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO import_batches (id, file_name, file_sha256, file_size_bytes, method, status, rows_total, rows_imported, rows_failed, summary_json, import_date, created_at) \
                     VALUES ('batch-1', 'history.csv', '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef', 1024, 'opening_balance', 'completed', 1, 1, 0, '{}', '2026-01-01', '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO activity_logs (id, action, entity_type, entity_id, administrator, details_json, business_date, created_at) \
                     VALUES ('log-1', 'payment_recorded', 'payment', 'pay-1', 'Administrator', '{}', '2026-01-15', '2026-01-15T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
                     VALUES ('debt-1', 'cust-1', NULL, 5000, 4500, '2026-01-01', '2026-02-01', 'active', 'new', '2026-01-01', NULL, NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO debt_guarantors (debt_id, guarantor_id, created_at) \
                     VALUES ('debt-1', 'guar-1', '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
                     VALUES ('pay-1', 'req-1', 'cust-1', '2026-01-15', 1000, 'cash', NULL, NULL, 'RCPT-2026-000001', 'new', 'valid', NULL, '2026-01-15T00:00:00Z', '2026-01-15T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO payment_allocations (id, payment_id, debt_id, amount_cents, previous_balance_cents, new_balance_cents, created_at) \
                     VALUES ('alloc-1', 'pay-1', 'debt-1', 1000, 5000, 4000, '2026-01-15T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO financial_adjustments (id, debt_id, type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at) \
                     VALUES ('adj-1', 'debt-1', 'increase', 500, 'Price correction', 4000, 4500, 'Administrator', '2026-01-15', '2026-01-15T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO financial_events (id, customer_id, debt_id, payment_id, event_type, balance_effect_cents, balance_before_cents, balance_after_cents, business_date, occurred_at, reference_type, reference_id, activity_log_id) \
                     VALUES ('event-1', 'cust-1', 'debt-1', 'pay-1', 'payment_allocated', -1000, 5000, 4000, '2026-01-15', '2026-01-15T00:00:00Z', 'payment', 'pay-1', 'log-1')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO imported_rows (id, import_batch_id, row_number, row_hash, customer_id, debt_id, payment_id, created_at) \
                     VALUES ('row-1', 'batch-1', 1, 'rowhash-0001', 'cust-1', 'debt-1', 'pay-1', '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO receipt_sequences (year, last_value, updated_at) \
                     VALUES (2026, 1, '2026-01-15T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                Ok::<(), AppError>(())
            })
        })
        .await
        .expect("seed financial history");

    database.verify_invariant().await.expect("seed invariant");

    let statements = [
        "UPDATE activity_logs SET action = 'changed'",
        "DELETE FROM activity_logs",
        "UPDATE financial_events SET balance_effect_cents = 0",
        "DELETE FROM financial_events",
        "UPDATE financial_adjustments SET amount_cents = 1",
        "DELETE FROM financial_adjustments",
        "UPDATE payment_allocations SET amount_cents = 1",
        "DELETE FROM payment_allocations",
        "UPDATE imported_rows SET row_hash = 'changed'",
        "DELETE FROM imported_rows",
        "DELETE FROM payments",
        "UPDATE payments SET notes = 'changed'",
        "UPDATE payments SET amount_cents = 2000",
        "DELETE FROM debts",
        "UPDATE debts SET original_amount_cents = 9999",
        "UPDATE debts SET status = 'cancelled'",
        "DELETE FROM import_batches",
        "DELETE FROM customers",
        "DELETE FROM guarantors",
        "UPDATE receipt_sequences SET last_value = 0 WHERE year = 2026",
    ];

    for statement in statements {
        assert_blocked(&database, statement).await;
    }

    sqlx::query(
        "UPDATE payments SET status = 'reversed', reversed_at = '2026-01-20T00:00:00Z', updated_at = '2026-01-20T00:00:00Z' WHERE id = 'pay-1'",
    )
    .execute(database.pool())
    .await
    .expect("reverse payment");

    sqlx::query(
        "INSERT INTO payment_reversals (id, payment_id, reason, reversed_business_date, administrator, created_at) \
         VALUES ('rev-1', 'pay-1', 'Customer request', '2026-01-20', 'Administrator', '2026-01-20T00:00:00Z')",
    )
    .execute(database.pool())
    .await
    .expect("insert payment reversal");

    let status: String = sqlx::query_scalar("SELECT status FROM payments WHERE id = 'pay-1'")
        .fetch_one(database.pool())
        .await
        .expect("read payment status");
    assert_eq!(status, "reversed");

    assert_blocked(&database, "UPDATE payment_reversals SET reason = 'changed'").await;
    assert_blocked(&database, "DELETE FROM payment_reversals").await;
    assert_blocked(
        &database,
        "UPDATE payments SET status = 'valid', reversed_at = NULL WHERE id = 'pay-1'",
    )
    .await;
}

#[tokio::test]
async fn invariant_detects_balance_mismatch_and_rolls_back() {
    let (_temp_dir, database) = test_database().await;

    database
        .write_session::<(), _>(|connection: &mut SqliteConnection| {
            Box::pin(async move {
                insert_customer(connection, "cust-3", "Balance Customer").await?;
                sqlx::query(
                    "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
                     VALUES ('debt-bad', 'cust-3', NULL, 1000, 1000, '2026-01-01', NULL, 'active', 'new', '2026-01-01', NULL, NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                Ok::<(), AppError>(())
            })
        })
        .await
        .expect("seed mismatched debt");

    let result = database
        .write_session::<(), _>(|connection: &mut SqliteConnection| {
            Box::pin(async move {
                sqlx::query("UPDATE debts SET current_balance_cents = 900 WHERE id = 'debt-bad'")
                    .execute(&mut *connection)
                    .await?;
                Ok::<(), AppError>(())
            })
        })
        .await;

    match result {
        Err(AppError::Internal(message)) => assert!(message.contains(
            "financial invariant violated: debt balances do not match charged minus paid"
        )),
        other => panic!("unexpected result: {other:?}"),
    }

    let balance: i64 =
        sqlx::query_scalar("SELECT current_balance_cents FROM debts WHERE id = 'debt-bad'")
            .fetch_one(database.pool())
            .await
            .expect("read rollback balance");
    assert_eq!(balance, 1000);
}

#[tokio::test]
async fn invariant_detects_status_mismatch() {
    let (_temp_dir, database) = test_database().await;

    database
        .write_session::<(), _>(|connection: &mut SqliteConnection| {
            Box::pin(async move {
                insert_customer(connection, "cust-4", "Status Customer").await?;
                sqlx::query(
                    "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
                     VALUES ('debt-paid', 'cust-4', NULL, 1000, 1000, '2026-01-01', NULL, 'active', 'new', '2026-01-01', NULL, NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                Ok::<(), AppError>(())
            })
        })
        .await
        .expect("seed status debt");

    sqlx::query(
        "INSERT INTO financial_adjustments (id, debt_id, type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at) \
         VALUES ('adj-4', 'debt-paid', 'decrease', 1000, 'Write-off', 1000, 0, 'Administrator', '2026-01-02', '2026-01-02T00:00:00Z')",
    )
    .execute(database.pool())
    .await
    .expect("insert write-off adjustment");

    sqlx::query(
        "UPDATE debts SET current_balance_cents = 0, updated_at = '2026-01-02T00:00:00Z' WHERE id = 'debt-paid'",
    )
    .execute(database.pool())
    .await
    .expect("zero debt balance");

    let result = database
        .write_session::<(), _>(|_connection: &mut SqliteConnection| {
            Box::pin(async move { Ok::<(), AppError>(()) })
        })
        .await;

    match result {
        Err(AppError::Internal(message)) => assert!(
            message.contains("financial invariant violated: debt status does not match balance")
        ),
        other => panic!("unexpected result: {other:?}"),
    }
}

#[tokio::test]
async fn write_session_rolls_back_on_error() {
    let (_temp_dir, database) = test_database().await;

    let result = database
        .write_session::<(), _>(|connection: &mut SqliteConnection| {
            Box::pin(async move {
                insert_customer(connection, "c-rollback", "Rollback Customer").await?;
                Err::<(), AppError>(AppError::Internal("forced failure".to_string()))
            })
        })
        .await;

    match result {
        Err(AppError::Internal(message)) => assert_eq!(message, "forced failure"),
        other => panic!("unexpected result: {other:?}"),
    }

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM customers WHERE id = 'c-rollback'")
        .fetch_one(database.pool())
        .await
        .expect("count rolled back customer");
    assert_eq!(count, 0);
}

#[tokio::test]
async fn write_session_commits_on_success() {
    let (_temp_dir, database) = test_database().await;

    database
        .write_session::<(), _>(|connection: &mut SqliteConnection| {
            Box::pin(async move {
                insert_customer(connection, "c-commit", "Commit Customer").await?;
                Ok::<(), AppError>(())
            })
        })
        .await
        .expect("commit write");

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM customers WHERE id = 'c-commit'")
        .fetch_one(database.pool())
        .await
        .expect("count committed customer");
    assert_eq!(count, 1);
}

#[tokio::test]
async fn concurrent_write_sessions_are_serialized() {
    let (_temp_dir, database) = test_database().await;

    let first = database.write_session::<(), _>(|connection: &mut SqliteConnection| {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(25)).await;
            insert_customer(connection, "c-a", "First Customer").await?;
            Ok::<(), AppError>(())
        })
    });

    let second = database.write_session::<(), _>(|connection: &mut SqliteConnection| {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(25)).await;
            insert_customer(connection, "c-b", "Second Customer").await?;
            Ok::<(), AppError>(())
        })
    });

    let (first_result, second_result) = tokio::join!(first, second);
    first_result.expect("first serialized write");
    second_result.expect("second serialized write");

    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM customers WHERE id IN ('c-a', 'c-b')")
            .fetch_one(database.pool())
            .await
            .expect("count concurrent customers");
    assert_eq!(count, 2);
}

#[tokio::test]
async fn failed_audit_insert_rolls_back_financial_transaction() {
    let (_temp_dir, database) = test_database().await;

    let result = database
        .write_session::<(), _>(|connection: &mut SqliteConnection| {
            Box::pin(async move {
                insert_customer(connection, "cust-8", "Atomic Customer").await?;
                sqlx::query(
                    "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
                     VALUES ('debt-8', 'cust-8', NULL, 5000, 5000, '2026-01-01', NULL, 'active', 'new', '2026-01-01', NULL, NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
                     VALUES ('pay-8', 'req-8', 'cust-8', '2026-01-01', 1000, 'cash', NULL, NULL, 'RCPT-2026-000777', 'new', 'valid', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO payment_allocations (id, payment_id, debt_id, amount_cents, previous_balance_cents, new_balance_cents, created_at) \
                     VALUES ('alloc-8', 'pay-8', 'debt-8', 1000, 5000, 4000, '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "UPDATE debts SET current_balance_cents = 4000, updated_at = '2026-01-01T00:00:00Z' WHERE id = 'debt-8'",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO activity_logs (id, action, entity_type, entity_id, administrator, details_json, business_date, created_at) \
                     VALUES ('log-8', 'payment_recorded', 'payment', 'pay-8', NULL, '{}', '2026-01-01', '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                Ok::<(), AppError>(())
            })
        })
        .await;

    assert!(matches!(result, Err(AppError::Internal(_))));

    for (table, id) in [
        ("customers", "cust-8"),
        ("debts", "debt-8"),
        ("payments", "pay-8"),
        ("payment_allocations", "alloc-8"),
        ("activity_logs", "log-8"),
    ] {
        let statement = format!("SELECT COUNT(*) FROM {table} WHERE id = '{id}'");
        let count: i64 = sqlx::query_scalar(&statement)
            .fetch_one(database.pool())
            .await
            .expect("count rolled back row");
        assert_eq!(count, 0, "expected {table} row to be rolled back");
    }
}

#[tokio::test]
async fn correction_rows_are_excluded_from_the_balance_invariant() {
    let (_temp_dir, database) = test_database().await;

    database
        .write_session::<(), _>(|connection: &mut SqliteConnection| {
            Box::pin(async move {
                insert_customer(connection, "cust-correct", "Correction Customer").await?;
                sqlx::query(
                    "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
                     VALUES ('debt-correct', 'cust-correct', NULL, 900, 900, '2026-01-01', NULL, 'active', 'new', '2026-01-01', NULL, NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO financial_adjustments (id, debt_id, type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at) \
                     VALUES ('adj-correct', 'debt-correct', 'original_amount_correction', -100, 'Corrected original amount', 1000, 900, 'Administrator', '2026-01-02', '2026-01-02T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                Ok::<(), AppError>(())
            })
        })
        .await
        .expect("correction rows must not count against the balance invariant");

    let balance: i64 =
        sqlx::query_scalar("SELECT current_balance_cents FROM debts WHERE id = 'debt-correct'")
            .fetch_one(database.pool())
            .await
            .expect("read corrected balance");
    assert_eq!(balance, 900);
}

#[tokio::test]
async fn correction_amounts_must_be_non_zero_and_match_the_balance_change() {
    let (_temp_dir, database) = test_database().await;

    database
        .write_session::<(), _>(|connection: &mut SqliteConnection| {
            Box::pin(async move {
                insert_customer(
                    connection,
                    "cust-correct-check",
                    "Correction Check Customer",
                )
                .await?;
                sqlx::query(
                    "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
                     VALUES ('debt-correct-check', 'cust-correct-check', NULL, 1000, 1000, '2026-01-01', NULL, 'active', 'new', '2026-01-01', NULL, NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                )
                .execute(&mut *connection)
                .await?;
                Ok::<(), AppError>(())
            })
        })
        .await
        .expect("seed correction check debt");

    assert_blocked(
        &database,
        "INSERT INTO financial_adjustments (id, debt_id, type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at) \
         VALUES ('adj-zero', 'debt-correct-check', 'original_amount_correction', 0, 'Zero correction', 1000, 1000, 'Administrator', '2026-01-02', '2026-01-02T00:00:00Z')",
    )
    .await;

    assert_blocked(
        &database,
        "INSERT INTO financial_adjustments (id, debt_id, type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at) \
         VALUES ('adj-mismatch', 'debt-correct-check', 'original_amount_correction', -100, 'Mismatched correction', 1000, 800, 'Administrator', '2026-01-02', '2026-01-02T00:00:00Z')",
    )
    .await;
}
