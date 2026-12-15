use std::path::{Path, PathBuf};

use app_lib::db::Database;
use app_lib::error::AppError;
use app_lib::services::auth::{self, SecurityState};
use app_lib::services::contacts::ContactInput;
use app_lib::services::crypto;
use app_lib::services::customers;
use app_lib::services::dashboard;
use app_lib::services::debts::{self, DebtInput};
use app_lib::services::imports::{
    self, ColumnMapping, CommitRequest, DateFormat, ImportMethod, PreviewRequest,
};
use app_lib::services::payments;
use tempfile::TempDir;

const TEST_KEY: [u8; 32] = [29u8; 32];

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

fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("imports")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn write_file(directory: &TempDir, name: &str, contents: &str) -> String {
    let path: PathBuf = directory.path().join(name);
    std::fs::write(&path, contents).expect("write test file");
    path.to_string_lossy().into_owned()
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

fn method_a_request(path: String) -> PreviewRequest {
    PreviewRequest {
        path,
        sheet: None,
        method: ImportMethod::OpeningBalance,
        mapping: ColumnMapping {
            name: Some(0),
            phone: Some(1),
            guarantor: Some(2),
            opening_amount: Some(3),
            ..ColumnMapping::default()
        },
        date_format: DateFormat::Iso,
        opening_balance_date: Some("2020-01-01".to_string()),
        default_payment_method: None,
    }
}

fn commit_request(preview: &imports::ImportPreview, request: &PreviewRequest) -> CommitRequest {
    CommitRequest {
        preview: request.clone(),
        preview_sha256: preview.file.sha256.clone(),
        preview_fingerprint: preview.preview_fingerprint.clone(),
        customer_choices: Vec::new(),
        acknowledged_warnings: preview
            .warnings
            .iter()
            .map(|warning| warning.key.clone())
            .collect(),
    }
}

/// Customer A holds one unpaid overdue debt, B a partial payment, C a paid debt.
async fn seed_three_customers(database: &Database, state: &SecurityState) -> Vec<String> {
    let a = create_customer(database, state, "Test A").await;
    let b = create_customer(database, state, "Test B").await;
    let c = create_customer(database, state, "Test C").await;

    let mut debt_a_input = debt_input(&a, 50_000, &date_after(-2));
    debt_a_input.due_date = Some(date_after(-1));
    let debt_a = debts::create(database, state, debt_a_input)
        .await
        .expect("debt a");

    let debt_b = debts::create(
        database,
        state,
        debt_input(&b, 100_000, &crypto::business_date()),
    )
    .await
    .expect("debt b");
    payments::record(
        database,
        state,
        payment_input(
            "b1",
            &b,
            &crypto::business_date(),
            20_000,
            "cash",
            vec![(&debt_b.id, 20_000)],
        ),
    )
    .await
    .expect("payment b");

    let debt_c = debts::create(
        database,
        state,
        debt_input(&c, 30_000, &crypto::business_date()),
    )
    .await
    .expect("debt c");
    payments::record(
        database,
        state,
        payment_input(
            "c1",
            &c,
            &crypto::business_date(),
            30_000,
            "cash",
            vec![(&debt_c.id, 30_000)],
        ),
    )
    .await
    .expect("payment c");

    vec![debt_a.id, debt_b.id, debt_c.id]
}

#[tokio::test]
async fn dashboard_summary_matches_the_fixture() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    seed_three_customers(&database, &state).await;

    let summary = dashboard::summary(&database, &state)
        .await
        .expect("dashboard summary");

    assert_eq!(summary.total_outstanding_cents, 130_000);
    assert_eq!(summary.collected_today_cents, 50_000);
    assert_eq!(summary.new_debt_today_count, 3);
    assert_eq!(summary.new_debt_today_cents, 180_000);
    assert_eq!(summary.customers_total, 3);
    assert_eq!(summary.customers_owing, 2);
    assert_eq!(summary.debts_unpaid, 1);
    assert_eq!(summary.debts_partial, 1);
    assert_eq!(summary.debts_paid, 1);
    assert_eq!(summary.debts_overdue, 1);
    assert_eq!(summary.recent_payments.len(), 2);
    assert!(!summary.recent_activity.is_empty());
}

#[tokio::test]
async fn imports_do_not_move_today_metrics() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let b = create_customer(&database, &state, "Test B").await;
    let debt_b = debts::create(
        &database,
        &state,
        debt_input(&b, 100_000, &crypto::business_date()),
    )
    .await
    .expect("debt b");
    payments::record(
        &database,
        &state,
        payment_input(
            "b1",
            &b,
            &crypto::business_date(),
            20_000,
            "cash",
            vec![(&debt_b.id, 20_000)],
        ),
    )
    .await
    .expect("payment b");
    let before = dashboard::summary(&database, &state)
        .await
        .expect("summary before");

    let request = method_a_request(fixture("canonical-opening-balances.csv"));
    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview canonical file");
    imports::commit(&database, &state, &commit_request(&preview, &request))
        .await
        .expect("commit canonical file");
    let after = dashboard::summary(&database, &state)
        .await
        .expect("summary after");

    assert_eq!(after.collected_today_cents, before.collected_today_cents);
    assert_eq!(after.new_debt_today_count, before.new_debt_today_count);
    assert_eq!(after.new_debt_today_cents, before.new_debt_today_cents);
    assert_eq!(after.customers_total, before.customers_total + 3);
    let _ = write_file(&temp_dir, "unused.txt", "");
}

#[tokio::test]
async fn dashboard_requires_an_unlocked_session() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    let error = dashboard::summary(&database, &state)
        .await
        .expect_err("locked");
    assert!(matches!(error, AppError::Unauthorized(_)));
}
