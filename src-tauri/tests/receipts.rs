use app_lib::db::Database;
use app_lib::error::AppError;
use app_lib::services::auth::{self, SecurityState};
use app_lib::services::contacts::ContactInput;
use app_lib::services::customers;
use app_lib::services::debts::{self, DebtUpdateInput};
use app_lib::services::payments;
use app_lib::services::receipts;
use app_lib::services::{company, crypto};
use tempfile::TempDir;

const TEST_KEY: [u8; 32] = [11u8; 32];
const PNG_A: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x01];
const JPEG_B: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x02,
];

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

async fn create_customer_with_phone(
    database: &Database,
    state: &SecurityState,
    name: &str,
    phone: &str,
) -> String {
    customers::create(
        database,
        state,
        ContactInput {
            name: name.to_string(),
            phone: Some(phone.to_string()),
            address: None,
            notes: None,
        },
    )
    .await
    .expect("create customer with phone")
    .id
}

fn date_after(days: i64) -> String {
    let today = chrono::NaiveDate::parse_from_str(&crypto::business_date(), "%Y-%m-%d")
        .expect("parse business date");
    (today + chrono::Duration::days(days))
        .format("%Y-%m-%d")
        .to_string()
}

fn payment_input(
    request_id: &str,
    customer_id: &str,
    payment_date: &str,
    amount_cents: i64,
    allocations: Vec<(&str, i64)>,
) -> payments::PaymentInput {
    payments::PaymentInput {
        request_id: request_id.to_string(),
        customer_id: customer_id.to_string(),
        payment_date: payment_date.to_string(),
        amount_cents,
        method: "cash".to_string(),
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

async fn record_payment(
    database: &Database,
    state: &SecurityState,
    request_id: &str,
    customer_id: &str,
    payment_date: &str,
    amount_cents: i64,
    allocations: Vec<(&str, i64)>,
) -> payments::PaymentProfile {
    payments::record(
        database,
        state,
        payment_input(
            request_id,
            customer_id,
            payment_date,
            amount_cents,
            allocations,
        ),
    )
    .await
    .expect("record payment")
}

#[tokio::test]
async fn receipt_returns_frozen_snapshot_values() {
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

    let customer_id =
        create_customer_with_phone(&database, &state, "Receipt Customer", "555-0123").await;
    let debt_date = date_after(-10);
    insert_debt(
        &database,
        "debt-receipt",
        &customer_id,
        "Tuition",
        5000,
        5000,
        &debt_date,
        "active",
        &format!("{debt_date}T00:00:00Z"),
    )
    .await;

    let payment_date = crypto::business_date();
    let profile = record_payment(
        &database,
        &state,
        "req-receipt",
        &customer_id,
        &payment_date,
        2000,
        vec![("debt-receipt", 2000)],
    )
    .await;

    let receipt = receipts::get(&database, &state, &profile.payment.id)
        .await
        .expect("load receipt");

    assert_eq!(receipt.payment_id, profile.payment.id);
    assert_eq!(
        receipt.receipt_number,
        profile
            .payment
            .receipt_number
            .clone()
            .expect("receipt number")
    );
    assert_eq!(receipt.payment_date, payment_date);
    assert_eq!(receipt.amount_cents, 2000);
    assert_eq!(receipt.method, "cash");
    assert_eq!(receipt.reference, None);
    assert_eq!(receipt.notes, None);
    assert_eq!(receipt.status, "valid");
    assert_eq!(receipt.company.name, "Test Company");
    assert_eq!(receipt.company.address.as_deref(), Some("1 Test Road"));
    assert_eq!(receipt.company.phone.as_deref(), Some("555-0100"));
    assert_eq!(receipt.company.logo_data_url, None);
    assert_eq!(receipt.customer.name, "Receipt Customer");
    assert_eq!(receipt.customer.phone.as_deref(), Some("555-0123"));
    assert_eq!(receipt.administrator, "Owner");
    assert_eq!(receipt.total_balance_after_cents, Some(3000));
    assert_eq!(receipt.allocations.len(), 1);
    assert_eq!(receipt.allocations[0].debt_id, "debt-receipt");
    assert_eq!(
        receipt.allocations[0].description.as_deref(),
        Some("Tuition")
    );
    assert_eq!(receipt.allocations[0].debt_date, debt_date);
    assert_eq!(receipt.allocations[0].amount_cents, 2000);
    assert_eq!(receipt.allocations[0].previous_balance_cents, 5000);
    assert_eq!(receipt.allocations[0].new_balance_cents, 3000);
    assert!(receipt.reversal.is_none());
    assert!(receipt.prints.is_empty());
    assert!(!receipt.next_print_is_copy);
    assert!(!receipt.legacy);
}

#[tokio::test]
async fn receipt_is_unchanged_by_customer_debt_company_and_admin_edits() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    company::update(
        &database,
        &state,
        "Original Company".to_string(),
        Some("1 Old Road".to_string()),
        Some("555-0100".to_string()),
    )
    .await
    .expect("set company details");
    company::set_logo(&database, &state, PNG_A)
        .await
        .expect("set company logo");

    let customer_id =
        create_customer_with_phone(&database, &state, "Frozen Customer", "555-0123").await;
    let debt_date = date_after(-10);
    insert_debt(
        &database,
        "debt-frozen",
        &customer_id,
        "Original Debt",
        5000,
        5000,
        &debt_date,
        "active",
        &format!("{debt_date}T00:00:00Z"),
    )
    .await;

    let payment_date = crypto::business_date();
    let profile = record_payment(
        &database,
        &state,
        "req-frozen",
        &customer_id,
        &payment_date,
        2000,
        vec![("debt-frozen", 2000)],
    )
    .await;
    let original = receipts::get(&database, &state, &profile.payment.id)
        .await
        .expect("load original receipt");

    company::set_logo(&database, &state, JPEG_B)
        .await
        .expect("replace company logo");
    company::update(&database, &state, "Renamed Company".to_string(), None, None)
        .await
        .expect("rename company");
    customers::update(
        &database,
        &state,
        &customer_id,
        ContactInput {
            name: "Renamed Customer".to_string(),
            phone: Some("555-9999".to_string()),
            address: None,
            notes: None,
        },
    )
    .await
    .expect("rename customer");
    debts::update(
        &database,
        &state,
        "debt-frozen",
        DebtUpdateInput {
            description: Some("Renamed Debt".to_string()),
            due_date: None,
            notes: None,
            guarantor_ids: Vec::new(),
        },
    )
    .await
    .expect("rename debt");
    auth::change_display_name(&database, &state, "New Owner".to_string())
        .await
        .expect("rename administrator");

    let after = receipts::get(&database, &state, &profile.payment.id)
        .await
        .expect("reload receipt");

    assert_eq!(after.company.name, "Original Company");
    assert_eq!(after.company.address.as_deref(), Some("1 Old Road"));
    assert_eq!(after.company.phone.as_deref(), Some("555-0100"));
    assert_eq!(after.company.logo_data_url, original.company.logo_data_url);
    assert!(
        after
            .company
            .logo_data_url
            .as_deref()
            .expect("frozen logo data url")
            .starts_with("data:image/png;base64,")
    );
    assert_eq!(after.customer.name, "Frozen Customer");
    assert_eq!(after.customer.phone.as_deref(), Some("555-0123"));
    assert_eq!(
        after.allocations[0].description.as_deref(),
        Some("Original Debt")
    );
    assert_eq!(after.administrator, "Owner");
}

#[tokio::test]
async fn receipt_reports_reversal_and_keeps_snapshot() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Reversal Customer").await;
    let debt_date = date_after(-10);
    insert_debt(
        &database,
        "debt-reversal",
        &customer_id,
        "Tuition",
        5000,
        5000,
        &debt_date,
        "active",
        &format!("{debt_date}T00:00:00Z"),
    )
    .await;

    let payment_date = crypto::business_date();
    let profile = record_payment(
        &database,
        &state,
        "req-reversal",
        &customer_id,
        &payment_date,
        2000,
        vec![("debt-reversal", 2000)],
    )
    .await;
    let original = receipts::get(&database, &state, &profile.payment.id)
        .await
        .expect("load original receipt");

    let reason = "Customer returned the goods.";
    payments::reverse(&database, &state, &profile.payment.id, reason)
        .await
        .expect("reverse payment");

    let receipt = receipts::get(&database, &state, &profile.payment.id)
        .await
        .expect("load reversed receipt");

    assert_eq!(receipt.status, "reversed");
    let reversal = receipt.reversal.expect("reversal details");
    assert_eq!(reversal.reversed_on, crypto::business_date());
    assert_eq!(reversal.reason, reason);
    assert_eq!(reversal.administrator, "Owner");
    assert!(!reversal.recorded_at.is_empty());
    assert_eq!(receipt.company.name, original.company.name);
    assert_eq!(receipt.customer.name, original.customer.name);
    assert_eq!(
        receipt.allocations[0].description,
        original.allocations[0].description
    );
    assert!(!receipt.next_print_is_copy);
}

#[tokio::test]
async fn receipt_numbers_are_gap_free_and_roll_over_by_payment_year() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let customer_id = create_customer(&database, &state, "Numbering Customer").await;
    let today = chrono::NaiveDate::parse_from_str(&crypto::business_date(), "%Y-%m-%d")
        .expect("parse business date");
    let current_year = today.format("%Y").to_string();
    let previous_year = (today.format("%Y").to_string().parse::<i32>().unwrap() - 1).to_string();
    let previous_payment_date = format!("{previous_year}-12-31");
    let previous_debt_date = format!("{previous_year}-01-01");
    insert_debt(
        &database,
        "debt-numbering",
        &customer_id,
        "Tuition",
        10_000,
        10_000,
        &previous_debt_date,
        "active",
        &format!("{previous_debt_date}T00:00:00Z"),
    )
    .await;

    let previous = record_payment(
        &database,
        &state,
        "req-numbering-previous",
        &customer_id,
        &previous_payment_date,
        100,
        vec![("debt-numbering", 100)],
    )
    .await;
    assert_eq!(
        previous.payment.receipt_number.as_deref(),
        Some(format!("RCPT-{previous_year}-000001").as_str())
    );

    let first_current = record_payment(
        &database,
        &state,
        "req-numbering-current-1",
        &customer_id,
        &crypto::business_date(),
        100,
        vec![("debt-numbering", 100)],
    )
    .await;
    assert_eq!(
        first_current.payment.receipt_number.as_deref(),
        Some(format!("RCPT-{current_year}-000001").as_str())
    );

    let second_current = record_payment(
        &database,
        &state,
        "req-numbering-current-2",
        &customer_id,
        &crypto::business_date(),
        100,
        vec![("debt-numbering", 100)],
    )
    .await;
    assert_eq!(
        second_current.payment.receipt_number.as_deref(),
        Some(format!("RCPT-{current_year}-000002").as_str())
    );

    payments::reverse(
        &database,
        &state,
        &second_current.payment.id,
        "Wrong entry.",
    )
    .await
    .expect("reverse second current payment");

    let third_current = record_payment(
        &database,
        &state,
        "req-numbering-current-3",
        &customer_id,
        &crypto::business_date(),
        100,
        vec![("debt-numbering", 100)],
    )
    .await;
    assert_eq!(
        third_current.payment.receipt_number.as_deref(),
        Some(format!("RCPT-{current_year}-000003").as_str())
    );

    sqlx::query(
        "CREATE TRIGGER test_fail_numbering_snapshot \
         BEFORE INSERT ON receipt_snapshots \
         BEGIN SELECT RAISE(ABORT, 'forced numbering failure'); END",
    )
    .execute(database.pool())
    .await
    .expect("create failing snapshot trigger");
    let failed = payments::record(
        &database,
        &state,
        payment_input(
            "req-numbering-failed",
            &customer_id,
            &crypto::business_date(),
            100,
            vec![("debt-numbering", 100)],
        ),
    )
    .await;
    assert!(failed.is_err(), "forced snapshot failure must roll back");
    sqlx::query("DROP TRIGGER test_fail_numbering_snapshot")
        .execute(database.pool())
        .await
        .expect("drop failing snapshot trigger");

    let fourth_current = record_payment(
        &database,
        &state,
        "req-numbering-current-4",
        &customer_id,
        &crypto::business_date(),
        100,
        vec![("debt-numbering", 100)],
    )
    .await;
    assert_eq!(
        fourth_current.payment.receipt_number.as_deref(),
        Some(format!("RCPT-{current_year}-000004").as_str()),
        "a rolled-back sequence advance must not leave a gap"
    );
}

#[tokio::test]
async fn receipt_rejects_payments_without_snapshots_and_imported_payments() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Raw Customer").await;
    let now = crypto::now_iso();
    let payment_date = crypto::business_date();

    sqlx::query(
        "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
         VALUES ('pay-no-snapshot', 'req-no-snapshot', ?, ?, 100, 'cash', NULL, NULL, 'RCPT-2026-900001', 'new', 'valid', NULL, ?, ?)",
    )
    .bind(&customer_id)
    .bind(&payment_date)
    .bind(&now)
    .bind(&now)
    .execute(database.pool())
    .await
    .expect("insert payment without snapshot");

    sqlx::query(
        "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
         VALUES ('pay-imported', 'req-imported', ?, ?, 100, 'cash', NULL, NULL, NULL, 'imported', 'valid', NULL, ?, ?)",
    )
    .bind(&customer_id)
    .bind(&payment_date)
    .bind(&now)
    .bind(&now)
    .execute(database.pool())
    .await
    .expect("insert imported payment");

    for payment_id in ["pay-no-snapshot", "pay-imported", "pay-unknown"] {
        let error = receipts::get(&database, &state, payment_id)
            .await
            .expect_err("receipt lookup must fail");
        assert!(
            matches!(
                error,
                AppError::NotFound(ref message) if message == "This payment has no receipt."
            ),
            "unexpected error for {payment_id}: {error:?}"
        );
    }
}

#[tokio::test]
async fn receipt_reports_legacy_backfill_without_total_balance() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Legacy Receipt Customer").await;
    let now = crypto::now_iso();
    let payment_date = crypto::business_date();

    sqlx::query(
        "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
         VALUES ('pay-legacy-receipt', 'req-legacy-receipt', ?, ?, 100, 'cash', NULL, NULL, 'RCPT-2026-900002', 'new', 'valid', NULL, ?, ?)",
    )
    .bind(&customer_id)
    .bind(&payment_date)
    .bind(&now)
    .bind(&now)
    .execute(database.pool())
    .await
    .expect("insert legacy payment");
    sqlx::query(
        "INSERT INTO receipt_snapshots (payment_id, company_name, company_address, company_phone, company_logo_id, customer_name, customer_phone, administrator, total_balance_after_cents, backfilled, created_at) \
         VALUES ('pay-legacy-receipt', '', NULL, NULL, NULL, 'Legacy Receipt Customer', NULL, 'Administrator', NULL, 1, ?)",
    )
    .bind(&now)
    .execute(database.pool())
    .await
    .expect("insert legacy snapshot");

    let receipt = receipts::get(&database, &state, "pay-legacy-receipt")
        .await
        .expect("load legacy receipt");

    assert!(receipt.legacy);
    assert_eq!(receipt.total_balance_after_cents, None);
    assert_eq!(receipt.company.name, "");
    assert_eq!(receipt.administrator, "Administrator");
    assert!(receipt.allocations.is_empty());
    assert!(receipt.prints.is_empty());
}

const PDF: &[u8] = b"%PDF-1.4\n%%EOF";

fn pdf_file_count(directory: &std::path::Path) -> usize {
    match std::fs::read_dir(directory) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "pdf"))
            .count(),
        Err(_) => 0,
    }
}

#[tokio::test]
async fn first_print_is_original_and_writes_pdf() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Print Customer").await;
    let debt_date = date_after(-5);
    insert_debt(
        &database,
        "debt-print",
        &customer_id,
        "Tuition",
        5000,
        5000,
        &debt_date,
        "active",
        &format!("{debt_date}T00:00:00Z"),
    )
    .await;
    let payment_date = crypto::business_date();
    let profile = record_payment(
        &database,
        &state,
        "req-print",
        &customer_id,
        &payment_date,
        1000,
        vec![("debt-print", 1000)],
    )
    .await;
    let receipt = receipts::get(&database, &state, &profile.payment.id)
        .await
        .expect("load receipt");
    let receipts_dir = _temp_dir.path().join("receipts");

    let outcome = receipts::record_print(
        &database,
        &state,
        &receipts_dir,
        &profile.payment.id,
        "a4",
        false,
        false,
        PDF,
    )
    .await
    .expect("record first print");

    assert!(!outcome.print.is_copy);
    let path = std::path::Path::new(&outcome.file_path);
    assert!(path.exists(), "print file must exist");
    assert_eq!(std::fs::read(path).expect("read print file"), PDF);
    let file_name = path
        .file_name()
        .expect("file name")
        .to_string_lossy()
        .to_string();
    assert!(file_name.contains(&receipt.receipt_number));
    assert!(file_name.contains("a4"));
    assert!(file_name.ends_with(".pdf"));
    assert_eq!(pdf_file_count(&receipts_dir), 1);
}

#[tokio::test]
async fn later_prints_are_copies_across_formats() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Copy Customer").await;
    let debt_date = date_after(-5);
    insert_debt(
        &database,
        "debt-copy",
        &customer_id,
        "Tuition",
        5000,
        5000,
        &debt_date,
        "active",
        &format!("{debt_date}T00:00:00Z"),
    )
    .await;
    let payment_date = crypto::business_date();
    let profile = record_payment(
        &database,
        &state,
        "req-copy",
        &customer_id,
        &payment_date,
        1000,
        vec![("debt-copy", 1000)],
    )
    .await;
    let receipts_dir = _temp_dir.path().join("receipts");

    receipts::record_print(
        &database,
        &state,
        &receipts_dir,
        &profile.payment.id,
        "a4",
        false,
        false,
        PDF,
    )
    .await
    .expect("record a4 print");
    let copy = receipts::record_print(
        &database,
        &state,
        &receipts_dir,
        &profile.payment.id,
        "thermal_80mm",
        true,
        false,
        PDF,
    )
    .await
    .expect("record 80mm copy");

    assert!(copy.print.is_copy);
    assert_eq!(pdf_file_count(&receipts_dir), 2);

    let receipt = receipts::get(&database, &state, &profile.payment.id)
        .await
        .expect("load receipt after prints");
    assert_eq!(receipt.prints.len(), 2);
    assert!(receipt.next_print_is_copy);
    assert!(
        receipt
            .prints
            .iter()
            .any(|print| !print.is_copy && print.format == "a4")
    );
    assert!(
        receipt
            .prints
            .iter()
            .any(|print| print.is_copy && print.format == "thermal_80mm")
    );
}

#[tokio::test]
async fn print_rejects_stale_copy_state_without_row_or_file() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Stale Customer").await;
    let debt_date = date_after(-5);
    insert_debt(
        &database,
        "debt-stale",
        &customer_id,
        "Tuition",
        5000,
        5000,
        &debt_date,
        "active",
        &format!("{debt_date}T00:00:00Z"),
    )
    .await;
    let payment_date = crypto::business_date();
    let profile = record_payment(
        &database,
        &state,
        "req-stale",
        &customer_id,
        &payment_date,
        1000,
        vec![("debt-stale", 1000)],
    )
    .await;
    let receipts_dir = _temp_dir.path().join("receipts");

    receipts::record_print(
        &database,
        &state,
        &receipts_dir,
        &profile.payment.id,
        "a4",
        false,
        false,
        PDF,
    )
    .await
    .expect("record first print");
    let error = receipts::record_print(
        &database,
        &state,
        &receipts_dir,
        &profile.payment.id,
        "a4",
        false,
        false,
        PDF,
    )
    .await
    .expect_err("stale copy state must fail");
    assert!(matches!(error, AppError::Conflict(message) if message.contains("print state")));

    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM receipt_prints")
        .fetch_one(database.pool())
        .await
        .expect("count print rows");
    assert_eq!(rows, 1);
    assert_eq!(pdf_file_count(&receipts_dir), 1);
}

#[tokio::test]
async fn print_rejects_stale_reversal_state_without_row_or_file() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Reversal Print Customer").await;
    let debt_date = date_after(-5);
    insert_debt(
        &database,
        "debt-print-reversal",
        &customer_id,
        "Tuition",
        5000,
        5000,
        &debt_date,
        "active",
        &format!("{debt_date}T00:00:00Z"),
    )
    .await;
    let payment_date = crypto::business_date();
    let profile = record_payment(
        &database,
        &state,
        "req-print-reversal",
        &customer_id,
        &payment_date,
        1000,
        vec![("debt-print-reversal", 1000)],
    )
    .await;
    let receipts_dir = _temp_dir.path().join("receipts");

    let error = receipts::record_print(
        &database,
        &state,
        &receipts_dir,
        &profile.payment.id,
        "a4",
        false,
        true,
        PDF,
    )
    .await
    .expect_err("stale reversal state must fail");
    assert!(matches!(error, AppError::Conflict(message) if message.contains("status changed")));
    assert_eq!(pdf_file_count(&receipts_dir), 0);

    payments::reverse(&database, &state, &profile.payment.id, "Wrong entry.")
        .await
        .expect("reverse payment");
    let outcome = receipts::record_print(
        &database,
        &state,
        &receipts_dir,
        &profile.payment.id,
        "a4",
        false,
        true,
        PDF,
    )
    .await
    .expect("print reversed receipt");
    assert!(!outcome.print.is_copy);
    assert_eq!(pdf_file_count(&receipts_dir), 1);

    let stale = receipts::record_print(
        &database,
        &state,
        &receipts_dir,
        &profile.payment.id,
        "a4",
        false,
        false,
        PDF,
    )
    .await
    .expect_err("valid-state print of a reversed receipt must fail");
    assert!(matches!(stale, AppError::Conflict(_)));
}

#[tokio::test]
async fn print_rejects_invalid_format_pdf_and_legacy_receipts() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "Invalid Print Customer").await;
    let debt_date = date_after(-5);
    insert_debt(
        &database,
        "debt-invalid-print",
        &customer_id,
        "Tuition",
        5000,
        5000,
        &debt_date,
        "active",
        &format!("{debt_date}T00:00:00Z"),
    )
    .await;
    let payment_date = crypto::business_date();
    let profile = record_payment(
        &database,
        &state,
        "req-invalid-print",
        &customer_id,
        &payment_date,
        1000,
        vec![("debt-invalid-print", 1000)],
    )
    .await;
    let receipts_dir = _temp_dir.path().join("receipts");

    let invalid_format = receipts::record_print(
        &database,
        &state,
        &receipts_dir,
        &profile.payment.id,
        "thermal_58mm",
        false,
        false,
        PDF,
    )
    .await
    .expect_err("invalid format must fail");
    assert!(matches!(invalid_format, AppError::Validation(_)));

    for bytes in [Vec::new(), b"not a pdf".to_vec(), {
        let mut oversized = vec![b' '; 10 * 1024 * 1024 + 1];
        oversized[..5].copy_from_slice(b"%PDF-");
        oversized
    }] {
        let error = receipts::record_print(
            &database,
            &state,
            &receipts_dir,
            &profile.payment.id,
            "a4",
            false,
            false,
            &bytes,
        )
        .await
        .expect_err("invalid pdf must fail");
        assert!(matches!(error, AppError::Validation(_)));
    }

    let now = crypto::now_iso();
    sqlx::query(
        "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
         VALUES ('pay-legacy-print', 'req-legacy-print', ?, ?, 100, 'cash', NULL, NULL, 'RCPT-2026-900003', 'new', 'valid', NULL, ?, ?)",
    )
    .bind(&customer_id)
    .bind(&payment_date)
    .bind(&now)
    .bind(&now)
    .execute(database.pool())
    .await
    .expect("insert legacy print payment");
    sqlx::query(
        "INSERT INTO receipt_snapshots (payment_id, company_name, company_address, company_phone, company_logo_id, customer_name, customer_phone, administrator, total_balance_after_cents, backfilled, created_at) \
         VALUES ('pay-legacy-print', '', NULL, NULL, NULL, 'Invalid Print Customer', NULL, 'Administrator', NULL, 1, ?)",
    )
    .bind(&now)
    .execute(database.pool())
    .await
    .expect("insert legacy print snapshot");
    let legacy = receipts::record_print(
        &database,
        &state,
        &receipts_dir,
        "pay-legacy-print",
        "a4",
        false,
        false,
        PDF,
    )
    .await
    .expect_err("legacy blank company must not print");
    assert!(matches!(legacy, AppError::Validation(_)));

    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM receipt_prints")
        .fetch_one(database.pool())
        .await
        .expect("count print rows");
    assert_eq!(rows, 0);
    assert_eq!(pdf_file_count(&receipts_dir), 0);
}

#[tokio::test]
async fn receipt_read_model_exposes_print_history_and_next_copy() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;
    let customer_id = create_customer(&database, &state, "History Customer").await;
    let debt_date = date_after(-5);
    insert_debt(
        &database,
        "debt-history",
        &customer_id,
        "Tuition",
        5000,
        5000,
        &debt_date,
        "active",
        &format!("{debt_date}T00:00:00Z"),
    )
    .await;
    let payment_date = crypto::business_date();
    let profile = record_payment(
        &database,
        &state,
        "req-history",
        &customer_id,
        &payment_date,
        1000,
        vec![("debt-history", 1000)],
    )
    .await;
    let receipts_dir = _temp_dir.path().join("receipts");

    let first = receipts::record_print(
        &database,
        &state,
        &receipts_dir,
        &profile.payment.id,
        "a4",
        false,
        false,
        PDF,
    )
    .await
    .expect("record a4 print");
    let second = receipts::record_print(
        &database,
        &state,
        &receipts_dir,
        &profile.payment.id,
        "thermal_80mm",
        true,
        false,
        PDF,
    )
    .await
    .expect("record 80mm copy");

    let receipt = receipts::get(&database, &state, &profile.payment.id)
        .await
        .expect("load receipt history");
    assert_eq!(receipt.prints.len(), 2);
    assert!(receipt.next_print_is_copy);
    assert!(
        receipt
            .prints
            .iter()
            .all(|print| !print.printed_at.is_empty())
    );
    assert!(
        receipt
            .prints
            .iter()
            .any(|print| print.id == first.print.id && !print.is_copy)
    );
    assert!(
        receipt
            .prints
            .iter()
            .any(|print| print.id == second.print.id && print.is_copy)
    );
}
