use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use tempfile::TempDir;

async fn v1_pool() -> (TempDir, SqlitePool) {
    let temp_dir = tempfile::tempdir().expect("create temporary directory");
    let path = temp_dir.path().join("v1.db");
    let options = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .expect("connect v1 database");
    sqlx::raw_sql(include_str!("../migrations/0001_initial.sql"))
        .execute(&pool)
        .await
        .expect("apply migration 0001");
    (temp_dir, pool)
}

#[tokio::test]
async fn migration_0002_upgrades_a_v1_adjustment_table_without_losing_rows() {
    let (_temp_dir, pool) = v1_pool().await;

    sqlx::query(
        "INSERT INTO customers (id, name, phone, phone_normalized, address, notes, status, created_at, updated_at) \
         VALUES ('cust-migrate', 'Migration Customer', NULL, NULL, NULL, NULL, 'active', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .expect("insert migration customer");

    sqlx::query(
        "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
         VALUES ('debt-migrate', 'cust-migrate', NULL, 1000, 1100, '2026-01-01', NULL, 'active', 'new', '2026-01-01', NULL, NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .expect("insert migration debt");

    sqlx::query(
        "INSERT INTO financial_adjustments (id, debt_id, type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at) \
         VALUES ('adj-existing', 'debt-migrate', 'increase', 100, 'Existing increase', 1000, 1100, 'Administrator', '2026-01-02', '2026-01-02T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .expect("insert v1 adjustment");

    sqlx::raw_sql(include_str!(
        "../migrations/0002_original_amount_correction.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply migration 0002");

    let preserved: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM financial_adjustments WHERE id = 'adj-existing'")
            .fetch_one(&pool)
            .await
            .expect("count preserved adjustment");
    assert_eq!(preserved, 1);

    let index_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' \
         AND name IN ('idx_adjustments_debt', 'idx_adjustments_date')",
    )
    .fetch_one(&pool)
    .await
    .expect("count recreated adjustment indexes");
    assert_eq!(index_count, 2);

    sqlx::query(
        "INSERT INTO financial_adjustments (id, debt_id, type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at) \
         VALUES ('adj-correction', 'debt-migrate', 'original_amount_correction', -100, 'Corrected original', 1100, 1000, 'Administrator', '2026-01-03', '2026-01-03T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .expect("insert correction adjustment");

    sqlx::query(
        "UPDATE debts SET original_amount_cents = 900, current_balance_cents = 1000 WHERE id = 'debt-migrate'",
    )
    .execute(&pool)
    .await
    .expect("apply correction to debt");

    let update = sqlx::query(
        "UPDATE financial_adjustments SET reason = 'changed' WHERE id = 'adj-existing'",
    )
    .execute(&pool)
    .await;
    assert!(
        update.is_err(),
        "adjustment immutability trigger must be recreated"
    );

    let zero = sqlx::query(
        "INSERT INTO financial_adjustments (id, debt_id, type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at) \
         VALUES ('adj-zero', 'debt-migrate', 'original_amount_correction', 0, 'Zero correction', 1000, 1000, 'Administrator', '2026-01-03', '2026-01-03T00:00:00Z')",
    )
    .execute(&pool)
    .await;
    assert!(zero.is_err(), "zero correction must be rejected");

    pool.close().await;
}

#[tokio::test]
async fn migration_0003_expands_payment_methods_and_restores_guards() {
    let (_temp_dir, pool) = v1_pool().await;
    let now = "2026-01-01T00:00:00Z";

    sqlx::query(
        "INSERT INTO customers (id, name, phone, phone_normalized, address, notes, status, archived_at, created_at, updated_at) \
         VALUES ('cust-0003', 'Migration Customer', NULL, NULL, NULL, NULL, 'active', NULL, ?, ?)",
    )
    .bind(now)
    .bind(now)
    .execute(&pool)
    .await
    .expect("insert migration customer");

    sqlx::query(
        "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
         VALUES ('pay-old', 'req-old', 'cust-0003', '2026-01-01', 1234, 'cash', NULL, NULL, NULL, 'imported', 'valid', NULL, ?, ?)",
    )
    .bind(now)
    .bind(now)
    .execute(&pool)
    .await
    .expect("insert legacy payment");

    sqlx::raw_sql("BEGIN IMMEDIATE;")
        .execute(&pool)
        .await
        .expect("begin migration transaction");
    sqlx::raw_sql(include_str!(
        "../migrations/0003_company_payment_methods.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply migration 0003");
    sqlx::raw_sql("COMMIT;")
        .execute(&pool)
        .await
        .expect("commit migration transaction");

    let preserved_amount: i64 =
        sqlx::query_scalar("SELECT amount_cents FROM payments WHERE id = 'pay-old'")
            .fetch_one(&pool)
            .await
            .expect("read preserved payment amount");
    let preserved_method: String =
        sqlx::query_scalar("SELECT method FROM payments WHERE id = 'pay-old'")
            .fetch_one(&pool)
            .await
            .expect("read preserved payment method");
    assert_eq!(preserved_amount, 1234);
    assert_eq!(preserved_method, "cash");

    for method in ["evc_plus", "sahal", "premier_wallet"] {
        sqlx::query(
            "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
             VALUES (?, ?, 'cust-0003', '2026-01-02', 100, ?, NULL, NULL, NULL, 'imported', 'valid', NULL, ?, ?)",
        )
        .bind(format!("pay-{method}"))
        .bind(format!("req-{method}"))
        .bind(method)
        .bind(now)
        .bind(now)
        .execute(&pool)
        .await
        .unwrap_or_else(|error| panic!("insert {method} payment: {error}"));
    }

    let card = sqlx::query(
        "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
         VALUES ('pay-card', 'req-card', 'cust-0003', '2026-01-02', 100, 'card', NULL, NULL, NULL, 'imported', 'valid', NULL, ?, ?)",
    )
    .bind(now)
    .bind(now)
    .execute(&pool)
    .await;
    assert!(card.is_err(), "card must be rejected");

    let other_without_reference = sqlx::query(
        "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
         VALUES ('pay-other', 'req-other', 'cust-0003', '2026-01-02', 100, 'other', NULL, NULL, NULL, 'imported', 'valid', NULL, ?, ?)",
    )
    .bind(now)
    .bind(now)
    .execute(&pool)
    .await;
    assert!(
        other_without_reference.is_err(),
        "other without reference must be rejected"
    );

    let new_without_receipt = sqlx::query(
        "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
         VALUES ('pay-new', 'req-new', 'cust-0003', '2026-01-02', 100, 'cash', NULL, NULL, NULL, 'new', 'valid', NULL, ?, ?)",
    )
    .bind(now)
    .bind(now)
    .execute(&pool)
    .await;
    assert!(
        new_without_receipt.is_err(),
        "new payment without receipt must be rejected"
    );

    let delete_payment = sqlx::query("DELETE FROM payments WHERE id = 'pay-old'")
        .execute(&pool)
        .await;
    assert!(delete_payment.is_err(), "payments cannot be deleted");

    let update_amount = sqlx::query("UPDATE payments SET amount_cents = 9999 WHERE id = 'pay-old'")
        .execute(&pool)
        .await;
    assert!(
        update_amount.is_err(),
        "payment amounts cannot change after migration"
    );

    let delete_customer = sqlx::query("DELETE FROM customers WHERE id = 'cust-0003'")
        .execute(&pool)
        .await;
    assert!(
        delete_customer.is_err(),
        "customers with payments cannot be deleted"
    );

    let index_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name IN \
         ('idx_payments_customer', 'idx_payments_date', 'idx_payments_status', \
          'idx_payments_receipt', 'idx_payments_request')",
    )
    .fetch_one(&pool)
    .await
    .expect("count recreated payment indexes");
    assert_eq!(index_count, 5);

    let trigger_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger' AND name IN \
         ('trg_payments_no_delete', 'trg_payments_guard_update', \
          'trg_customers_no_delete_guard', 'trg_debts_cancel_guard')",
    )
    .fetch_one(&pool)
    .await
    .expect("count recreated payment triggers");
    assert_eq!(trigger_count, 4);

    pool.close().await;
}
