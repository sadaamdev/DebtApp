use std::path::{Path, PathBuf};

use app_lib::db::Database;
use app_lib::error::AppError;
use app_lib::services::auth::{self, SecurityState};
use app_lib::services::contacts::ContactInput;
use app_lib::services::crypto;
use app_lib::services::customers;
use app_lib::services::debts::{self, DebtInput};
use app_lib::services::imports::{
    self, ColumnMapping, CommitRequest, DateFormat, ImportMethod, PreviewRequest,
};
use app_lib::services::payments;
use app_lib::services::reports::{self, ReportCell, ReportData, ReportKind, ReportRequest};
use tempfile::TempDir;

const TEST_KEY: [u8; 32] = [31u8; 32];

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

fn method_b_mapping() -> ColumnMapping {
    ColumnMapping {
        name: Some(0),
        original_amount: Some(1),
        debt_date: Some(2),
        debt_key: Some(3),
        payment_date: Some(4),
        payment_amount: Some(5),
        payment_method: Some(6),
        ..ColumnMapping::default()
    }
}

fn method_b_request(path: String) -> PreviewRequest {
    PreviewRequest {
        path,
        sheet: None,
        method: ImportMethod::KnownHistory,
        mapping: method_b_mapping(),
        date_format: DateFormat::Iso,
        opening_balance_date: None,
        default_payment_method: None,
    }
}

fn request(kind: ReportKind, from: Option<&str>, to: Option<&str>) -> ReportRequest {
    ReportRequest {
        kind,
        from: from.map(str::to_string),
        to: to.map(str::to_string),
        customer_id: None,
    }
}

fn column_index(report: &ReportData, key: &str) -> usize {
    report
        .columns
        .iter()
        .position(|column| column.key == key)
        .unwrap_or_else(|| panic!("missing column {key}"))
}

fn cell<'a>(report: &'a ReportData, row: usize, key: &str) -> &'a ReportCell {
    &report.rows[row][column_index(report, key)]
}

fn sum_money(report: &ReportData, key: &str) -> i64 {
    let index = column_index(report, key);
    report
        .rows
        .iter()
        .map(|row| row[index].money_cents.expect("money cell"))
        .sum()
}

/// A: unpaid debt dated two days ago. B: partial payment today.
/// C: fully paid debt dated two days ago.
async fn seed_reconciliation_fixture(
    database: &Database,
    state: &SecurityState,
) -> (String, String, String) {
    let a = create_customer(database, state, "Test A").await;
    let b = create_customer(database, state, "Test B").await;
    let c = create_customer(database, state, "Test C").await;

    let debt_a = debts::create(database, state, debt_input(&a, 50_000, &date_after(-2)))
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
            "reports-b1",
            &b,
            &crypto::business_date(),
            20_000,
            "cash",
            vec![(&debt_b.id, 20_000)],
        ),
    )
    .await
    .expect("payment b");

    let debt_c = debts::create(database, state, debt_input(&c, 30_000, &date_after(-2)))
        .await
        .expect("debt c");
    payments::record(
        database,
        state,
        payment_input(
            "reports-c1",
            &c,
            &crypto::business_date(),
            30_000,
            "cash",
            vec![(&debt_c.id, 30_000)],
        ),
    )
    .await
    .expect("payment c");

    (debt_a.id, debt_b.id, debt_c.id)
}

#[tokio::test]
async fn outstanding_report_reconciles_with_a_date_range() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    seed_reconciliation_fixture(&database, &state).await;

    let report = reports::get(
        &database,
        &state,
        &request(
            ReportKind::Outstanding,
            Some(&date_after(-2)),
            Some(&date_after(-2)),
        ),
    )
    .await
    .expect("outstanding report");

    assert_eq!(report.kind, ReportKind::Outstanding);
    assert_eq!(
        report
            .columns
            .iter()
            .map(|column| column.key)
            .collect::<Vec<_>>(),
        vec![
            "customer",
            "debt_date",
            "due_date",
            "description",
            "charged",
            "paid",
            "outstanding",
            "status"
        ]
    );
    assert_eq!(report.rows.len(), 2);
    assert!(report.rows.iter().any(|row| row[0].text == "Test A"));
    assert!(report.rows.iter().any(|row| row[0].text == "Test C"));
    assert_eq!(sum_money(&report, "charged"), 80_000);
    assert_eq!(sum_money(&report, "paid"), 30_000);
    assert_eq!(sum_money(&report, "outstanding"), 50_000);
    for (index, column) in report.columns.iter().enumerate() {
        if column.money {
            assert_eq!(
                sum_money(&report, column.key),
                report.totals[index].expect("money total"),
                "column {}",
                column.key
            );
        } else {
            assert_eq!(report.totals[index], None);
        }
    }

    let empty = reports::get(
        &database,
        &state,
        &request(
            ReportKind::Outstanding,
            Some(&date_after(-1)),
            Some(&date_after(-1)),
        ),
    )
    .await
    .expect("empty range");
    assert!(empty.rows.is_empty());
    for (index, column) in empty.columns.iter().enumerate() {
        if column.money {
            assert_eq!(empty.totals[index], Some(0));
        } else {
            assert_eq!(empty.totals[index], None);
        }
    }
}

#[tokio::test]
async fn partial_and_paid_reports_split_the_ledger() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    seed_reconciliation_fixture(&database, &state).await;

    let partial = reports::get(&database, &state, &request(ReportKind::Partial, None, None))
        .await
        .expect("partial report");
    assert_eq!(partial.rows.len(), 1);
    assert_eq!(cell(&partial, 0, "customer").text, "Test B");
    assert_eq!(cell(&partial, 0, "charged").money_cents, Some(100_000));
    assert_eq!(cell(&partial, 0, "paid").money_cents, Some(20_000));
    assert_eq!(cell(&partial, 0, "outstanding").money_cents, Some(80_000));

    let paid = reports::get(&database, &state, &request(ReportKind::Paid, None, None))
        .await
        .expect("paid report");
    assert_eq!(paid.rows.len(), 1);
    assert_eq!(cell(&paid, 0, "customer").text, "Test C");
    assert_eq!(cell(&paid, 0, "outstanding").money_cents, Some(0));
    assert_eq!(sum_money(&paid, "outstanding"), 0);
}

#[tokio::test]
async fn report_rejects_an_inverted_range() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let error = reports::get(
        &database,
        &state,
        &request(
            ReportKind::Outstanding,
            Some(&date_after(1)),
            Some(&crypto::business_date()),
        ),
    )
    .await
    .expect_err("inverted range");

    assert!(matches!(error, AppError::Validation(_)));
}

#[tokio::test]
async fn report_requires_an_unlocked_session() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();

    let error = reports::get(
        &database,
        &state,
        &request(ReportKind::Outstanding, None, None),
    )
    .await
    .expect_err("locked");

    assert!(matches!(error, AppError::Unauthorized(_)));
}

#[test]
fn money_label_formats_cents() {
    assert_eq!(reports::money_label(123_456), "$1,234.56");
    assert_eq!(reports::money_label(80_000), "$800.00");
    assert_eq!(reports::money_label(-3_050), "-$30.50");
    assert_eq!(reports::money_label(0), "$0.00");
}

async fn seed_collections_fixture(database: &Database, state: &SecurityState, temp_dir: &TempDir) {
    let b = create_customer(database, state, "Test B").await;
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
            "collections-b1",
            &b,
            &crypto::business_date(),
            20_000,
            "cash",
            vec![(&debt_b.id, 20_000)],
        ),
    )
    .await
    .expect("payment b");

    let path = write_file(
        temp_dir,
        "history.csv",
        "Customer,Original,DebtDate,DebtKey,PaymentDate,PaymentAmount,PaymentMethod\n\
         Test History,1000,2024-01-01,D1,2024-01-15,1000,cash\n",
    );
    let import_request = method_b_request(path);
    let preview = imports::preview(database, state, &import_request)
        .await
        .expect("preview history");
    imports::commit(database, state, &commit_request(&preview, &import_request))
        .await
        .expect("commit history");
}

#[tokio::test]
async fn collections_report_lists_payments_in_range_with_imports_on_original_dates() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    seed_collections_fixture(&database, &state, &temp_dir).await;
    let today = crypto::business_date();

    let report = reports::get(
        &database,
        &state,
        &request(ReportKind::Collections, Some("2024-01-01"), Some(&today)),
    )
    .await
    .expect("collections report");

    assert_eq!(report.kind, ReportKind::Collections);
    assert_eq!(
        report
            .columns
            .iter()
            .map(|column| column.key)
            .collect::<Vec<_>>(),
        vec![
            "payment_date",
            "customer",
            "method",
            "reference",
            "receipt",
            "source",
            "amount"
        ]
    );
    assert_eq!(report.rows.len(), 2);
    let imported = report
        .rows
        .iter()
        .find(|row| row[column_index(&report, "source")].text == "Imported")
        .expect("imported row");
    assert_eq!(
        imported[column_index(&report, "payment_date")].text,
        "2024-01-15"
    );
    assert_eq!(imported[column_index(&report, "receipt")].text, "");
    assert_eq!(
        imported[column_index(&report, "amount")].money_cents,
        Some(100_000)
    );
    assert_eq!(sum_money(&report, "amount"), 120_000);
    assert_eq!(
        report.totals[column_index(&report, "amount")],
        Some(120_000)
    );

    let narrow = reports::get(
        &database,
        &state,
        &request(ReportKind::Collections, Some(&date_after(-1)), Some(&today)),
    )
    .await
    .expect("narrow collections report");
    assert_eq!(narrow.rows.len(), 1);
    assert_eq!(
        narrow.rows[0][column_index(&narrow, "amount")].money_cents,
        Some(20_000)
    );
    assert_eq!(narrow.totals[column_index(&narrow, "amount")], Some(20_000));
}

#[tokio::test]
async fn payment_methods_report_aggregates_by_method() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    seed_collections_fixture(&database, &state, &temp_dir).await;
    let today = crypto::business_date();

    let report = reports::get(
        &database,
        &state,
        &request(ReportKind::PaymentMethods, Some("2024-01-01"), Some(&today)),
    )
    .await
    .expect("payment methods report");

    assert_eq!(
        report
            .columns
            .iter()
            .map(|column| column.key)
            .collect::<Vec<_>>(),
        vec!["method", "payments", "amount"]
    );
    assert_eq!(report.rows.len(), 1);
    assert_eq!(cell(&report, 0, "method").text, "Cash");
    assert_eq!(cell(&report, 0, "payments").text, "2");
    assert_eq!(cell(&report, 0, "amount").money_cents, Some(120_000));
    assert_eq!(report.totals, vec![None, Some(2), Some(120_000)]);
}

#[tokio::test]
async fn overdue_report_counts_days_past_due() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let a = create_customer(&database, &state, "Test A").await;
    let mut input = debt_input(&a, 50_000, &date_after(-2));
    input.due_date = Some(date_after(-1));
    debts::create(&database, &state, input)
        .await
        .expect("overdue debt");

    let report = reports::get(&database, &state, &request(ReportKind::Overdue, None, None))
        .await
        .expect("overdue report");
    assert_eq!(
        report
            .columns
            .iter()
            .map(|column| column.key)
            .collect::<Vec<_>>(),
        vec![
            "customer",
            "debt_date",
            "due_date",
            "days_overdue",
            "outstanding"
        ]
    );
    assert_eq!(report.rows.len(), 1);
    assert_eq!(cell(&report, 0, "days_overdue").text, "1");
    assert_eq!(cell(&report, 0, "outstanding").money_cents, Some(50_000));

    let kept = reports::get(
        &database,
        &state,
        &request(
            ReportKind::Overdue,
            Some(&date_after(-1)),
            Some(&date_after(-1)),
        ),
    )
    .await
    .expect("kept range");
    assert_eq!(kept.rows.len(), 1);

    let dropped = reports::get(
        &database,
        &state,
        &request(ReportKind::Overdue, None, Some(&date_after(-2))),
    )
    .await
    .expect("dropped range");
    assert!(dropped.rows.is_empty());
}

#[tokio::test]
async fn import_batches_report_lists_the_canonical_batch() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let import_request = method_a_request(fixture("canonical-opening-balances.csv"));
    let preview = imports::preview(&database, &state, &import_request)
        .await
        .expect("preview canonical file");
    imports::commit(
        &database,
        &state,
        &commit_request(&preview, &import_request),
    )
    .await
    .expect("commit canonical file");

    let report = reports::get(
        &database,
        &state,
        &request(ReportKind::ImportBatches, None, None),
    )
    .await
    .expect("import batches report");
    assert_eq!(report.title, "Import batches (imported records)");
    assert_eq!(
        report
            .columns
            .iter()
            .map(|column| column.key)
            .collect::<Vec<_>>(),
        vec![
            "import_date",
            "file",
            "method",
            "rows",
            "original",
            "payments",
            "outstanding"
        ]
    );
    assert_eq!(report.rows.len(), 1);
    assert_eq!(cell(&report, 0, "rows").text, "3");
    assert_eq!(cell(&report, 0, "method").text, "Opening balances");
    assert_eq!(cell(&report, 0, "original").money_cents, Some(422_700));
    assert_eq!(report.totals[column_index(&report, "rows")], Some(3));
    assert_eq!(
        report.totals[column_index(&report, "original")],
        Some(422_700)
    );
    assert_eq!(report.totals[column_index(&report, "payments")], Some(0));
    assert_eq!(
        report.totals[column_index(&report, "outstanding")],
        Some(422_700)
    );
}

fn statement_request(
    customer_id: Option<&str>,
    from: Option<&str>,
    to: Option<&str>,
) -> ReportRequest {
    ReportRequest {
        kind: ReportKind::Statement,
        from: from.map(str::to_string),
        to: to.map(str::to_string),
        customer_id: customer_id.map(str::to_string),
    }
}

#[tokio::test]
async fn statement_replays_full_history_with_running_balance() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let b = create_customer(&database, &state, "Test B").await;
    let debt = debts::create(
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
            "statement-b1",
            &b,
            &crypto::business_date(),
            20_000,
            "cash",
            vec![(&debt.id, 20_000)],
        ),
    )
    .await
    .expect("payment b");

    let report = reports::get(&database, &state, &statement_request(Some(&b), None, None))
        .await
        .expect("statement");

    assert_eq!(report.kind, ReportKind::Statement);
    assert_eq!(
        report
            .columns
            .iter()
            .map(|column| column.key)
            .collect::<Vec<_>>(),
        vec!["date", "event", "debt", "effect", "balance"]
    );
    assert_eq!(report.rows.len(), 2);
    assert_eq!(cell(&report, 0, "event").text, "Debt recorded");
    assert_eq!(cell(&report, 0, "effect").money_cents, Some(100_000));
    assert_eq!(cell(&report, 0, "balance").money_cents, Some(100_000));
    assert_eq!(cell(&report, 1, "event").text, "Payment received");
    assert_eq!(cell(&report, 1, "effect").money_cents, Some(-20_000));
    assert_eq!(cell(&report, 1, "balance").money_cents, Some(80_000));

    let header = report.statement.expect("statement header");
    assert_eq!(header.customer_name, "Test B");
    assert_eq!(header.opening_cents, 0);
    assert_eq!(header.closing_cents, 80_000);
}

#[tokio::test]
async fn statement_replays_reversals_adjustments_and_cancellation() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let b = create_customer(&database, &state, "Test B").await;
    let debt = debts::create(
        &database,
        &state,
        debt_input(&b, 100_000, &crypto::business_date()),
    )
    .await
    .expect("debt b");
    let payment = payments::record(
        &database,
        &state,
        payment_input(
            "statement-b2",
            &b,
            &crypto::business_date(),
            20_000,
            "cash",
            vec![(&debt.id, 20_000)],
        ),
    )
    .await
    .expect("payment b");
    payments::reverse(&database, &state, &payment.payment.id, "duplicate")
        .await
        .expect("reverse payment");
    debts::increase(&database, &state, &debt.id, 10_000, "fee")
        .await
        .expect("increase debt");
    debts::cancel(&database, &state, &debt.id, "mistake")
        .await
        .expect("cancel debt");

    let report = reports::get(&database, &state, &statement_request(Some(&b), None, None))
        .await
        .expect("statement");

    assert_eq!(report.rows.len(), 5);
    let events = report
        .rows
        .iter()
        .map(|row| row[column_index(&report, "event")].text.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        events,
        vec![
            "Debt recorded",
            "Payment received",
            "Payment reversed",
            "Increase adjustment",
            "Debt cancelled"
        ]
    );
    assert_eq!(cell(&report, 1, "balance").money_cents, Some(80_000));
    assert_eq!(cell(&report, 2, "balance").money_cents, Some(100_000));
    assert_eq!(cell(&report, 3, "balance").money_cents, Some(110_000));
    assert_eq!(cell(&report, 4, "balance").money_cents, Some(0));

    let header = report.statement.expect("statement header");
    assert_eq!(header.opening_cents, 0);
    assert_eq!(header.closing_cents, 0);
}

#[tokio::test]
async fn statement_range_sets_the_opening_balance() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let b = create_customer(&database, &state, "Test B").await;
    let debt = debts::create(&database, &state, debt_input(&b, 100_000, &date_after(-2)))
        .await
        .expect("debt b");
    payments::record(
        &database,
        &state,
        payment_input(
            "statement-b3",
            &b,
            &date_after(-1),
            20_000,
            "cash",
            vec![(&debt.id, 20_000)],
        ),
    )
    .await
    .expect("payment b");

    let full = reports::get(&database, &state, &statement_request(Some(&b), None, None))
        .await
        .expect("full statement");
    let last_running = full
        .rows
        .last()
        .and_then(|row| row[column_index(&full, "balance")].money_cents)
        .expect("last running balance");
    assert_eq!(last_running, 80_000);

    let today = crypto::business_date();
    let ranged = reports::get(
        &database,
        &state,
        &statement_request(Some(&b), Some(&today), None),
    )
    .await
    .expect("ranged statement");
    assert!(ranged.rows.is_empty());
    let header = ranged.statement.expect("statement header");
    assert_eq!(header.opening_cents, last_running);
    assert_eq!(header.closing_cents, last_running);
}

#[tokio::test]
async fn statement_requires_a_customer() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let error = reports::get(&database, &state, &statement_request(None, None, None))
        .await
        .expect_err("missing customer");

    assert!(matches!(error, AppError::Validation(_)));
}

fn export_path(temp_dir: &TempDir, name: &str) -> String {
    temp_dir.path().join(name).to_string_lossy().into_owned()
}

fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).copied().map(u32::from).unwrap_or(0);
        let b2 = chunk.get(2).copied().map(u32::from).unwrap_or(0);
        let value = (b0 << 16) | (b1 << 8) | b2;
        output.push(ALPHABET[((value >> 18) & 0x3f) as usize] as char);
        output.push(ALPHABET[((value >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            output.push(ALPHABET[((value >> 6) & 0x3f) as usize] as char);
        } else {
            output.push('=');
        }
        if chunk.len() > 2 {
            output.push(ALPHABET[(value & 0x3f) as usize] as char);
        } else {
            output.push('=');
        }
    }
    output
}

#[tokio::test]
async fn csv_export_mirrors_the_report() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    seed_reconciliation_fixture(&database, &state).await;
    let path = export_path(&temp_dir, "outstanding.csv");

    let exported = reports::export_csv(
        &database,
        &state,
        &request(
            ReportKind::Outstanding,
            Some(&date_after(-2)),
            Some(&date_after(-2)),
        ),
        &path,
    )
    .await
    .expect("export csv");
    assert_eq!(exported, 2);

    let contents = std::fs::read_to_string(&path).expect("read csv");
    let contents = contents.trim_start_matches('\u{feff}');
    let lines = contents.lines().collect::<Vec<_>>();
    assert_eq!(lines[0], "Outstanding balances");
    assert!(
        lines
            .iter()
            .any(|line| line.contains("Test A") && line.contains("$500.00")),
        "{lines:?}"
    );
    let totals = lines
        .iter()
        .find(|line| line.starts_with("Totals"))
        .expect("totals line");
    assert!(totals.contains("$800.00"), "{totals}");
    assert!(totals.contains("$300.00"), "{totals}");
    assert!(totals.contains("$500.00"), "{totals}");
}

#[tokio::test]
async fn excel_export_parses_back_to_the_same_rows() {
    use calamine::{Data, Reader, open_workbook_auto};

    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    seed_reconciliation_fixture(&database, &state).await;
    let path = export_path(&temp_dir, "outstanding.xlsx");

    let exported = reports::export_excel(
        &database,
        &state,
        &request(ReportKind::Outstanding, None, None),
        &path,
    )
    .await
    .expect("export excel");
    assert_eq!(exported, 3);

    let mut workbook = open_workbook_auto(&path).expect("open workbook");
    let range = workbook
        .worksheet_range("Outstanding balances")
        .expect("worksheet");
    let rows = range.rows().collect::<Vec<_>>();
    assert_eq!(
        rows[2]
            .iter()
            .map(|cell| match cell {
                Data::String(text) => text.as_str(),
                _ => "",
            })
            .collect::<Vec<_>>(),
        vec![
            "Customer",
            "Debt date",
            "Due date",
            "Description",
            "Charged",
            "Paid",
            "Outstanding",
            "Status"
        ]
    );
    let row_b = rows[3..]
        .iter()
        .find(|row| matches!(&row[0], Data::String(text) if text == "Test B"))
        .expect("Test B row");
    let outstanding = match &row_b[6] {
        Data::Float(value) => *value,
        Data::Int(value) => *value as f64,
        other => panic!("unexpected outstanding cell: {other:?}"),
    };
    assert!((outstanding - 800.0).abs() < 1e-9, "{outstanding}");
}

#[tokio::test]
async fn csv_export_of_statement_appends_opening_and_closing() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let b = create_customer(&database, &state, "Test B").await;
    let debt = debts::create(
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
            "export-statement-b1",
            &b,
            &crypto::business_date(),
            20_000,
            "cash",
            vec![(&debt.id, 20_000)],
        ),
    )
    .await
    .expect("payment b");
    let path = export_path(&temp_dir, "statement.csv");

    reports::export_csv(
        &database,
        &state,
        &statement_request(Some(&b), None, None),
        &path,
    )
    .await
    .expect("export statement csv");

    let contents = std::fs::read_to_string(&path).expect("read csv");
    let contents = contents.trim_start_matches('\u{feff}');
    let lines = contents.lines().collect::<Vec<_>>();
    assert!(lines.contains(&"Opening,$0.00"), "{lines:?}");
    assert!(lines.contains(&"Closing,$800.00"), "{lines:?}");
}

#[tokio::test]
async fn exports_reject_wrong_extensions_and_locked_sessions() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let request = request(ReportKind::Outstanding, None, None);

    let wrong = export_path(&temp_dir, "outstanding.txt");
    let error = reports::export_csv(&database, &state, &request, &wrong)
        .await
        .expect_err("wrong extension");
    assert!(matches!(error, AppError::Validation(_)));

    let (locked_dir, locked_database) = test_database().await;
    let locked_state = security_state();
    let path = export_path(&locked_dir, "locked.csv");
    let error = reports::export_csv(&locked_database, &locked_state, &request, &path)
        .await
        .expect_err("locked session");
    assert!(matches!(error, AppError::Unauthorized(_)));
}

#[tokio::test]
async fn save_pdf_validates_magic_and_size() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = export_path(&temp_dir, "statement.pdf");

    let saved = reports::save_pdf(&database, &state, &path, "JVBERi0xLjc=")
        .await
        .expect("save pdf");
    assert_eq!(saved, path);
    let bytes = std::fs::read(&path).expect("read pdf");
    assert!(bytes.starts_with(b"%PDF-"));

    let error = reports::save_pdf(&database, &state, &path, "abc")
        .await
        .expect_err("invalid base64");
    assert!(matches!(error, AppError::Validation(_)));

    let mut oversized = b"%PDF-".to_vec();
    oversized.resize(11 * 1024 * 1024, b'A');
    let error = reports::save_pdf(&database, &state, &path, &base64_encode(&oversized))
        .await
        .expect_err("oversized pdf");
    assert!(matches!(error, AppError::Validation(_)));

    let (locked_dir, locked_database) = test_database().await;
    let locked_state = security_state();
    let locked_path = export_path(&locked_dir, "locked.pdf");
    let error = reports::save_pdf(
        &locked_database,
        &locked_state,
        &locked_path,
        "JVBERi0xLjc=",
    )
    .await
    .expect_err("locked session");
    assert!(matches!(error, AppError::Unauthorized(_)));
}
