# Milestone 8 — Import Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver safe CSV/Excel historical onboarding: explicit column mapping, Method A opening balances and Method B known history, all-or-nothing validation, duplicate blocking by file SHA-256 and normalized row hash, explicit customer matching, single-transaction commits, batch/row records, and downloadable error reports.

**Architecture:** A Rust `imports` service reads CSV with `csv` and Excel with `calamine`, validates rows into typed records, and returns a stateless preview. Commit re-reads the file, verifies the preview SHA-256, revalidates, and writes the batch, customers, guarantors, debts, imported payments, allocations, financial events, and audit entry in one `write_session`. React provides a four-step wizard (file, mapping, preview, result) plus import history.

**Tech Stack:** Rust, SQLx/SQLite, Tauri v2, calamine, csv, tauri-plugin-dialog, React 19, TanStack Query, React Router, Vitest + React Testing Library.

**Spec:** `docs/superpowers/specs/2026-12-15-milestone-8-import-design.md`

## Global Constraints

- **No migration in M8.** Use the existing `import_batches`, `imported_rows`, `debts.source_type/import_batch_id`, `payments.source_type`, and `financial_events` tables.
- All money is integer cents. Canonical sample total is exactly **422,700 cents ($4,227)**.
- Dates are canonical `YYYY-MM-DD`; timestamps are ISO-8601 UTC; row numbers are physical worksheet/CSV rows (header = row 1).
- Blanks in optional fields are stored as `NULL`, never `""`, `"Missing"`, or `"(blank)"`.
- Never invent dates, amounts, payment methods, original amounts, or guarantor details.
- Any invalid row blocks the whole file. A failed import writes **nothing**.
- Same-name customers stay separate unless the user explicitly links them; never merge by name alone.
- Imported payments have `receipt_number = NULL`, no receipt snapshot, and are excluded from `collected_cents_on`.
- Limits: 10 MiB file, 20,000 data rows, 100 columns, 200-character names, 2,000-character notes, `MAX_DEBT_CENTS` amounts.
- No real customer/company data in source, tests, fixtures, or Git.
- All eight gates must pass at the end: `npm run lint`, `npm run format:check`, `npm run build`, `npm test`, `cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo check`, `cargo test` (run from `src-tauri` for the last four).
- Every import command requires an unlocked session. Administrator identity comes from the session.
- One write transaction per commit; the balance invariant must hold before it commits.

## Review Focus

1. **Excel date cells** from a real ledger must become the same calendar date, not a serial offset or raw string. Pinned in Task 1 (inspection) and Task 4 (validation).
2. **Renamed/copied files and reformatted duplicate rows** must still be blocked by SHA-256 and normalized row hash. Pinned in Task 2 (normalization) and Task 6 (re-import).
3. **Same-name customers with different phones** must remain separate and require an explicit acknowledgement. Pinned in Task 3 (preview warning) and Task 6 (commit).
4. **Multiple payments grouped by debt key** must allocate in payment-date order and never exceed the original amount. Pinned in Task 4 (preview) and Task 7 (commit).
5. **File changes or a concurrent import between preview and commit** must write nothing. Pinned in Task 6 (SHA/race tests).

---

## File Structure

**Backend**

- `src-tauri/Cargo.toml` — add `calamine`, `csv`, `tauri-plugin-dialog`; dev `rust_xlsxwriter`.
- `src-tauri/src/services/imports/mod.rs` — public types, service API, orchestration, error report, history.
- `src-tauri/src/services/imports/file.rs` — CSV/XLSX/XLS reading, sheets, SHA-256, limits, raw cells.
- `src-tauri/src/services/imports/validate.rs` — normalization, amount/date/phone parsing, record building, hashing, matching, choices, warnings.
- `src-tauri/src/services/imports/commit.rs` — single-transaction writes and batch/row detail.
- `src-tauri/src/commands/imports.rs` — six thin Tauri commands.
- `src-tauri/src/services/contacts.rs` — extract reusable `clean_phone`.
- `src-tauri/src/services/payments.rs` — add `collected_cents_on`.
- `src-tauri/src/lib.rs`, `src-tauri/src/services/mod.rs`, `src-tauri/src/commands/mod.rs` — module/plugin/command registration.
- `src-tauri/capabilities/default.json` — `dialog:default`.
- `src-tauri/tests/imports.rs` — integration tests.
- `src-tauri/tests/fixtures/imports/canonical-opening-balances.csv` — text fixture.

**Frontend**

- `src/features/imports/api.ts` — types, command wrappers, query keys, labels.
- `src/features/imports/ImportPage.tsx` — wizard state + history shell.
- `src/features/imports/InspectStep.tsx` — file selection/sheet.
- `src/features/imports/MappingStep.tsx` — method/mapping/options.
- `src/features/imports/PreviewStep.tsx` — errors, warnings, choices, report save, commit.
- `src/features/imports/ImportHistory.tsx` — batch list/detail.
- `src/features/imports/imports.test.tsx` — frontend tests.
- `src/app/router.tsx` — replace the `/import` placeholder.
- `src/features/payments/PaymentsPage.tsx`, `PaymentProfilePage.tsx`, `payments.test.tsx` — hide receipt links for imported payments.
- `package.json` — add `@tauri-apps/plugin-dialog`.

**Docs**

- `ARCHITECTURE.md`, `DATABASE_SCHEMA.md`, `DATABASE_MIGRATIONS.md`, `README.md`, `CHANGELOG.md`, `IMPLEMENTATION_PLAN.md`, `TESTING.md`.

---

### Task 1: Import file inspection (CSV/XLSX/XLS)

**Files:**
- Modify: `src-tauri/Cargo.toml`, `src-tauri/src/lib.rs`, `src-tauri/src/services/mod.rs`, `src-tauri/src/commands/mod.rs`, `src-tauri/capabilities/default.json`
- Create: `src-tauri/src/services/imports/mod.rs`, `src-tauri/src/services/imports/file.rs`, `src-tauri/src/commands/imports.rs`, `src-tauri/tests/imports.rs`
- Test: `src-tauri/tests/imports.rs`

**Interfaces:**
- Consumes: `Database`, `SecurityState`, `auth::require_session`, `crypto::business_date`, `AppError`.
- Produces:
  - `pub enum ImportMethod { OpeningBalance, KnownHistory }` with `as_str() -> &'static str`.
  - `pub enum DateFormat { Iso, Dmy, Mdy }`.
  - `pub struct FileInfo { name, sha256, size_bytes, format, sheet }`.
  - `pub struct SheetInfo { name, row_count }`.
  - `pub struct ImportInspection { file, sheets, sheet, headers, sample_rows, row_count, file_already_imported }`.
  - `pub struct ImportBatchSummary { id, file_name, file_sha256, file_size_bytes, method, status, rows_total, rows_imported, rows_failed, import_date, created_at, summary }` and `pub struct ImportSummary` with serde defaults (fields filled in later tasks).
  - `pub(crate) struct ParsedFile { file, sheets, headers, rows }`.
  - `pub(crate) struct RawRow { row_number: u32, cells: Vec<Cell> }`.
  - `pub(crate) enum Cell { Text(String), Number(f64), Date(NaiveDate), Empty, Error(String) }`.
  - `pub(crate) fn read_file(path: &str, sheet: Option<&str>) -> AppResult<ParsedFile>`.
  - `pub(crate) fn sha256_hex(bytes: &[u8]) -> String`.
  - `pub async fn inspect(db, state, path: &str, sheet: Option<&str>) -> AppResult<ImportInspection>`.
  - Command `import_inspect(path: String, sheet: Option<String>)`.

- [ ] **Step 1: Add dependencies and plugin wiring**

Cargo: `calamine = { version = "0.26", features = ["dates"] }`, `csv = "1"`, `tauri-plugin-dialog = "2"`; dev `rust_xlsxwriter = "0.7"`. Add `tauri_plugin_dialog::init()` in `lib.rs`, create `services/imports/mod.rs` and `commands/imports.rs`, export `imports` from `services/mod.rs` and `commands/mod.rs`, and add `"dialog:default"` to the capability permissions. Register `commands::imports::import_inspect` in `generate_handler!`.

- [ ] **Step 2: Write the failing inspection tests**

In `src-tauri/tests/imports.rs`, create the standard helpers (temporary DB, `setup_admin` copied from `tests/payments.rs` including the company-name seed, `security_state`, a temp-file writer, and `count`).

Tests and assertions:

```rust
#[tokio::test]
async fn inspect_csv_reports_headers_and_physical_row_numbers() {
    // CSV: "Customer,Phone\nTest A,\nTest B,610000001\n"
    // assert headers == ["Customer","Phone"], rowCount == 2,
    // sampleRows[1][1] == "610000001", sheets is empty/None, format == "csv"
}

#[tokio::test]
async fn inspect_xlsx_lists_sheets_and_reads_real_date_cells() {
    // Generate an xlsx with sheets "Debts" and "Payments".
    // "Debts" header: Customer, Amount, Debt date; one row with a real date 2024-01-15.
    // assert sheet names contain both sheets, selected sheet "Debts",
    // and the sample date cell renders as "2024-01-15".
}

#[tokio::test]
async fn inspect_detects_semicolon_and_tab_delimiters() { /* both parse into two headers */ }

#[tokio::test]
async fn inspect_strips_utf8_bom_from_first_header() { /* header == "Customer" */ }

#[tokio::test]
async fn inspect_rejects_duplicate_headers_case_insensitively() { /* Validation */ }

#[tokio::test]
async fn inspect_rejects_unknown_extension_and_oversized_files() { /* Validation */ }

#[tokio::test]
async fn inspect_reports_an_already_imported_file_sha() {
    // Compute the file SHA, insert an import_batches row with that sha,
    // inspect, assert fileAlreadyImported.id == that batch.
}

#[tokio::test]
async fn inspect_requires_an_unlocked_session() { /* without setup -> Unauthorized */ }
```

- [ ] **Step 3: Run the tests and verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports inspect_ -- --nocapture`
Expected: compile failure (`inspect`/types missing).

- [ ] **Step 4: Implement `file.rs` and `inspect`**

- `read_file` validates extension and size, reads bytes, computes SHA, and dispatches:
  - CSV: UTF-8 (strip one BOM), detect `,`/`;`/tab by header-line counts, `csv::ReaderBuilder` with `flexible(false)`, map every record to `RawRow` with `row_number = index + 2`, cells as `Text`.
  - Excel: `open_workbook_auto`, `sheet_names`, `worksheet_range`; sheet row counts from `range.height()`; map `Data::Empty` → `Empty`, `String`/`DateTimeIso` → `Text`, `Float`/`Int` → `Number`, `DateTime` → `Date` (date part), `Bool`/error → `Error`; header row is range row 0; data rows start at range row 1 and physical row numbers are `range_row + 1`.
  - Reject empty/duplicate headers case-insensitively, no data rows, >100 columns, >20,000 rows, inconsistent CSV widths.
- `inspect` requires a session, calls `read_file`, queries `import_batches` by SHA for `file_already_imported`, and returns headers, up to five rendered sample rows (dates as `YYYY-MM-DD`, numbers as their text), and the selected sheet.
- For an xlsx, `sheet: None` selects the first non-empty sheet; `Some(name)` must exist.

- [ ] **Step 5: Run the tests and verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports inspect_ -- --nocapture`
Expected: all `inspect_*` pass.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/src/lib.rs src-tauri/src/services/mod.rs src-tauri/src/commands/mod.rs src-tauri/capabilities/default.json src-tauri/src/services/imports src-tauri/src/commands/imports.rs src-tauri/tests/imports.rs
git commit -m "feat: inspect csv and excel files for import"
```

---

### Task 2: Normalization and parsing helpers

**Files:**
- Modify: `src-tauri/src/services/contacts.rs`, `src-tauri/src/services/imports/validate.rs` (new), `src-tauri/src/services/imports/mod.rs`
- Test: unit tests in `validate.rs`; existing contact tests must stay green.

**Interfaces:**
- Consumes: `contacts::{MAX_NAME_LENGTH, MAX_NOTES_LENGTH}`, `crypto::business_date`, `sha2`.
- Produces:
  - `pub fn clean_phone(value: Option<String>) -> AppResult<(Option<String>, Option<String>)>` in `contacts.rs` (stored, normalized).
  - `pub(crate) fn normalize_text(value: &str) -> String` (trim, collapse whitespace, lowercase).
  - `pub(crate) fn clean_name(value: &str) -> AppResult<String>`.
  - `pub(crate) fn clean_optional_text(value: Option<&str>, max: usize, label: &str) -> AppResult<Option<String>>`.
  - `pub(crate) fn parse_amount_cents(value: &str) -> AppResult<i64>`.
  - `pub(crate) fn parse_date(value: &str, format: DateFormat, today: NaiveDate) -> AppResult<String>`.
  - `pub(crate) fn parse_payment_method(value: &str) -> AppResult<String>`.
  - `pub(crate) fn hash_row(kind: &str, fields: &[&str]) -> String`.
  - `pub(crate) fn today_date() -> AppResult<NaiveDate>`.

- [ ] **Step 1: Write the failing unit tests**

In `validate.rs` `#[cfg(test)]`, use a fixed `today = NaiveDate::from_ymd_opt(2026, 12, 15)`:

```rust
#[test] fn amount_accepts_plain_currency_and_one_decimal() {
    assert_eq!(parse_amount_cents("752").unwrap(), 75_200);
    assert_eq!(parse_amount_cents("$1,493.00").unwrap(), 149_300);
    assert_eq!(parse_amount_cents("1493.5").unwrap(), 149_350);
}
#[test] fn amount_rejects_zero_negative_malformed_and_excess_decimals() {
    for value in ["0", "-5", "1.234", "1,49,3", "abc", "", "100000000.01"] {
        assert!(parse_amount_cents(value).is_err(), "{value}");
    }
}
#[test] fn dates_parse_each_selected_format_and_reject_impossible_or_future() {
    assert_eq!(parse_date("2024-01-15", DateFormat::Iso, today).unwrap(), "2024-01-15");
    assert_eq!(parse_date("15/01/2024", DateFormat::Dmy, today).unwrap(), "2024-01-15");
    assert_eq!(parse_date("01/15/2024", DateFormat::Mdy, today).unwrap(), "2024-01-15");
    assert!(parse_date("2025-02-30", DateFormat::Iso, today).is_err());
    assert!(parse_date("2026-12-16", DateFormat::Iso, today).is_err());
    assert!(parse_date("1899-12-31", DateFormat::Iso, today).is_err());
}
#[test] fn payment_methods_normalize_labels_and_reject_unknown() {
    assert_eq!(parse_payment_method("EVC Plus").unwrap(), "evc_plus");
    assert_eq!(parse_payment_method("bank transfer").unwrap(), "bank_transfer");
    assert_eq!(parse_payment_method("Premier-Wallet").unwrap(), "premier_wallet");
    assert!(parse_payment_method("cheque").is_err());
}
#[test] fn hashes_are_stable_across_case_spacing_and_phone_formatting() {
    let a = hash_row("debt", &["Test A", "610 000 001", "100", "2024-01-15", ""]);
    let b = hash_row("debt", &["  test   a ", "610000001", "100", "2024-01-15", ""]);
    assert_eq!(a, b);
}
#[test] fn hash_ignores_descriptive_fields_but_changes_with_amount_or_date() {
    // Hash inputs in this task are already limited to identity fields by the
    // caller. Assert hash_row("debt", base) != hash_row("debt", changed amount/date),
    // and that adding a notes field is not part of the value list.
}
```

- [ ] **Step 2: Run the tests and verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --lib imports::validate -- --nocapture`
Expected: compile failure or failing assertions.

- [ ] **Step 3: Implement the helpers**

- `clean_phone` extracts the existing phone validation from `clean_contact`; `clean_contact` calls it.
- `clean_name` trims, rejects empty/over 200, stores trimmed as typed.
- `normalize_text` lowercases, trims, and collapses all whitespace runs to one space.
- `parse_amount_cents`: optional `$`; remove commas; require digits before an optional `.` with 1–2 digits; checked multiply/add; positive; `<= debts::MAX_DEBT_CENTS`.
- `parse_date`: accept the selected format only (ISO also accepts only `YYYY-MM-DD`; DMY accepts `/` and `-`; MDY accepts `/` and `-`), parse with `chrono::NaiveDate::parse_from_str`, require 1900-01-01..=today.
- `parse_payment_method`: lowercase, turn whitespace/hyphens into `_`, match `cash`, `evc_plus`, `sahal`, `premier_wallet`, `bank_transfer`, `other`; aliases `evc`, `premier`, `bank` may map to their codes.
- `hash_row`: SHA-256 hex of `kind`, a `|`, and each field after `normalize_text` except amounts/dates which are already canonical; use `sha2::{Digest, Sha256}`.

- [ ] **Step 4: Run the tests and verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --lib imports::validate -- --nocapture`
Expected: all pass; `cargo test --manifest-path src-tauri/Cargo.toml --test customers` still passes.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/services/contacts.rs src-tauri/src/services/imports/validate.rs
git commit -m "feat: add import normalization and parsing helpers"
```

---

### Task 3: Preview for Method A opening balances

**Files:**
- Modify: `src-tauri/src/services/imports/mod.rs`, `validate.rs`, `src-tauri/src/commands/imports.rs`, `src-tauri/src/lib.rs`
- Create: `src-tauri/tests/fixtures/imports/canonical-opening-balances.csv`
- Test: `src-tauri/tests/imports.rs`

**Interfaces:**
- Produces:
  - `pub struct ColumnMapping` (camelCase serde): `name, phone, guarantor, description, notes, opening_amount, opening_date, original_amount, debt_date, debt_key, payment_amount, payment_date, payment_method, payment_reference` all `Option<usize>`.
  - `pub struct PreviewRequest { path, sheet, method, mapping, date_format, opening_balance_date, default_payment_method }`.
  - `pub(crate) struct PaymentDraft { row_number, amount_cents, payment_date, method, reference }`.
  - `pub(crate) struct RowDraft { row_number, row_hash, payment_index: Option<usize> }`.
  - `pub(crate) struct RecordDraft { anchor_row, rows, name, phone, phone_normalized, guarantor, description, notes, original_amount_cents, debt_date, source_type, payments }`.
  - `pub struct CustomerCandidate { id, name, phone, status, reasons }`, `pub struct CustomerMatch { suggested_customer_id, candidates, ambiguous }`.
  - `pub struct PreviewRecord { row_number, row_numbers, name, phone, guarantor, original_amount_cents, debt_date, outstanding_cents, payments, issues, customer_match, warning_keys }`.
  - `pub struct RowIssue { row_number, field, code, message, raw_row }`.
  - `pub struct ImportWarning { key, kind, message, row_numbers, customer_ids }`.
  - `pub struct ImportTotals { original_cents, payment_cents, outstanding_cents }`.
  - `pub struct ImportCounts { records, debts, payments, new_customers, suggested_customers }`.
  - `pub struct ImportPreview { file, method, headers, records, errors, warnings, totals, counts, file_already_imported, can_commit }`.
  - `pub async fn preview(db, state, request: &PreviewRequest) -> AppResult<ImportPreview>`.
  - `pub(crate) fn validate_mapping(headers, method, mapping) -> AppResult<()>`.
  - `pub(crate) fn build_records(parsed, request) -> AppResult<Vec<RecordDraft>>` (Method A branch; Method B returns a placeholder `Validation` until Task 4).
  - `pub(crate) struct CustomerIndex` and `load_customer_index(pool) -> AppResult<CustomerIndex>`; `match_customer(record, index) -> CustomerMatch`.
  - Command `import_preview(request: PreviewRequest)`.

**Fixture** `canonical-opening-balances.csv`:

```csv
Customer,Phone,Guarantor,Amount
Test Customer A,,,752
Test Customer B,610000001,Test Guarantor,1493
Test Customer B,610000002,,1982
```

- [ ] **Step 1: Write the failing preview tests**

```rust
fn method_a_request(path: &str) -> imports::PreviewRequest {
    // mapping: name=0, phone=1, guarantor=2, openingAmount=3
    // dateFormat: Iso, openingBalanceDate: Some("2020-01-01")
}
async fn preview_canonical(database, state) -> ImportPreview { imports::preview(...) }

#[tokio::test]
async fn canonical_sample_previews_three_opening_balances() {
    // records.len() == 3; totals.originalCents == 422_700;
    // totals.outstandingCents == 422_700; errors empty; canCommit;
    // record 1 phone None, record 2 guarantor Some("Test Guarantor"),
    // record 3 phone Some("610000002");
    // warning key "same-name:test customer b" exists.
}
#[tokio::test] async fn invalid_amount_blocks_the_whole_file() { /* "abc" -> error field "openingAmount"; canCommit false */ }
#[tokio::test] async fn invalid_date_blocks_the_whole_file() { /* "2025-02-30" -> error field "openingDate" */ }
#[tokio::test] async fn missing_required_mapping_is_rejected() { /* name/openingAmount missing -> Validation */ }
#[tokio::test] async fn inapplicable_method_a_mapping_is_rejected() { /* debtKey mapped -> Validation */ }
#[tokio::test] async fn duplicate_rows_inside_one_file_are_errors() { /* two identical rows -> duplicate row error */ }
#[tokio::test] async fn existing_same_name_customer_is_a_warning_not_a_link() { /* create customer "Test Customer A"; preview; candidates contains it, suggested None */ }
#[tokio::test] async fn exact_phone_suggests_an_existing_customer() { /* existing phone 610000001; record 2 suggested == id */ }
#[tokio::test] async fn ambiguous_phone_sets_ambiguous() { /* two existing customers same phone -> ambiguous true */ }
#[tokio::test] async fn duplicate_file_sha_is_reported() { /* insert batch with fixture sha -> fileAlreadyImported */ }
```

- [ ] **Step 2: Run and see them fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports preview_ canonical_ -- --nocapture`
Expected: compile failure.

- [ ] **Step 3: Implement mapping validation and Method A records**

- `validate_mapping`: every mapped index `< headers.len()`; no index used twice; required fields present per method; Method A rejects `originalAmount`, `debtDate`, `debtKey`, and payment fields; Method B rejects `openingAmount`/`openingDate`; require `opening_balance_date` for Method A when `opening_date` is absent. Validate the batch date and default method here.
- `build_records` Method A:
  - Skip nothing: iterate every data row; a fully blank row before the last non-blank row adds a `RowIssue` (`empty_row`) and is not turned into a record.
  - For each row: `clean_name`, `clean_phone`, `clean_optional_text` for guarantor/description/notes, `parse_amount_cents` from `openingAmount`, date from `openingDate` or the batch date.
  - Build one `RecordDraft` with `source_type = "opening_balance"`, no payments, one `RowDraft` (`v1-debt|...`) whose hash fields are: normalized name, phone digits or empty, canonical amount, ISO date, empty debt key.
  - Record issues per row; a row with issues does not become a record but its issues still appear in the preview.
- `preview`:
  - Require session; `read_file`; validate mapping; build records; query the file SHA and existing row hashes (chunked) and customers.
  - Build `PreviewRecord`s, `ImportWarning`s, totals, counts, `canCommit` (no errors and no file/row duplicates).
  - Same-name warnings: `same-name:{normalized}` for in-file groups and `row:{n}:likely-duplicate` for existing same-name candidates. Sort/dedupe keys deterministically.
  - `ImportTotals.outstanding = original - payments` (payments empty in Method A).
- `CustomerIndex`: load `id, name, phone, phone_normalized, status` for all customers; maps by `phone_normalized` and `normalize_text(name)`. `match_customer` returns candidates with reasons `same_phone`/`same_name`, deduped by ID; suggested only when exactly one active phone match; ambiguous when >1 active phone match.
- `ImportBatchSummary` SHA lookup: select the batch fields plus `summary_json`; parse `ImportSummary` with serde defaults.

- [ ] **Step 4: Run the tests and verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports preview_ -- --nocapture`
Expected: all preview tests pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/services/imports src-tauri/src/commands/imports.rs src-tauri/src/lib.rs src-tauri/tests/imports.rs src-tauri/tests/fixtures/imports/canonical-opening-balances.csv
git commit -m "feat: preview method a opening balance imports"
```

---

### Task 4: Preview for Method B known history

**Files:**
- Modify: `src-tauri/src/services/imports/validate.rs`, `mod.rs`
- Test: `src-tauri/tests/imports.rs`

**Interfaces:**
- Consumes: Task 2 helpers, Task 3 `RecordDraft`/`PaymentDraft`/`RowDraft`/`PreviewRequest`.
- Produces: Method B behavior in `build_records`; no new public types beyond those in Task 3.

- [ ] **Step 1: Write the failing Method B tests**

Generated CSV header for these tests:
`Customer,Phone,Guarantor,Original,DebtDate,DebtKey,PaymentDate,PaymentAmount,PaymentMethod,PaymentReference`

```rust
#[tokio::test]
async fn known_history_groups_debt_key_rows_and_orders_payments() {
    // Rows: D1 Test B 1000 2024-01-01; D1 payment 2024-03-01 400 cash;
    // D1 payment 2024-02-01 200 cash.
    // One record, 3 rowNumbers, payments ordered [200, 400],
    // original 100_000, payment 60_000, outstanding 40_000.
}
#[tokio::test] async fn known_history_rejects_payment_before_debt_date() { /* payment 2023-12-31 -> error */ }
#[tokio::test] async fn known_history_rejects_over_allocation() { /* 1000 + payments 600 + 500 -> error */ }
#[tokio::test] async fn known_history_rejects_partial_payment_fields() { /* amount only -> error */ }
#[tokio::test] async fn known_history_requires_a_method_or_default() { /* blank method, no default -> error */ }
#[tokio::test] async fn default_payment_method_fills_blank_method_cells() { /* default cash -> method cash */ }
#[tokio::test] async fn other_method_requires_a_reference() { /* other + blank -> error; other + ref -> ok */ }
#[tokio::test] async fn blank_debt_key_is_an_error() { /* key "" -> error */ }
#[tokio::test] async fn conflicting_repeated_debt_fields_are_errors() { /* anchor 1000, later 900 -> error */ }
#[tokio::test] async fn payment_row_without_an_anchor_debt_row_is_an_error() { /* first row for key has no original -> error */ }
#[tokio::test] async fn known_history_without_a_key_accepts_one_inline_payment() { /* one row + payment -> record with 1 payment */ }
```

- [ ] **Step 2: Run and see them fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports known_history -- --nocapture`
Expected: failures/compile errors.

- [ ] **Step 3: Implement Method B record building**

- If `debt_key` is mapped:
  - Group rows by `normalize_text(key)`; error on blank keys.
  - First row is the anchor: require name, original amount, debt date.
  - Later rows: if name/phone/guarantor/original/date are present, they must normalize/equal the anchor (amounts/dates exact); otherwise error.
  - Each later row must contain at least one payment field; payment requires amount, date, and a method (own or default). `other` requires a reference.
  - Sort payments by `(payment_date, row_number)`; verify the running sum never exceeds the original.
  - Build `PaymentDraft`s and `RowDraft`s: anchor hash `v1-debt` or `v1-debt-payment`; payment-only rows `v1-payment` with the debt identity + payment identity.
- If no key:
  - Each row is a complete debt (name, original, date) with at most one inline payment; apply the same payment rules.
- Debt hash identity excludes guarantor/description/notes; payment hash includes payment date/amount/method/reference plus debt identity.
- Set `source_type = "imported"`; compute `outstanding_cents` from the running balance.
- Update totals/counts for payments.
- Ensure the Step 2 tests fail only because Method B is unimplemented, then pass.

- [ ] **Step 4: Run all import tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports -- --nocapture`
Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/services/imports/validate.rs src-tauri/src/services/imports/mod.rs src-tauri/tests/imports.rs
git commit -m "feat: preview method b known history imports"
```

---

### Task 5: Customer choices, warnings, and guarantor resolution

**Files:**
- Modify: `src-tauri/src/services/imports/validate.rs`, `mod.rs`
- Test: unit tests in `validate.rs`

**Interfaces:**
- Produces:
  - `pub struct CustomerChoice { row_number: u32, customer_id: Option<String>, link_to_row: Option<u32> }` (serde camelCase).
  - `pub(crate) enum CustomerResolution { Existing(String), LinkRow(u32), Create }`.
  - `pub(crate) fn resolve_customer_choices(records, choices, index) -> AppResult<Vec<CustomerResolution>>` (one per record, in record order).
  - `pub(crate) fn required_warning_keys(records, resolutions) -> AppResult<Vec<String>>`.
  - `pub(crate) fn enforce_acknowledgements(required: &[String], acknowledged: &[String]) -> AppResult<()>`.
  - `pub(crate) fn resolve_guarantors(records, existing: &GuarantorIndex) -> AppResult<Vec<Option<GuarantorResolution>>>` where `GuarantorResolution` is `Existing(String)` or `Create`.
  - `pub(crate) struct GuarantorIndex` loaded from `guarantors` by normalized name.

- [ ] **Step 1: Write the failing unit tests**

```rust
#[test] fn exact_phone_choice_links_existing() { /* choice customerId -> Existing */ }
#[test] fn omitted_choice_uses_unique_phone_suggestion() { /* -> Existing */ }
#[test] fn ambiguous_match_without_a_choice_is_a_conflict() { /* -> Conflict */ }
#[test] fn link_to_earlier_row_is_allowed_and_later_row_is_rejected() { /* -> LinkRow / Validation */ }
#[test] fn archived_customer_cannot_be_linked() { /* -> Validation */ }
#[test] fn same_name_create_requires_acknowledgement() { /* required contains key; missing -> Validation */ }
#[test] fn linking_either_candidate_removes_the_warning() { /* required empty/other */ }
#[test] fn acknowledgement_set_is_deterministic() { /* sorted/deduped */ }
#[test] fn guarantor_unique_exact_name_links_and_duplicates_create() { /* Existing vs Create */ }
#[test] fn one_guarantor_per_normalized_name_per_file() { /* two records "Test Guarantor" -> one Create */ }
```

- [ ] **Step 2: Run and see them fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --lib imports::validate -- --nocapture`
Expected: compile failure.

- [ ] **Step 3: Implement resolution**

- Validate choices: one per anchor row; an anchor must exist; `customer_id` and `link_to_row` are mutually exclusive; `link_to_row` must be an earlier anchor; the linked customer must exist and be active.
- Default omitted choices: unique active exact-phone suggestion → `Existing`; otherwise `Create`. Ambiguous → `Conflict`.
- `required_warning_keys`: recompute warnings after resolutions. A warning remains when a record creates a new customer with same-name candidates, or when same-name in-file records remain separate. Keys sorted/deduped.
- `enforce_acknowledgements`: every required key must be present; error lists the missing keys.
- Guarantors: load `id, name, status`; map normalized name to active IDs. For each record with a guarantor name, link only if exactly one active match; otherwise create, reusing one create per normalized name within the file.

- [ ] **Step 4: Run the tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --lib imports::validate -- --nocapture`
Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/services/imports/validate.rs src-tauri/src/services/imports/mod.rs
git commit -m "feat: resolve import customer and guarantor matches"
```

---

### Task 6: Commit Method A in one transaction

**Files:**
- Create: `src-tauri/src/services/imports/commit.rs`
- Modify: `src-tauri/src/services/imports/mod.rs`, `src-tauri/src/commands/imports.rs`, `src-tauri/src/lib.rs`
- Test: `src-tauri/tests/imports.rs`

**Interfaces:**
- Produces:
  - `pub struct CommitRequest { #[serde(flatten)] preview: PreviewRequest, preview_sha256: String, preview_fingerprint: String, customer_choices: Vec<CustomerChoice>, acknowledged_warnings: Vec<String> }`.
  - `pub(crate) fn preview_fingerprint(file_sha256: &str, request: &PreviewRequest) -> String` (SHA-256 of a canonical JSON object containing the file SHA and every interpretation option).
  - `pub struct ImportBatchDetail { batch: ImportBatchSummary, rows: Vec<ImportRowDetail> }`.
  - `pub struct ImportRowDetail { row_number, customer_id, customer_name, debt_id, payment_id, row_hash, created_at }`.
  - `pub async fn commit(db, state, request: &CommitRequest) -> AppResult<ImportBatchDetail>`.
  - `pub(crate) async fn write_batch(connection, actor, parsed, preview, resolutions, guarantors) -> AppResult<ImportBatchDetail>`.
  - Command `import_commit(request: CommitRequest)`.

- [ ] **Step 1: Write the failing commit tests**

```rust
#[tokio::test]
async fn imports_canonical_opening_balances_in_one_batch() {
    // preview canonical; ack all warning keys; commit.
    // Assert batch.rowsImported == 3, summary totals 422_700,
    // 3 customers, 3 debts, 0 payments, 3 imported_rows,
    // 3 imported_debt events, 1 import_completed audit row,
    // all debts source_type == "opening_balance" and import_batch_id == batch.id,
    // Test Customer A phone/guarantor NULL, both Test Customer B ids distinct.
}
#[tokio::test] async fn rejects_reimport_of_the_identical_file() { /* second commit -> Conflict; counts unchanged */ }
#[tokio::test] async fn rejects_a_renamed_copy_of_an_imported_file() { /* copy bytes to new name -> Conflict by sha */ }
#[tokio::test] async fn commit_rejects_a_changed_file_after_preview() { /* preview, append a row, commit -> Conflict; no batch */ }
#[tokio::test] async fn commit_rejects_a_changed_interpretation_with_the_same_file() { /* preview name=0; commit name=1 with the preview fingerprint -> Conflict; no batch */ }
#[tokio::test] async fn invalid_commit_writes_nothing() { /* malformed file -> Validation; all counts zero */ }
#[tokio::test] async fn duplicate_row_hash_race_writes_nothing() {
    // preview canonical; insert another batch + imported_rows row using the
    // hash of canonical row 2; commit -> Conflict/Validation; no new batch/debts.
}
#[tokio::test] async fn exact_phone_links_an_existing_customer() {
    // create customer phone 610000001; preview; choose that customer for both
    // B rows? Row 2 suggested, row 3 has a different phone; assert row 2 links.
}
#[tokio::test] async fn same_name_warning_must_be_acknowledged() {
    // commit with no acks -> Conflict/Validation; no writes.
}
#[tokio::test] async fn guarantor_is_created_and_linked_once() {
    // canonical; count guarantors == 1; one debt_guarantors row.
}
#[tokio::test] async fn opening_balance_date_can_come_from_a_row_column() {
    // CSV with an OpeningDate column; request has no batch date;
    // assert each debt_date matches its row.
}
```

- [ ] **Step 2: Run and see them fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports commit_ imports_canonical -- --nocapture`
Expected: compile failure.

- [ ] **Step 3: Implement commit**

- `commit`:
  1. `auth::require_session` (capture actor).
  2. `read_file` and compare `sha256_hex` to `preview_sha256`; recompute `preview_fingerprint(file_sha, request)` and compare to the request value. Mismatch → `Conflict("The file or mapping changed after preview. Preview it again.")`.
  3. Query `import_batches` by SHA; existing → `Conflict` naming the batch date/ID.
  4. Re-run `preview`; if errors → `Validation` with the error count; the UI re-previews for the report.
  5. Load the customer/guarantor indexes, resolve choices and acknowledgements; any failure → `Conflict`/`Validation` with a clear message.
  6. Query existing row hashes; any conflict → `Conflict` naming the row.
  7. `write_session` with all data; inside, re-check the SHA, choices (active customers), row hashes, then call `write_batch`.
- `write_batch`:
  - Insert `import_batches`; insert the batch `activity_logs` row via `audit::insert_for_entity_returning_id` (action `import_completed`, entity `import_batch`, details with file name/hash/method/counts/totals).
  - For each record: resolve/create the customer; resolve/create guarantors and link `debt_guarantors`; insert the debt with the final balance/status; insert `imported_debt`; insert `imported_rows` for each `RowDraft`.
  - Use `crypto::new_uuid`, `crypto::now_iso`, `crypto::business_date`.
  - Method A debt values: original = balance = amount, `due_date NULL`, `source_type='opening_balance'`, `recorded_business_date` = today, `import_batch_id` = batch.
  - Build the summary with counts/totals and acknowledged keys; serialize to `summary_json`.
  - Return `ImportBatchDetail` with rows carrying customer names.
- Add the command and register it.

- [ ] **Step 4: Run all import tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports -- --nocapture`
Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/services/imports src-tauri/src/commands/imports.rs src-tauri/src/lib.rs src-tauri/tests/imports.rs
git commit -m "feat: commit opening balance imports in one transaction"
```

---

### Task 7: Commit Method B payments and collected totals

**Files:**
- Modify: `src-tauri/src/services/imports/commit.rs`, `src-tauri/src/services/payments.rs`, `src-tauri/tests/imports.rs`

**Interfaces:**
- Produces:
  - Method B writes in `write_batch`: payments, allocations, `imported_payment` events, `imported_rows.payment_id`.
  - `pub async fn collected_cents_on(db: &Database, state: &SecurityState, business_date: &str) -> AppResult<i64>`.

- [ ] **Step 1: Write the failing tests**

```rust
#[tokio::test]
async fn imports_known_history_with_two_payments() {
    // One debt 1000 (2024-01-01), payments 200 (2024-02-01) and 400 (2024-03-01).
    // Assert balance 40_000, status active, 2 payments source_type imported,
    // 2 allocations with before/after [100000->80000, 80000->40000],
    // 2 imported_payment events on the payment dates,
    // imported_rows payment_id set on both payment rows.
}
#[tokio::test]
async fn imported_payments_create_no_receipts_or_snapshots() {
    // Commit Method B with a payment today.
    // Assert receipt_number IS NULL, receipt_snapshots count 0,
    // receipt_sequences count unchanged.
}
#[tokio::test]
async fn collected_today_counts_only_new_payments() {
    // Commit an imported payment of 200 today; record a normal payment of 50 today;
    // assert collected_cents_on(today) == 5_000.
}
#[tokio::test]
async fn known_history_over_allocation_writes_nothing() { /* preview/commit -> error; zero batches/debts/payments */ }
#[tokio::test] async fn fully_paid_imported_debt_gets_paid_status() { /* original 500, payment 500 -> status paid, balance 0 */ }
```

- [ ] **Step 2: Run and see them fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports known_history_ imported_payments collected_ -- --nocapture`
Expected: failures.

- [ ] **Step 3: Implement**

- In `write_batch`, when `record.payments` is non-empty:
  - Insert each payment with `request_id = format!("import:{}:{}", batch_id, row_number)`, `receipt_number NULL`, `source_type 'imported'`, `status 'valid'`.
  - Insert the allocation with the precomputed previous/new balance and `crypto::new_uuid`.
  - Insert the `imported_payment` event with effect `-amount`, before/after, `business_date = payment_date`, `reference_type='import_batch'`, `reference_id=batch_id`, `activity_log_id=batch_log_id`.
  - Map each `RowDraft.payment_index` to the inserted payment ID for `imported_rows`.
- Insert the debt with `current_balance_cents` = original - sum(payments), `status = paid` when zero else `active`, `source_type='imported'`.
- `collected_cents_on`: require session; validate the date shape; `SELECT COALESCE(SUM(amount_cents),0) FROM payments WHERE status='valid' AND source_type='new' AND payment_date = ?`.

- [ ] **Step 4: Run all import and payment tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports --test payments -- --nocapture`
Expected: all pass (including the existing payment suite).

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/services/imports/commit.rs src-tauri/src/services/payments.rs src-tauri/tests/imports.rs
git commit -m "feat: commit known history payments and daily collection totals"
```

---

### Task 8: Error report generation and save

**Files:**
- Modify: `src-tauri/src/services/imports/mod.rs`, `src-tauri/src/commands/imports.rs`, `src-tauri/src/lib.rs`
- Test: `src-tauri/tests/imports.rs`

**Interfaces:**
- Produces:
  - `pub(crate) fn render_error_report(preview: &ImportPreview) -> String`.
  - `pub async fn save_error_report(db, state, path: &str, request: &PreviewRequest, preview_fingerprint: &str) -> AppResult<()>`.
  - Command `import_save_error_report(path: String, request: PreviewRequest, preview_fingerprint: String)`.

- [ ] **Step 1: Write the failing tests**

```rust
#[tokio::test]
async fn error_report_lists_row_field_and_message() {
    // Preview a file with a bad amount on row 3.
    // render/verify the CSV contains "Row,Field,Code,Message,Raw row",
    // "3", "openingAmount", and the raw row text.
}
#[tokio::test]
async fn saved_report_has_a_bom_and_escapes_csv() {
    // Save to temp .csv; bytes start with EF BB BF;
    // a message/raw cell containing a comma and quote round-trips through csv::Reader.
}
#[tokio::test]
async fn save_report_rejects_a_non_csv_path() { /* .txt -> Validation */ }
#[tokio::test]
async fn save_report_writes_nothing_financial() { /* all import/customer/debt counts unchanged */ }
```

- [ ] **Step 2: Run and see them fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports error_report saved_report -- --nocapture`
Expected: compile failure.

- [ ] **Step 3: Implement**

- `render_error_report`: use `csv::Writer::from_writer(Vec::new())`, header `Row,Field,Code,Message,Raw row`, one row per `preview.errors`; prefix `\u{FEFF}` to the UTF-8 string.
- `save_error_report`: require session; path must end `.csv` (case-insensitive); re-run `preview`; verify its `previewFingerprint` equals the supplied one (`Conflict` on mismatch); if errors empty → `Validation("The file has no errors to report.")`; write bytes with `std::fs::write`.
- Add and register the command.

- [ ] **Step 4: Run the tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports error_report saved_report -- --nocapture`
Expected: pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/services/imports/mod.rs src-tauri/src/commands/imports.rs src-tauri/src/lib.rs src-tauri/tests/imports.rs
git commit -m "feat: generate and save import error reports"
```

---

### Task 9: Import history list and detail

**Files:**
- Modify: `src-tauri/src/services/imports/mod.rs`, `src-tauri/src/commands/imports.rs`, `src-tauri/src/lib.rs`
- Test: `src-tauri/tests/imports.rs`

**Interfaces:**
- Produces:
  - `pub async fn list(db, state) -> AppResult<Vec<ImportBatchSummary>>`.
  - `pub async fn get(db, state, batch_id: &str) -> AppResult<ImportBatchDetail>`.
  - Commands `import_list()`, `import_get(batch_id: String)`.

- [ ] **Step 1: Write the failing tests**

```rust
#[tokio::test] async fn lists_completed_batches_newest_first() { /* two commits; ids in reverse created order */ }
#[tokio::test] async fn get_batch_returns_imported_rows_and_customer_names() { /* canonical commit; rows len 3; names present */ }
#[tokio::test] async fn unknown_batch_is_not_found() { /* NotFound */ }
#[tokio::test] async fn history_requires_an_unlocked_session() { /* Unauthorized */ }
```

- [ ] **Step 2: Run and see them fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports lists_completed get_batch unknown_batch history_requires -- --nocapture`
Expected: failures.

- [ ] **Step 3: Implement**

- Query `import_batches ORDER BY created_at DESC, id DESC`; parse `summary_json` into `ImportSummary` with serde defaults.
- `get`: load the batch or `NotFound`; join `imported_rows` to `customers` for names; order by row number.
- Add and register both commands.

- [ ] **Step 4: Run the tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test imports lists_completed get_batch unknown_batch history_requires -- --nocapture`
Expected: pass.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/services/imports/mod.rs src-tauri/src/commands/imports.rs src-tauri/src/lib.rs src-tauri/tests/imports.rs
git commit -m "feat: list and read import batches"
```

---

### Task 10: Frontend API, route, and file/mapping wizard

**Files:**
- Modify: `package.json`, `src/app/router.tsx`
- Create: `src/features/imports/api.ts`, `ImportPage.tsx`, `InspectStep.tsx`, `MappingStep.tsx`, `src/features/imports/imports.test.tsx`
- Test: `src/features/imports/imports.test.tsx`

**Interfaces:**
- Consumes: Tauri commands from Tasks 1–9; `@tauri-apps/plugin-dialog` `open`/`save`; `invokeCommand`.
- Produces:
  - `ImportMethod`, `DateFormat`, `ColumnMapping`, `PreviewRequest`, `ImportInspection`, `ImportPreview`, `ImportBatchSummary`, `ImportBatchDetail`.
  - `importsApi.inspect(path, sheet)`, `.preview(request)`, `.commit(request)`, `.list()`, `.get(batchId)`, `.saveErrorReport(path, request)`.
  - `importKeys.all`, `.list`, `.batch(id)`.
  - `ImportPage` at `/import`.

- [ ] **Step 1: Add the dialog dependency**

Run: `npm install @tauri-apps/plugin-dialog@^2`
Add `open`/`save` imports where used; keep the Rust plugin from Task 1.

- [ ] **Step 2: Write the failing wizard tests**

Mock `@tauri-apps/api/core` and `@tauri-apps/plugin-dialog`; follow the auth-status mocking pattern in `src/features/payments/payments.test.tsx`. Default `imports_list` to `[]`.

```tsx
it("chooses a csv file and shows its headers", async () => {
  // open resolves C:\ledger.csv; inspect resolves headers [Customer, Amount].
  // Click Import nav, click Choose file, assert "Customer" and "Amount" visible.
});
it("switches an excel sheet and reinspects", async () => {
  // inspect returns sheets ["Debts","Payments"]; choose Payments; assert inspect called with sheet "Payments".
});
it("blocks a file that was already imported", async () => {
  // fileAlreadyImported set; assert a blocking message and no mapping controls.
});
it("requires name and amount mappings before preview", async () => {
  // Preview button disabled until both selects have values.
});
it("sends the selected method and mapping to preview", async () => {
  // Click Preview; assert invoke("import_preview", { request: { method: "opening_balance", mapping: {...} } }).
});
```

- [ ] **Step 3: Run and see them fail**

Run: `npx vitest run src/features/imports/imports.test.tsx -t "chooses"` 
Expected: failure (module missing).

- [ ] **Step 4: Implement `api.ts`, `ImportPage`, `InspectStep`, `MappingStep`**

- `api.ts`: mirror the Rust camelCase types; `importsApi` wraps `invokeCommand`; method labels `opening_balance → "Method A — Opening balances"`, `known_history → "Method B — Known history"`.
- `ImportPage`: state `{ stage, path, inspection, sheet, method, mapping, dateFormat, openingBalanceDate, defaultPaymentMethod, preview }`; render `InspectStep`/`MappingStep`; load history with `useQuery`.
- `InspectStep`: "Choose file" calls `open({ multiple: false, filters: [{ name: "Ledger files", extensions: ["csv", "xlsx", "xls"] }] })`; then `importsApi.inspect`; sheet select reinspects; show file name/size/hash; show the existing-import block.
- `MappingStep`: method radio/select; native `<select>` per canonical field populated with headers; required markers; date-format select; Method A opening date input (required when no per-row date column); Method B default method select. Disable Preview until required mappings exist; on click call `importsApi.preview` and move to preview.
- Route: replace the `/import` placeholder with `<ImportPage />`; keep the nav item.
- Use existing error `IpcError` handling and `Button`/`Input`.

- [ ] **Step 5: Run the tests**

Run: `npx vitest run src/features/imports/imports.test.tsx`
Expected: pass.

- [ ] **Step 6: Commit**

```bash
git add package.json package-lock.json src/app/router.tsx src/features/imports/api.ts src/features/imports/ImportPage.tsx src/features/imports/InspectStep.tsx src/features/imports/MappingStep.tsx src/features/imports/imports.test.tsx
git commit -m "feat: add import file and column mapping wizard"
```

---

### Task 11: Frontend preview, warnings, error report, and commit

**Files:**
- Create: `src/features/imports/PreviewStep.tsx`
- Modify: `src/features/imports/ImportPage.tsx`, `imports.test.tsx`
- Test: `src/features/imports/imports.test.tsx`

**Interfaces:**
- Consumes: `importsApi.preview/commit/saveErrorReport`, `ImportPreview`, `CustomerChoice`.
- Produces: preview UI, choice/warning state, commit result summary.

- [ ] **Step 1: Write the failing preview tests**

```tsx
it("shows row errors and disables commit", async () => {
  // preview.errors [{rowNumber:3, field:"openingAmount", message:"..."}], canCommit false.
  // Assert the error table and a disabled "Import" button.
});
it("saves an error report through the dialog", async () => {
  // save resolves C:\errors.csv; click "Save error report";
  // assert invoke("import_save_error_report", { path: "C:\\errors.csv", request, previewFingerprint }).
});
it("requires acknowledgement of a same-name warning", async () => {
  // warning key "same-name:test customer b"; commit disabled until the checkbox is checked.
});
it("commits with customer choices and renders the batch summary", async () => {
  // record has suggestedCustomerId; commit resolves summary rowsImported 3;
  // assert commit args include previewSha256, previewFingerprint, customerChoices, acknowledgedWarnings;
  // assert "3 rows imported" and total "$4,227.00".
});
it("requires a choice for an ambiguous customer match", async () => {
  // ambiguous true; commit disabled until a candidate is selected.
});
```

- [ ] **Step 2: Run and see them fail**

Run: `npx vitest run src/features/imports/imports.test.tsx -t "preview"` 
Expected: failure.

- [ ] **Step 3: Implement `PreviewStep`**

- Summary cards: records, debts, payments, original total, outstanding total (format with `formatCents`).
- Records table: anchor row, name, amount, date, payment count, customer resolution select.
  - Options: "Create new customer", each candidate with name/phone/status (archived disabled), and for earlier records with the same name+phone, "Use customer from row N".
  - Track `choices: Map<number, CustomerChoice>`; ambiguous records start unselected.
- Warnings: checkbox per warning key; track a `Set`.
- Errors: table; "Save error report" calls `save` then `importsApi.saveErrorReport`.
- Commit: disabled when `!preview.canCommit`, any unresolved ambiguous record, or any applicable warning unchecked. On click call `importsApi.commit` with `{ ...request, previewSha256: preview.file.sha256, previewFingerprint: preview.previewFingerprint, customerChoices, acknowledgedWarnings }`; on success move to result and invalidate `imports`, `customers`, `debts`, and `payments`. On `Conflict`, show the message and re-run preview.
- Result: file, SHA-256, counts, totals, import date; "Import another file" resets.
- Error banner for `IpcError`.

- [ ] **Step 4: Run the tests**

Run: `npx vitest run src/features/imports/imports.test.tsx`
Expected: pass.

- [ ] **Step 5: Commit**

```bash
git add src/features/imports/PreviewStep.tsx src/features/imports/ImportPage.tsx src/features/imports/imports.test.tsx
git commit -m "feat: preview import rows and commit with explicit choices"
```

---

### Task 12: Import history UI

**Files:**
- Create: `src/features/imports/ImportHistory.tsx`
- Modify: `src/features/imports/ImportPage.tsx`, `imports.test.tsx`
- Test: `src/features/imports/imports.test.tsx`

**Interfaces:**
- Consumes: `importsApi.list/get`, `ImportBatchSummary`, `ImportBatchDetail`.

- [ ] **Step 1: Write the failing history tests**

```tsx
it("lists import batches newest first", async () => {
  // list returns two batches; assert file names and dates in order.
});
it("opens a batch and shows its imported rows", async () => {
  // get returns 3 rows; click the batch; assert row numbers and customer names.
});
it("shows an empty state before the first import", async () => { /* "No imports yet" */ });
```

- [ ] **Step 2: Run and see them fail**

Run: `npx vitest run src/features/imports/imports.test.tsx -t "history"` 
Expected: failure.

- [ ] **Step 3: Implement**

- `ImportHistory`: `useQuery(importKeys.list, importsApi.list)`; table with import date, file name, method label, rows, total; selecting a batch loads `importsApi.get` and shows summary + rows below/beside the table; empty state.
- Place it under the wizard on `ImportPage`.
- Use text labels alongside any status color.

- [ ] **Step 4: Run the tests**

Run: `npx vitest run src/features/imports/imports.test.tsx`
Expected: pass.

- [ ] **Step 5: Commit**

```bash
git add src/features/imports/ImportHistory.tsx src/features/imports/ImportPage.tsx src/features/imports/imports.test.tsx
git commit -m "feat: show import history and batch details"
```

---

### Task 13: Hide receipt links for imported payments

**Files:**
- Modify: `src/features/payments/PaymentsPage.tsx`, `PaymentProfilePage.tsx`, `payments.test.tsx`
- Test: `src/features/payments/payments.test.tsx`

- [ ] **Step 1: Write the failing tests**

```tsx
it("does not show a receipt link for an imported payment", async () => {
  // list returns a payment with sourceType "imported" and receiptNumber null.
  // Assert no link named "Receipt"; assert text "No receipt".
});
it("does not show a receipt link on an imported payment profile", async () => {
  // profile with sourceType "imported"; assert no "View receipt" link
  // and a note that imported payments have no receipt.
});
```

- [ ] **Step 2: Run and see them fail**

Run: `npx vitest run src/features/payments/payments.test.tsx -t "imported payment"` 
Expected: failure (link exists).

- [ ] **Step 3: Implement**

- `PaymentsPage`: render the receipt link only when `payment.sourceType !== "imported"`; otherwise render `<span className="text-xs text-muted-foreground">No receipt</span>`.
- `PaymentProfilePage`: same condition; for imported payments render a short note instead of the link.
- Keep the existing new-payment tests intact.

- [ ] **Step 4: Run the tests**

Run: `npx vitest run src/features/payments/payments.test.tsx`
Expected: pass.

- [ ] **Step 5: Commit**

```bash
git add src/features/payments/PaymentsPage.tsx src/features/payments/PaymentProfilePage.tsx src/features/payments/payments.test.tsx
git commit -m "fix: hide receipt actions for imported payments"
```

---

### Task 14: Documentation, full gates, and whole-branch review

**Files:**
- Modify: `ARCHITECTURE.md`, `DATABASE_SCHEMA.md`, `DATABASE_MIGRATIONS.md`, `README.md`, `CHANGELOG.md`, `IMPLEMENTATION_PLAN.md`, `TESTING.md`, `docs/superpowers/plans/2026-12-15-milestone-8-import.md`
- Review: whole branch with a fresh reviewer.

- [ ] **Step 1: Update documentation**

- `ARCHITECTURE.md`: imports command family now includes inspect/save error report; document the single-sheet debt-key format, stateless revalidation, exact-phone suggestion, warnings/acknowledgements, and the no-receipt rule.
- `DATABASE_SCHEMA.md` / `DATABASE_MIGRATIONS.md`: state M8 adds no migration and describe how `import_batches`/`imported_rows` are populated.
- `README.md`: add Import to the feature list.
- `CHANGELOG.md`: add the M8 entry.
- `IMPLEMENTATION_PLAN.md`: mark M8 complete with test evidence.
- `TESTING.md`: record the M8 fixture path, tests 14–16 results, and the new test counts.
- Append task evidence (command, result) to this plan as each task completes.

- [ ] **Step 2: Run every gate and capture output**

From the repo root:

```powershell
npm run lint
npm run format:check
npm run build
npm test
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
```

Expected: exit 0 for npm gates; `test result: ok` for every Rust target with 0 failures. If PowerShell reports cargo exit 1 only because of stderr progress, verify the `test result: ok` lines and `Finished` output.

- [ ] **Step 3: Fix anything the gates surface, then re-run the affected gates**

No success claims without fresh output.

- [ ] **Step 4: Request a whole-branch review**

Use `requesting-code-review`: dispatch a fresh reviewer with the branch diff against `milestone-4-customers-guarantors`, the design doc, and this plan. Ask for findings ranked Critical/Important/Minor, with file/line evidence. Fix all Critical and Important findings test-first; ledger Minors with a reason.

- [ ] **Step 5: Final verification and commit**

Re-run all eight gates after the review fixes. Commit docs/evidence separately:

```bash
git add ARCHITECTURE.md DATABASE_SCHEMA.md DATABASE_MIGRATIONS.md README.md CHANGELOG.md IMPLEMENTATION_PLAN.md TESTING.md docs/superpowers/plans/2026-12-15-milestone-8-import.md
git commit -m "docs: record milestone 8 import implementation"
```

- [ ] **Step 6: Ask the user before merging**

Report the branch, commit, gates, test counts, review verdict, and deferred minors. Ask whether to fast-forward into `milestone-4-customers-guarantors` locally, push/PR, or keep the branch. Do not merge or push without an explicit answer.

---

## Self-Review

**Spec coverage**

- FR-10 file selection/validation/mapping/preview/missing/duplicate/invalid/customer matching/error report/confirmation/single transaction/summary → Tasks 1–11.
- Method A and B → Tasks 3, 4, 6, 7.
- Never silently discard; invalid row blocks file; downloadable report → Tasks 3, 4, 8.
- Batch with file fingerprint and row references → Tasks 6, 9.
- Block file/row re-import including rename → Tasks 2, 6.
- Imported payments no receipts, not collected today → Tasks 7, 13.
- Same-name customers separate; blanks null → Tasks 3, 6.
- No invented dates/amounts/methods → Tasks 2–4.
- Tests 14–16 → Tasks 6, 7.
- Docs and gates → Task 14.

**Type consistency**

- `PreviewRequest`/`CommitRequest` camelCase flattening is used consistently from Task 3 through Task 11.
- `RecordDraft` owns `rows: Vec<RowDraft>` and `payments: Vec<PaymentDraft>`; commit maps `payment_index` to inserted IDs.
- `ImportBatchSummary` is defined once in Task 1 and reused by inspection, commit, and history.
- `collected_cents_on(db, state, business_date)` is defined in Task 7 and tested there; M9 can call it.

**Review Focus tests**

Each of the five focus lines has a named test in Tasks 1, 2, 3, 4, 6, and 7, as listed in the section.

## Task Evidence

- Tasks 1-9 (backend parse, mapping, validation, matching, commit, history, error report): `cargo test --manifest-path src-tauri/Cargo.toml --test imports` -> 35 passed, 0 failed. Fixture `src-tauri/tests/fixtures/imports/canonical-opening-balances.csv` previews and commits exactly $4,227. Review fixes added coverage for a debt-only Method B anchor row, committing an ambiguous phone match with an explicit customer choice, rejecting an archived customer, earlier/later row-link rules, a missing opening date, blank-only and header-width-mismatched files, equivalent guarantor spelling, later-row invalid phones, and physical row ordering.
- Tasks 10-13 (frontend API, wizard, history, imported-payment receipt rules): `npm test` -> 12 files, 82 tests passed; `npm run lint`, `npm run format:check`, and `npm run build` -> exit 0.
- Task 14 review: the whole-branch reviewer returned after the initial merge; Critical and Important findings were fixed test-first in the hardening pass: missing opening dates now block instead of dropping rows, blank-only files and short CSV rows are rejected, commit reuses the checked parse to close the TOCTOU window, file parsing/validation/report rendering run in blocking tasks, keyed guarantor comparisons are normalized, later-row phones use contact validation, keyed grouping is linear, and commit detail rows are sorted. A focused re-check dispatch failed on provider usage limits, so closure was verified inline against each finding with the file evidence above and the named regression tests.
- Task 14 gates: `npm run lint`, `npm run format:check`, `npm run build`, `npm test`, `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`, `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`, `cargo check --manifest-path src-tauri/Cargo.toml`, and `cargo test --manifest-path src-tauri/Cargo.toml` -> all exit 0; Rust total 136 passed, 0 failed.

