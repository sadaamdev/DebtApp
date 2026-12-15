use std::path::{Path, PathBuf};

use app_lib::db::Database;
use app_lib::error::AppError;
use app_lib::services::auth::{self, SecurityState};
use app_lib::services::imports::{
    self, ColumnMapping, CommitRequest, CustomerChoice, DateFormat, ImportMethod, PreviewRequest,
};
use app_lib::services::{crypto, payments};
use sqlx::Row;
use tempfile::TempDir;

const TEST_KEY: [u8; 32] = [23u8; 32];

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

fn method_a_mapping() -> ColumnMapping {
    ColumnMapping {
        name: Some(0),
        phone: Some(1),
        guarantor: Some(2),
        opening_amount: Some(3),
        ..ColumnMapping::default()
    }
}

fn method_a_request(path: String) -> PreviewRequest {
    PreviewRequest {
        path,
        sheet: None,
        method: ImportMethod::OpeningBalance,
        mapping: method_a_mapping(),
        date_format: DateFormat::Iso,
        opening_balance_date: Some("2020-01-01".to_string()),
        default_payment_method: None,
    }
}

fn method_a_amount_request(path: String) -> PreviewRequest {
    PreviewRequest {
        path,
        sheet: None,
        method: ImportMethod::OpeningBalance,
        mapping: ColumnMapping {
            name: Some(0),
            opening_amount: Some(1),
            ..ColumnMapping::default()
        },
        date_format: DateFormat::Iso,
        opening_balance_date: Some("2020-01-01".to_string()),
        default_payment_method: None,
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

fn commit_request(
    preview: &imports::ImportPreview,
    request: &PreviewRequest,
    choices: Vec<CustomerChoice>,
    acknowledged: Vec<String>,
) -> CommitRequest {
    CommitRequest {
        preview: request.clone(),
        preview_sha256: preview.file.sha256.clone(),
        preview_fingerprint: preview.preview_fingerprint.clone(),
        customer_choices: choices,
        acknowledged_warnings: acknowledged,
    }
}

async fn count(database: &Database, sql: &str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(database.pool())
        .await
        .expect("run count query")
}

async fn canonical_preview(
    database: &Database,
    state: &SecurityState,
) -> (PreviewRequest, imports::ImportPreview) {
    let request = method_a_request(fixture("canonical-opening-balances.csv"));
    let preview = imports::preview(database, state, &request)
        .await
        .expect("preview canonical file");
    (request, preview)
}

#[tokio::test]
async fn inspect_csv_reports_headers_rows_and_sha() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "ledger.csv",
        "Customer,Phone\nTest A,\nTest B,610000001\n",
    );

    let inspection = imports::inspect(&database, &state, &path, None)
        .await
        .expect("inspect csv");

    assert_eq!(inspection.headers, vec!["Customer", "Phone"]);
    assert_eq!(inspection.row_count, 2);
    assert_eq!(inspection.sample_rows[1][1], "610000001");
    assert_eq!(inspection.file.format, "csv");
    assert!(inspection.sheets.is_empty());
    assert!(inspection.sheet.is_none());
    assert_eq!(inspection.file.sha256.len(), 64);
    assert!(inspection.file_already_imported.is_none());
}

#[tokio::test]
async fn inspect_rejects_duplicate_headers_and_unknown_extensions() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let duplicate = write_file(&temp_dir, "duplicate.csv", "Name,name\nA,B\n");
    let error = imports::inspect(&database, &state, &duplicate, None)
        .await
        .expect_err("duplicate headers");
    assert!(matches!(error, AppError::Validation(_)));

    let bad_extension = write_file(&temp_dir, "ledger.txt", "Name\nA\n");
    let error = imports::inspect(&database, &state, &bad_extension, None)
        .await
        .expect_err("bad extension");
    assert!(matches!(error, AppError::Validation(_)));
}

#[tokio::test]
async fn inspect_detects_semicolon_delimiter_and_strips_bom() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "semi.csv",
        "\u{feff}Customer;Amount\nTest A;10\n",
    );

    let inspection = imports::inspect(&database, &state, &path, None)
        .await
        .expect("inspect semicolon csv");

    assert_eq!(inspection.headers, vec!["Customer", "Amount"]);
    assert_eq!(inspection.row_count, 1);
}

#[tokio::test]
async fn inspect_xlsx_lists_sheets_and_reads_real_dates() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = temp_dir.path().join("ledger.xlsx");

    let mut workbook = rust_xlsxwriter::Workbook::new();
    let debts = workbook.add_worksheet();
    debts.set_name("Debts").expect("name sheet");
    debts.write_string(0, 0, "Customer").expect("header");
    debts.write_string(0, 1, "Amount").expect("header");
    debts.write_string(0, 2, "Debt date").expect("header");
    debts.write_string(1, 0, "Test Xlsx").expect("row");
    debts.write_number(1, 1, 125.0).expect("amount");
    let date = rust_xlsxwriter::ExcelDateTime::from_ymd(2024, 1, 15).expect("date");
    let format = rust_xlsxwriter::Format::new().set_num_format("yyyy-mm-dd");
    debts
        .write_datetime_with_format(1, 2, &date, &format)
        .expect("date cell");
    workbook
        .add_worksheet()
        .set_name("Empty")
        .expect("name sheet");
    workbook.save(&path).expect("save workbook");

    let inspection = imports::inspect(&database, &state, path.to_str().unwrap(), None)
        .await
        .expect("inspect xlsx");

    assert_eq!(inspection.file.format, "xlsx");
    assert_eq!(inspection.sheets.len(), 2);
    assert_eq!(inspection.sheet.as_deref(), Some("Debts"));
    assert_eq!(inspection.headers, vec!["Customer", "Amount", "Debt date"]);
    assert_eq!(inspection.sample_rows[0][0], "Test Xlsx");
    assert_eq!(inspection.sample_rows[0][2], "2024-01-15");
}

#[tokio::test]
async fn inspect_requires_an_unlocked_session() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    let path = write_file(&temp_dir, "ledger.csv", "Customer\nTest A\n");

    let error = imports::inspect(&database, &state, &path, None)
        .await
        .expect_err("locked");
    assert!(matches!(error, AppError::Unauthorized(_)));
}

#[tokio::test]
async fn canonical_sample_previews_three_opening_balances() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let (_, preview) = canonical_preview(&database, &state).await;

    assert_eq!(preview.records.len(), 3);
    assert!(preview.errors.is_empty(), "{:?}", preview.errors);
    assert!(preview.can_commit);
    assert_eq!(preview.totals.original_cents, 422_700);
    assert_eq!(preview.totals.outstanding_cents, 422_700);
    assert_eq!(preview.counts.new_customers, 3);
    assert_eq!(preview.records[0].phone, None);
    assert_eq!(
        preview.records[1].guarantor.as_deref(),
        Some("Test Guarantor")
    );
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.key == "same-name:test customer b")
    );
}

#[tokio::test]
async fn invalid_amount_blocks_the_whole_file() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "bad-amount.csv",
        "Customer,Amount\nTest A,10\nTest B,abc\n",
    );

    let preview = imports::preview(&database, &state, &method_a_amount_request(path))
        .await
        .expect("preview returns row errors");

    assert!(!preview.can_commit);
    assert_eq!(preview.errors.len(), 1);
    assert_eq!(preview.errors[0].row_number, 3);
    assert_eq!(preview.errors[0].field.as_deref(), Some("openingAmount"));
}

#[tokio::test]
async fn imports_canonical_opening_balances_in_one_batch() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let (request, preview) = canonical_preview(&database, &state).await;
    let acknowledged = preview
        .warnings
        .iter()
        .map(|warning| warning.key.clone())
        .collect();

    let detail = imports::commit(
        &database,
        &state,
        &commit_request(&preview, &request, Vec::new(), acknowledged),
    )
    .await
    .expect("commit canonical file");

    assert_eq!(detail.batch.rows_imported, 3);
    assert_eq!(detail.batch.summary.original_cents, 422_700);
    assert_eq!(detail.rows.len(), 3);
    assert_eq!(count(&database, "SELECT COUNT(*) FROM customers").await, 3);
    assert_eq!(count(&database, "SELECT COUNT(*) FROM debts").await, 3);
    assert_eq!(count(&database, "SELECT COUNT(*) FROM payments").await, 0);
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM imported_rows").await,
        3
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM financial_events WHERE event_type = 'imported_debt'"
        )
        .await,
        3
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM activity_logs WHERE action = 'import_completed'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM debts WHERE source_type = 'opening_balance' AND import_batch_id IS NOT NULL"
        )
        .await,
        3
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM customers WHERE phone IS NULL OR phone = ''"
        )
        .await,
        1
    );
    assert_eq!(count(&database, "SELECT COUNT(*) FROM guarantors").await, 1);
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM debt_guarantors").await,
        1
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(DISTINCT customer_id) FROM debts WHERE customer_id IN (SELECT id FROM customers WHERE name = 'Test Customer B')"
        )
        .await,
        2
    );
}

#[tokio::test]
async fn rejects_reimport_of_the_same_and_renamed_file() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let (request, preview) = canonical_preview(&database, &state).await;
    let acknowledged = preview
        .warnings
        .iter()
        .map(|warning| warning.key.clone())
        .collect::<Vec<_>>();

    imports::commit(
        &database,
        &state,
        &commit_request(&preview, &request, Vec::new(), acknowledged.clone()),
    )
    .await
    .expect("first import");

    let second = imports::preview(&database, &state, &request)
        .await
        .expect("second preview");
    assert!(second.file_already_imported.is_some());
    assert!(!second.can_commit);

    let error = imports::commit(
        &database,
        &state,
        &commit_request(&second, &request, Vec::new(), acknowledged.clone()),
    )
    .await
    .expect_err("second commit blocked");
    assert!(matches!(error, AppError::Conflict(_)));

    let bytes = std::fs::read(fixture("canonical-opening-balances.csv")).expect("read fixture");
    let renamed = temp_dir.path().join("renamed.csv");
    std::fs::write(&renamed, bytes).expect("write renamed copy");
    let renamed_request = method_a_request(renamed.to_string_lossy().into_owned());
    let renamed_preview = imports::preview(&database, &state, &renamed_request)
        .await
        .expect("renamed preview");
    let error = imports::commit(
        &database,
        &state,
        &commit_request(&renamed_preview, &renamed_request, Vec::new(), acknowledged),
    )
    .await
    .expect_err("renamed copy blocked");
    assert!(matches!(error, AppError::Conflict(_)));
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM import_batches").await,
        1
    );
    assert_eq!(count(&database, "SELECT COUNT(*) FROM debts").await, 3);
}

#[tokio::test]
async fn duplicate_rows_with_a_changed_file_sha_are_blocked() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let (request, preview) = canonical_preview(&database, &state).await;
    let acknowledged = preview
        .warnings
        .iter()
        .map(|warning| warning.key.clone())
        .collect::<Vec<_>>();
    imports::commit(
        &database,
        &state,
        &commit_request(&preview, &request, Vec::new(), acknowledged.clone()),
    )
    .await
    .expect("first import");

    let mut contents =
        std::fs::read_to_string(fixture("canonical-opening-balances.csv")).expect("read fixture");
    contents.push_str("\n\n");
    let changed = write_file(&temp_dir, "changed-bytes.csv", &contents);
    let changed_request = method_a_request(changed);
    let changed_preview = imports::preview(&database, &state, &changed_request)
        .await
        .expect("preview changed bytes");
    assert!(!changed_preview.can_commit);
    let error = imports::commit(
        &database,
        &state,
        &commit_request(&changed_preview, &changed_request, Vec::new(), acknowledged),
    )
    .await
    .expect_err("row hash blocks");
    assert!(matches!(
        error,
        AppError::Conflict(_) | AppError::Validation(_)
    ));
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM import_batches").await,
        1
    );
}

#[tokio::test]
async fn commit_rejects_file_changed_after_preview() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(&temp_dir, "ledger.csv", "Customer,Amount\nTest A,10\n");
    let request = method_a_amount_request(path.clone());
    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview");
    std::fs::write(&path, "Customer,Amount\nTest A,10\nTest B,20\n").expect("change file");

    let error = imports::commit(
        &database,
        &state,
        &commit_request(&preview, &request, Vec::new(), Vec::new()),
    )
    .await
    .expect_err("changed file");
    assert!(matches!(error, AppError::Conflict(_)));
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM import_batches").await,
        0
    );
}

#[tokio::test]
async fn commit_rejects_a_changed_interpretation_with_the_same_file() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let (request, preview) = canonical_preview(&database, &state).await;
    let mut changed = request.clone();
    changed.mapping.name = Some(1);

    let error = imports::commit(
        &database,
        &state,
        &commit_request(&preview, &changed, Vec::new(), Vec::new()),
    )
    .await
    .expect_err("changed mapping");
    assert!(matches!(error, AppError::Conflict(_)));
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM import_batches").await,
        0
    );
}

#[tokio::test]
async fn same_name_warning_must_be_acknowledged() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let (request, preview) = canonical_preview(&database, &state).await;

    let error = imports::commit(
        &database,
        &state,
        &commit_request(&preview, &request, Vec::new(), Vec::new()),
    )
    .await
    .expect_err("unacknowledged same-name warning");
    assert!(matches!(
        error,
        AppError::Conflict(_) | AppError::Validation(_)
    ));
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM import_batches").await,
        0
    );
}

#[tokio::test]
async fn exact_phone_suggests_an_existing_customer() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    use app_lib::services::contacts::ContactInput;
    let customer = app_lib::services::customers::create(
        &database,
        &state,
        ContactInput {
            name: "Existing Person".to_string(),
            phone: Some("610000001".to_string()),
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create customer");
    let (_, preview) = canonical_preview(&database, &state).await;

    assert_eq!(
        preview.records[1]
            .customer_match
            .suggested_customer_id
            .as_deref(),
        Some(customer.id.as_str())
    );
}

#[tokio::test]
async fn ambiguous_phone_match_can_commit_with_an_explicit_choice() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    use app_lib::services::contacts::ContactInput;
    let first = app_lib::services::customers::create(
        &database,
        &state,
        ContactInput {
            name: "Ambiguous One".to_string(),
            phone: Some("610000001".to_string()),
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create first customer");
    app_lib::services::customers::create(
        &database,
        &state,
        ContactInput {
            name: "Ambiguous Two".to_string(),
            phone: Some("610000001".to_string()),
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create second customer");
    let (request, preview) = canonical_preview(&database, &state).await;

    let ambiguous = &preview.records[1].customer_match;
    assert!(ambiguous.ambiguous);
    assert!(ambiguous.suggested_customer_id.is_none());
    assert!(preview.can_commit);

    let choices = vec![
        CustomerChoice {
            row_number: 2,
            customer_id: None,
            link_to_row: None,
        },
        CustomerChoice {
            row_number: 3,
            customer_id: Some(first.id.clone()),
            link_to_row: None,
        },
        CustomerChoice {
            row_number: 4,
            customer_id: None,
            link_to_row: None,
        },
    ];
    let detail = imports::commit(
        &database,
        &state,
        &commit_request(
            &preview,
            &request,
            choices,
            preview
                .warnings
                .iter()
                .map(|warning| warning.key.clone())
                .collect(),
        ),
    )
    .await
    .expect("commit with explicit choice");

    let row = detail
        .rows
        .iter()
        .find(|row| row.row_number == 3)
        .expect("row 3");
    assert_eq!(row.customer_id.as_deref(), Some(first.id.as_str()));
}

#[tokio::test]
async fn archived_customer_cannot_be_linked() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    use app_lib::services::contacts::ContactInput;
    let customer = app_lib::services::customers::create(
        &database,
        &state,
        ContactInput {
            name: "Archived Person".to_string(),
            phone: Some("610000001".to_string()),
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create customer");
    app_lib::services::customers::archive(&database, &state, &customer.id)
        .await
        .expect("archive customer");
    let (request, preview) = canonical_preview(&database, &state).await;
    assert!(preview.errors.is_empty());
    assert!(preview.can_commit);

    let choices = vec![CustomerChoice {
        row_number: 3,
        customer_id: Some(customer.id.clone()),
        link_to_row: None,
    }];
    let error = imports::commit(
        &database,
        &state,
        &commit_request(&preview, &request, choices, Vec::new()),
    )
    .await
    .expect_err("archived customer link");
    assert!(matches!(error, AppError::Validation(_)));
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM import_batches").await,
        0
    );
}

#[tokio::test]
async fn customer_choice_can_link_to_an_earlier_row() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let (request, preview) = canonical_preview(&database, &state).await;

    let choices = vec![
        CustomerChoice {
            row_number: 2,
            customer_id: None,
            link_to_row: None,
        },
        CustomerChoice {
            row_number: 3,
            customer_id: None,
            link_to_row: None,
        },
        CustomerChoice {
            row_number: 4,
            customer_id: None,
            link_to_row: Some(3),
        },
    ];
    let detail = imports::commit(
        &database,
        &state,
        &commit_request(
            &preview,
            &request,
            choices,
            preview
                .warnings
                .iter()
                .map(|warning| warning.key.clone())
                .collect(),
        ),
    )
    .await
    .expect("commit with row link");

    let row_three = detail
        .rows
        .iter()
        .find(|row| row.row_number == 3)
        .expect("row 3");
    let row_four = detail
        .rows
        .iter()
        .find(|row| row.row_number == 4)
        .expect("row 4");
    assert_eq!(row_three.customer_id, row_four.customer_id);
    assert_eq!(detail.batch.summary.customers_created, 2);
    assert_eq!(detail.batch.summary.customers_linked, 1);
}

#[tokio::test]
async fn customer_choice_cannot_link_to_a_later_row() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let (request, preview) = canonical_preview(&database, &state).await;

    let choices = vec![CustomerChoice {
        row_number: 3,
        customer_id: None,
        link_to_row: Some(4),
    }];
    let error = imports::commit(
        &database,
        &state,
        &commit_request(&preview, &request, choices, Vec::new()),
    )
    .await
    .expect_err("later row link");
    assert!(matches!(error, AppError::Validation(_)));
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM import_batches").await,
        0
    );
}

#[tokio::test]
async fn known_history_groups_rows_and_orders_payments() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "history.csv",
        "Customer,Original,DebtDate,DebtKey,PaymentDate,PaymentAmount,PaymentMethod\n\
         Test History,1000,2024-01-01,D1,2024-03-01,400,cash\n\
         Test History,1000,2024-01-01,D1,2024-02-01,200,cash\n",
    );
    let request = method_b_request(path);

    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview history");
    assert!(preview.errors.is_empty(), "{:?}", preview.errors);
    assert_eq!(preview.records.len(), 1);
    assert_eq!(preview.records[0].row_numbers, vec![2, 3]);
    assert_eq!(preview.totals.payment_cents, 60_000);
    assert_eq!(preview.totals.outstanding_cents, 40_000);
    assert_eq!(preview.records[0].payments[0].amount_cents, 20_000);
    assert_eq!(preview.records[0].payments[0].payment_date, "2024-02-01");
    assert_eq!(preview.records[0].payments[1].amount_cents, 40_000);

    let detail = imports::commit(
        &database,
        &state,
        &commit_request(
            &preview,
            &request,
            Vec::new(),
            preview
                .warnings
                .iter()
                .map(|warning| warning.key.clone())
                .collect(),
        ),
    )
    .await
    .expect("commit history");

    assert_eq!(detail.batch.summary.payments_created, 2);
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM payments WHERE source_type = 'imported' AND receipt_number IS NULL"
        )
        .await,
        2
    );
    let balances: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT previous_balance_cents, new_balance_cents FROM payment_allocations ORDER BY new_balance_cents DESC",
    )
    .fetch_all(database.pool())
    .await
    .expect("allocations");
    assert_eq!(balances, vec![(100_000, 80_000), (80_000, 40_000)]);
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM debts WHERE status = 'active' AND current_balance_cents = 40000"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM imported_rows WHERE payment_id IS NOT NULL"
        )
        .await,
        2
    );
}

#[tokio::test]
async fn known_history_allows_a_debt_only_anchor_row() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "history-anchor.csv",
        "Customer,Original,DebtDate,DebtKey,PaymentDate,PaymentAmount,PaymentMethod\n\
         Test Anchor,1000,2024-01-01,D1,,,\n\
         Test Anchor,1000,2024-01-01,D1,2024-02-01,200,cash\n",
    );
    let request = method_b_request(path);

    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview history");
    assert!(preview.errors.is_empty(), "{:?}", preview.errors);
    assert_eq!(preview.records.len(), 1);
    assert_eq!(preview.records[0].payments.len(), 1);
    assert_eq!(preview.totals.payment_cents, 20_000);
    assert_eq!(preview.totals.outstanding_cents, 80_000);

    let detail = imports::commit(
        &database,
        &state,
        &commit_request(
            &preview,
            &request,
            Vec::new(),
            preview
                .warnings
                .iter()
                .map(|warning| warning.key.clone())
                .collect(),
        ),
    )
    .await
    .expect("commit history");
    assert_eq!(detail.batch.summary.payments_created, 1);
}

#[tokio::test]
async fn known_history_over_allocation_blocks_the_file() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "over.csv",
        "Customer,Original,DebtDate,DebtKey,PaymentDate,PaymentAmount,PaymentMethod\n\
         Test Over,1000,2024-01-01,D1,2024-02-01,600,cash\n\
         Test Over,1000,2024-01-01,D1,2024-03-01,500,cash\n",
    );

    let preview = imports::preview(&database, &state, &method_b_request(path))
        .await
        .expect("preview");
    assert!(!preview.can_commit);
    assert!(!preview.errors.is_empty());
}

#[tokio::test]
async fn excel_blank_rows_before_the_last_data_row_are_not_discarded() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = temp_dir.path().join("blank-row.xlsx");

    let mut workbook = rust_xlsxwriter::Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("Debts").expect("name sheet");
    sheet.write_string(0, 0, "Customer").expect("header");
    sheet.write_string(0, 1, "Amount").expect("header");
    sheet.write_string(1, 0, "Test A").expect("row");
    sheet.write_number(1, 1, 10.0).expect("amount");
    sheet.write_string(3, 0, "Test B").expect("row");
    sheet.write_number(3, 1, 20.0).expect("amount");
    workbook.save(&path).expect("save workbook");

    let request = method_a_amount_request(path.to_string_lossy().into_owned());
    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview");
    assert!(!preview.can_commit);
    assert!(
        preview
            .errors
            .iter()
            .any(|error| error.code == "empty_row" && error.row_number == 3),
        "{:?}",
        preview.errors
    );
}

#[tokio::test]
async fn method_a_duplicate_rows_in_one_file_are_blocked() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "duplicate.csv",
        "Customer,Amount\nTest Duplicate,100\nTest Duplicate,100\n",
    );

    let preview = imports::preview(&database, &state, &method_a_amount_request(path))
        .await
        .expect("preview");
    assert!(!preview.can_commit);
    assert!(
        preview
            .errors
            .iter()
            .any(|error| error.code == "duplicate_row_in_file"),
        "{:?}",
        preview.errors
    );
}

#[tokio::test]
async fn known_history_single_row_over_allocation_blocks_the_file() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "single-over.csv",
        "Customer,Original,DebtDate,PaymentDate,PaymentAmount,PaymentMethod\n\
         Test Single Over,100,2024-01-01,2024-02-01,200,cash\n",
    );
    let request = PreviewRequest {
        mapping: ColumnMapping {
            name: Some(0),
            original_amount: Some(1),
            debt_date: Some(2),
            payment_date: Some(3),
            payment_amount: Some(4),
            payment_method: Some(5),
            ..ColumnMapping::default()
        },
        ..method_b_request(path)
    };

    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview");
    assert!(!preview.can_commit);
    assert!(
        preview
            .errors
            .iter()
            .any(|error| error.code == "over_allocated"),
        "{:?}",
        preview.errors
    );
}

#[tokio::test]
async fn opening_date_column_uses_the_selected_date_format() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "opening-date.csv",
        "Customer,Amount,OpeningDate\nTest DMY,100,31/01/2024\n",
    );
    let request = PreviewRequest {
        mapping: ColumnMapping {
            name: Some(0),
            opening_amount: Some(1),
            opening_date: Some(2),
            ..ColumnMapping::default()
        },
        date_format: DateFormat::Dmy,
        opening_balance_date: None,
        ..method_a_amount_request(path)
    };

    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview");
    assert!(preview.errors.is_empty(), "{:?}", preview.errors);
    assert_eq!(preview.records[0].debt_date, "2024-01-31");
}

#[tokio::test]
async fn debt_key_rows_cannot_add_a_phone_missing_from_the_anchor() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "group-phone.csv",
        "Customer,Phone,Original,DebtDate,DebtKey,PaymentDate,PaymentAmount,PaymentMethod\n\
         Test Group,,1000,2024-01-01,D1,,,\n\
         Test Group,610000001,1000,2024-01-01,D1,2024-02-01,100,cash\n",
    );
    let request = PreviewRequest {
        mapping: ColumnMapping {
            name: Some(0),
            phone: Some(1),
            original_amount: Some(2),
            debt_date: Some(3),
            debt_key: Some(4),
            payment_date: Some(5),
            payment_amount: Some(6),
            payment_method: Some(7),
            ..ColumnMapping::default()
        },
        ..method_b_request(path)
    };

    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview");
    assert!(!preview.can_commit);
    assert!(
        preview
            .errors
            .iter()
            .any(|error| error.code == "conflicting_debt_field"),
        "{:?}",
        preview.errors
    );
}

#[tokio::test]
async fn imported_payments_create_no_receipts_and_are_not_collected_today() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let today = crypto::business_date();
    let path = write_file(
        &temp_dir,
        "today.csv",
        &format!(
            "Customer,Original,DebtDate,DebtKey,PaymentDate,PaymentAmount,PaymentMethod\n\
             Test Today,1000,2024-01-01,D1,{today},200,cash\n"
        ),
    );
    let request = method_b_request(path);
    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview");
    let detail = imports::commit(
        &database,
        &state,
        &commit_request(
            &preview,
            &request,
            Vec::new(),
            preview
                .warnings
                .iter()
                .map(|warning| warning.key.clone())
                .collect(),
        ),
    )
    .await
    .expect("commit");

    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM receipt_snapshots").await,
        0
    );
    assert_eq!(
        count(
            &database,
            "SELECT COUNT(*) FROM payments WHERE receipt_number IS NOT NULL"
        )
        .await,
        0
    );
    assert_eq!(
        payments::collected_cents_on(&database, &state, &today)
            .await
            .expect("collected"),
        0
    );

    let row = sqlx::query(
        "SELECT id, customer_id, debt_id FROM imported_rows WHERE payment_id IS NOT NULL",
    )
    .fetch_one(database.pool())
    .await
    .expect("imported row");
    let customer_id: String = row.get("customer_id");
    let debt_id: String = row.get("debt_id");
    assert_eq!(Some(&customer_id), detail.rows[0].customer_id.as_ref());
    payments::record(
        &database,
        &state,
        payments::PaymentInput {
            request_id: "test-collected-today".to_string(),
            customer_id,
            payment_date: today.clone(),
            amount_cents: 5_000,
            method: "cash".to_string(),
            reference: None,
            notes: None,
            allocations: vec![payments::PaymentAllocationInput {
                debt_id,
                amount_cents: 5_000,
            }],
        },
    )
    .await
    .expect("record normal payment");

    assert_eq!(
        payments::collected_cents_on(&database, &state, &today)
            .await
            .expect("collected"),
        5_000
    );
}

#[tokio::test]
async fn error_report_is_saved_with_row_details_and_bom() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "bad.csv",
        "Customer,Amount\nTest A,10\nTest B,abc\n",
    );
    let request = method_a_amount_request(path);
    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview");
    let report_path = temp_dir.path().join("errors.csv");

    imports::save_error_report(
        &database,
        &state,
        report_path.to_str().unwrap(),
        &request,
        &preview.preview_fingerprint,
    )
    .await
    .expect("save report");

    let bytes = std::fs::read(&report_path).expect("read report");
    assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
    let text = String::from_utf8(bytes[3..].to_vec()).expect("utf8");
    assert!(text.contains("Row,Field,Code,Message,Raw row"));
    assert!(text.contains("3"));
    assert!(text.contains("openingAmount"));
    assert_eq!(
        count(&database, "SELECT COUNT(*) FROM import_batches").await,
        0
    );

    let error = imports::save_error_report(
        &database,
        &state,
        report_path.with_extension("txt").to_str().unwrap(),
        &request,
        &preview.preview_fingerprint,
    )
    .await
    .expect_err("non-csv path");
    assert!(matches!(error, AppError::Validation(_)));
}

#[tokio::test]
async fn lists_import_history_and_reads_rows() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let (request, preview) = canonical_preview(&database, &state).await;
    let detail = imports::commit(
        &database,
        &state,
        &commit_request(
            &preview,
            &request,
            Vec::new(),
            preview
                .warnings
                .iter()
                .map(|warning| warning.key.clone())
                .collect(),
        ),
    )
    .await
    .expect("commit");

    let batches = imports::list(&database, &state).await.expect("list");
    assert_eq!(batches.len(), 1);
    let loaded = imports::get(&database, &state, &detail.batch.id)
        .await
        .expect("get");
    assert_eq!(loaded.rows.len(), 3);
    assert_eq!(
        loaded.rows[0].customer_name.as_deref(),
        Some("Test Customer A")
    );

    let error = imports::get(&database, &state, "missing")
        .await
        .expect_err("missing batch");
    assert!(matches!(error, AppError::NotFound(_)));
}

#[tokio::test]
async fn opening_balance_row_without_any_date_is_an_error() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "missing-date.csv",
        "Customer,Amount,OpeningDate\nTest Missing,100,\nTest Dated,200,2024-01-01\n",
    );
    let request = PreviewRequest {
        mapping: ColumnMapping {
            name: Some(0),
            opening_amount: Some(1),
            opening_date: Some(2),
            ..ColumnMapping::default()
        },
        opening_balance_date: None,
        ..method_a_amount_request(path)
    };

    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview");
    assert!(!preview.can_commit);
    assert!(
        preview
            .errors
            .iter()
            .any(|error| error.row_number == 2 && error.field.as_deref() == Some("openingDate")),
        "{:?}",
        preview.errors
    );
    assert_eq!(preview.records.len(), 1);
}

#[tokio::test]
async fn a_file_with_only_blank_data_rows_is_rejected() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(&temp_dir, "blank-rows.csv", "Customer,Amount\n,\n");

    let request = method_a_amount_request(path);
    let error = imports::preview(&database, &state, &request)
        .await
        .expect_err("blank-only file");
    assert!(matches!(error, AppError::Validation(_)));
}

#[tokio::test]
async fn csv_rows_must_be_as_wide_as_the_header() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "short-row.csv",
        "Customer,Amount,Phone\nTest Short,100\n",
    );

    let error = imports::inspect(&database, &state, &path, None)
        .await
        .expect_err("short row");
    assert!(matches!(error, AppError::Validation(_)));

    let long = write_file(
        &temp_dir,
        "long-row.csv",
        "Customer,Amount\nTest Long,100,extra\n",
    );
    let request = method_a_amount_request(long);
    let error = imports::preview(&database, &state, &request)
        .await
        .expect_err("long row");
    assert!(matches!(error, AppError::Validation(_)));
}

#[tokio::test]
async fn keyed_rows_accept_equivalent_guarantor_spelling() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "group-guarantor.csv",
        "Customer,Original,DebtDate,DebtKey,PaymentDate,PaymentAmount,PaymentMethod,Guarantor\n\
         Test Guarantor,1000,2024-01-01,D1,2024-02-01,100,cash,Test Guarantor\n\
         Test Guarantor,1000,2024-01-01,D1,2024-03-01,100,cash,test  guarantor\n",
    );
    let request = PreviewRequest {
        mapping: ColumnMapping {
            name: Some(0),
            original_amount: Some(1),
            debt_date: Some(2),
            debt_key: Some(3),
            payment_date: Some(4),
            payment_amount: Some(5),
            payment_method: Some(6),
            guarantor: Some(7),
            ..ColumnMapping::default()
        },
        ..method_b_request(path)
    };

    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview");
    assert!(preview.errors.is_empty(), "{:?}", preview.errors);
    assert!(preview.can_commit);
}

#[tokio::test]
async fn keyed_rows_reject_an_invalid_phone_instead_of_ignoring_it() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "group-invalid-phone.csv",
        "Customer,Original,DebtDate,DebtKey,PaymentDate,PaymentAmount,PaymentMethod,Phone\n\
         Test Phone,1000,2024-01-01,D1,,,,\n\
         Test Phone,1000,2024-01-01,D1,2024-02-01,100,cash,not-a-phone\n",
    );
    let request = PreviewRequest {
        mapping: ColumnMapping {
            name: Some(0),
            original_amount: Some(1),
            debt_date: Some(2),
            debt_key: Some(3),
            payment_date: Some(4),
            payment_amount: Some(5),
            payment_method: Some(6),
            phone: Some(7),
            ..ColumnMapping::default()
        },
        ..method_b_request(path)
    };

    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview");
    assert!(!preview.can_commit);
    assert!(
        preview
            .errors
            .iter()
            .any(|error| error.row_number == 3 && error.field.as_deref() == Some("phone")),
        "{:?}",
        preview.errors
    );
}

#[tokio::test]
async fn commit_returns_rows_in_physical_order() {
    let (temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let path = write_file(
        &temp_dir,
        "interleaved-keys.csv",
        "Customer,Original,DebtDate,DebtKey,PaymentDate,PaymentAmount,PaymentMethod\n\
         Test Order,1000,2024-01-01,D1,,,\n\
         Test Order,500,2024-01-02,D2,,,\n\
         Test Order,1000,2024-01-01,D1,2024-02-01,100,cash\n",
    );
    let request = method_b_request(path);
    let preview = imports::preview(&database, &state, &request)
        .await
        .expect("preview");
    assert!(preview.errors.is_empty(), "{:?}", preview.errors);

    let detail = imports::commit(
        &database,
        &state,
        &commit_request(
            &preview,
            &request,
            Vec::new(),
            preview
                .warnings
                .iter()
                .map(|warning| warning.key.clone())
                .collect(),
        ),
    )
    .await
    .expect("commit");

    let row_numbers: Vec<u32> = detail.rows.iter().map(|row| row.row_number).collect();
    assert_eq!(row_numbers, vec![2, 3, 4]);
}
