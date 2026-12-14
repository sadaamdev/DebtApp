use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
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

async fn v3_pool() -> (TempDir, SqlitePool) {
    let (temp_dir, pool) = v1_pool().await;
    sqlx::raw_sql(include_str!(
        "../migrations/0002_original_amount_correction.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply migration 0002");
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
    (temp_dir, pool)
}

async fn apply_0004(pool: &SqlitePool) {
    sqlx::raw_sql("BEGIN IMMEDIATE;")
        .execute(pool)
        .await
        .expect("begin migration 0004 transaction");
    sqlx::raw_sql(include_str!("../migrations/0004_receipt_snapshots.sql"))
        .execute(pool)
        .await
        .expect("apply migration 0004");
    sqlx::raw_sql("COMMIT;")
        .execute(pool)
        .await
        .expect("commit migration 0004 transaction");
}

async fn seed_pre_m7_receipt_data(pool: &SqlitePool) {
    let now = "2025-01-01T00:00:00Z";
    sqlx::query(
        "INSERT INTO customers (id, name, phone, phone_normalized, address, notes, status, archived_at, created_at, updated_at) \
         VALUES ('cust-legacy', 'Legacy Customer', '555-0199', NULL, NULL, NULL, 'active', NULL, ?, ?)",
    )
    .bind(now)
    .bind(now)
    .execute(pool)
    .await
    .expect("insert legacy customer");

    sqlx::query(
        "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
         VALUES ('debt-legacy', 'cust-legacy', 'Tuition', 5000, 3000, '2025-01-01', NULL, 'active', 'new', '2025-01-01', NULL, NULL, ?, ?)",
    )
    .bind(now)
    .bind(now)
    .execute(pool)
    .await
    .expect("insert legacy debt");

    sqlx::query(
        "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
         VALUES ('pay-legacy', 'req-legacy', 'cust-legacy', '2025-01-01', 2000, 'cash', NULL, NULL, 'RCPT-2025-000001', 'new', 'valid', NULL, ?, ?)",
    )
    .bind(now)
    .bind(now)
    .execute(pool)
    .await
    .expect("insert legacy payment");

    sqlx::query(
        "INSERT INTO payment_allocations (id, payment_id, debt_id, amount_cents, previous_balance_cents, new_balance_cents, created_at) \
         VALUES ('alloc-legacy', 'pay-legacy', 'debt-legacy', 2000, 5000, 3000, ?)",
    )
    .bind(now)
    .execute(pool)
    .await
    .expect("insert legacy allocation");

    for (key, value) in [
        ("company.name", "Legacy Co"),
        ("company.address", "1 Old Road"),
        ("company.phone", "555-0100"),
    ] {
        sqlx::query("INSERT INTO app_settings (key, value, updated_at) VALUES (?, ?, ?)")
            .bind(key)
            .bind(value)
            .bind(now)
            .execute(pool)
            .await
            .expect("insert legacy company setting");
    }
}

#[tokio::test]
async fn migration_0004_backfills_receipt_snapshots() {
    let (_temp_dir, pool) = v3_pool().await;
    seed_pre_m7_receipt_data(&pool).await;
    apply_0004(&pool).await;

    let snapshot = sqlx::query(
        "SELECT backfilled, company_name, company_address, company_phone, company_logo_id, \
         customer_name, customer_phone, administrator, total_balance_after_cents, created_at \
         FROM receipt_snapshots WHERE payment_id = 'pay-legacy'",
    )
    .fetch_one(&pool)
    .await
    .expect("read backfilled snapshot");

    assert_eq!(snapshot.get::<i64, _>("backfilled"), 1);
    assert_eq!(snapshot.get::<String, _>("company_name"), "Legacy Co");
    assert_eq!(
        snapshot.get::<Option<String>, _>("company_address"),
        Some("1 Old Road".to_string())
    );
    assert_eq!(
        snapshot.get::<Option<String>, _>("company_phone"),
        Some("555-0100".to_string())
    );
    assert_eq!(
        snapshot.get::<Option<String>, _>("company_logo_id"),
        None
    );
    assert_eq!(
        snapshot.get::<String, _>("customer_name"),
        "Legacy Customer"
    );
    assert_eq!(
        snapshot.get::<Option<String>, _>("customer_phone"),
        Some("555-0199".to_string())
    );
    assert_eq!(
        snapshot.get::<String, _>("administrator"),
        "Administrator"
    );
    assert_eq!(
        snapshot.get::<Option<i64>, _>("total_balance_after_cents"),
        None
    );
    assert_eq!(
        snapshot.get::<String, _>("created_at"),
        "2025-01-01T00:00:00Z"
    );

    let allocation = sqlx::query(
        "SELECT id, description, debt_date, amount_cents, previous_balance_cents, \
         new_balance_cents, sequence FROM receipt_snapshot_allocations WHERE payment_id = 'pay-legacy'",
    )
    .fetch_one(&pool)
    .await
    .expect("read backfilled allocation snapshot");

    assert_eq!(allocation.get::<String, _>("id"), "alloc-legacy");
    assert_eq!(
        allocation.get::<Option<String>, _>("description"),
        Some("Tuition".to_string())
    );
    assert_eq!(allocation.get::<String, _>("debt_date"), "2025-01-01");
    assert_eq!(allocation.get::<i64, _>("amount_cents"), 2000);
    assert_eq!(allocation.get::<i64, _>("previous_balance_cents"), 5000);
    assert_eq!(allocation.get::<i64, _>("new_balance_cents"), 3000);
    assert_eq!(allocation.get::<i64, _>("sequence"), 0);

    let schema_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE \
         (type = 'table' AND name IN ('company_logos', 'receipt_snapshots', \
          'receipt_snapshot_allocations', 'receipt_prints')) \
         OR (type = 'index' AND name IN ('idx_receipt_prints_payment', 'idx_receipt_prints_original'))",
    )
    .fetch_one(&pool)
    .await
    .expect("count receipt schema objects");
    assert_eq!(schema_count, 6);

    pool.close().await;
}

#[tokio::test]
async fn migration_0004_enforces_snapshot_guards() {
    let (_temp_dir, pool) = v3_pool().await;
    seed_pre_m7_receipt_data(&pool).await;
    apply_0004(&pool).await;

    let update_snapshot = sqlx::query(
        "UPDATE receipt_snapshots SET company_name = 'Changed' WHERE payment_id = 'pay-legacy'",
    )
    .execute(&pool)
    .await;
    assert!(update_snapshot.is_err(), "snapshots are append-only");

    let delete_snapshot =
        sqlx::query("DELETE FROM receipt_snapshots WHERE payment_id = 'pay-legacy'")
            .execute(&pool)
            .await;
    assert!(delete_snapshot.is_err(), "snapshots are append-only");

    let update_allocation = sqlx::query(
        "UPDATE receipt_snapshot_allocations SET amount_cents = 1 WHERE id = 'alloc-legacy'",
    )
    .execute(&pool)
    .await;
    assert!(
        update_allocation.is_err(),
        "allocation snapshots are append-only"
    );

    let delete_allocation =
        sqlx::query("DELETE FROM receipt_snapshot_allocations WHERE id = 'alloc-legacy'")
            .execute(&pool)
            .await;
    assert!(
        delete_allocation.is_err(),
        "allocation snapshots are append-only"
    );

    sqlx::query(
        "INSERT INTO receipt_prints (id, payment_id, format, is_copy, file_name, printed_at) \
         VALUES ('print-1', 'pay-legacy', 'a4', 0, 'RCPT-2025-000001-a4-print-1.pdf', '2025-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .expect("insert original print");

    let second_original = sqlx::query(
        "INSERT INTO receipt_prints (id, payment_id, format, is_copy, file_name, printed_at) \
         VALUES ('print-2', 'pay-legacy', 'thermal_80mm', 0, 'copy.pdf', '2025-01-02T00:00:00Z')",
    )
    .execute(&pool)
    .await;
    assert!(
        second_original.is_err(),
        "only one original print is allowed per payment"
    );

    let update_print =
        sqlx::query("UPDATE receipt_prints SET format = 'thermal_80mm' WHERE id = 'print-1'")
            .execute(&pool)
            .await;
    assert!(update_print.is_err(), "prints are append-only");

    let delete_print = sqlx::query("DELETE FROM receipt_prints WHERE id = 'print-1'")
        .execute(&pool)
        .await;
    assert!(delete_print.is_err(), "prints are append-only");

    sqlx::query(
        "INSERT INTO company_logos (id, sha256, mime_type, bytes, created_at) \
         VALUES ('logo-1', 'abc', 'image/png', ?, '2025-01-01T00:00:00Z')",
    )
    .bind(vec![0x89u8, b'P', b'N', b'G'])
    .execute(&pool)
    .await
    .expect("insert logo");

    let update_logo = sqlx::query("UPDATE company_logos SET sha256 = 'changed' WHERE id = 'logo-1'")
        .execute(&pool)
        .await;
    assert!(update_logo.is_err(), "logos are append-only");

    let delete_logo = sqlx::query("DELETE FROM company_logos WHERE id = 'logo-1'")
        .execute(&pool)
        .await;
    assert!(delete_logo.is_err(), "logos are append-only");

    let invalid_mime = sqlx::query(
        "INSERT INTO company_logos (id, sha256, mime_type, bytes, created_at) \
         VALUES ('logo-bad-mime', 'mime', 'image/gif', ?, '2025-01-01T00:00:00Z')",
    )
    .bind(vec![0x47u8, 0x49, 0x46])
    .execute(&pool)
    .await;
    assert!(invalid_mime.is_err(), "only PNG and JPEG logos are allowed");

    let empty_logo = sqlx::query(
        "INSERT INTO company_logos (id, sha256, mime_type, bytes, created_at) \
         VALUES ('logo-empty', 'empty', 'image/png', ?, '2025-01-01T00:00:00Z')",
    )
    .bind(Vec::<u8>::new())
    .execute(&pool)
    .await;
    assert!(empty_logo.is_err(), "empty logos are rejected");

    let oversized_logo = sqlx::query(
        "INSERT INTO company_logos (id, sha256, mime_type, bytes, created_at) \
         VALUES ('logo-big', 'big', 'image/png', ?, '2025-01-01T00:00:00Z')",
    )
    .bind(vec![0u8; 2_097_153])
    .execute(&pool)
    .await;
    assert!(oversized_logo.is_err(), "logos above 2 MiB are rejected");

    sqlx::query(
        "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
         VALUES ('pay-imported', 'req-imported', 'cust-legacy', '2025-01-01', 100, 'cash', NULL, NULL, NULL, 'imported', 'valid', NULL, '2025-01-01T00:00:00Z', '2025-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .expect("insert imported payment");

    let imported_snapshot = sqlx::query(
        "INSERT INTO receipt_snapshots (payment_id, company_name, company_address, company_phone, \
         company_logo_id, customer_name, customer_phone, administrator, total_balance_after_cents, \
         backfilled, created_at) \
         VALUES ('pay-imported', 'Old Co', NULL, NULL, NULL, 'Legacy Customer', NULL, 'Administrator', NULL, 1, '2025-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await;
    assert!(
        imported_snapshot.is_err(),
        "imported payments cannot have receipts"
    );

    pool.close().await;
}
