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
