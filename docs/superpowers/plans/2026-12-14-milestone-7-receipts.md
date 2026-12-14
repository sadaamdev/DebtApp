# Milestone 7 — Receipts Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver frozen, reprintable A4 and 80mm receipts: payment-time snapshots, a company profile with a versioned logo, COPY/REVERSED marking, and PDF generation through the Windows system handler.

**Architecture:** Migration 0004 adds append-only receipt snapshot, allocation snapshot, logo, and print tables. `payments::record` writes the snapshot inside the payment transaction. New `company` and `receipts` Rust services own settings, logo validation, receipt reads, print tracking, and PDF file storage; Tauri commands stay thin. React builds one receipt document model, previews it as HTML, renders it with jsPDF, and sends base64 PDF bytes back to Rust for saving and opening.

**Tech Stack:** Rust, SQLx/SQLite, Tauri v2, React 19, TanStack Query, React Router, jsPDF, Vitest + React Testing Library.

**Spec:** `docs/superpowers/specs/2026-12-14-milestone-7-receipts-design.md` (approved 2026-12-14), plus `IMPLEMENTATION_PLAN.md` (Milestone 7), `REQUIREMENTS.md` FR-9/FR-14, `BUSINESS_RULES.md` §§Payments, Receipts, `FINANCIAL_LOGIC.md` §§Receipt Numbering, Payment Reversal, `TESTING.md` §5 tests 1–7, 9, 12, 13, §6, §7 (M7), `Debt.md` §11, `ARCHITECTURE.md` D9, D12, D14.

## Global Constraints

- Money is integer cents (USD). Floating-point math never touches financial values; only display/input formatting may divide by 100.
- Every mutation requires an unlocked session and runs in one `db.write_session` transaction with its audit entry. The balance/status invariant runs before commit.
- Payments, receipt snapshots, snapshot allocations, logos, and print rows are append-only. No code path updates or deletes them.
- A payment produces exactly one receipt number. Reversal and reprints never change or consume a number.
- New payments require a non-empty company name. The company name, customer name/phone, debt descriptions, administrator name, logo version, and total balance after payment are frozen at payment time.
- The first recorded print is ORIGINAL; every later print is COPY. Printing creates no payment, event, or audit row.
- A reversed receipt renders REVERSED with reversal date, reason, and reversing administrator. Previously generated PDF files are not revoked.
- Formats are `a4` and `thermal_80mm` only. 58mm is out of scope.
- Logos are PNG/JPEG, 1 byte–2 MiB, stored once per SHA-256, and never deleted.
- Company name ≤ 120 characters; address ≤ 300; phone ≤ 50. Notes ≤ 2000 and reversal reason ≤ 500 as already enforced.
- No real customer or company data in source, tests, or Git. Use fictional names and synthetic image bytes.
- No new Tauri plugins or filesystem capabilities. The Rust backend opens generated PDFs through the existing opener plugin.
- `npm run lint`, `npm run format:check`, `npm run build`, `npm test`, `cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo check`, and `cargo test` must pass.

## Review Focus

- A pre-M7 backfilled receipt with an empty company name and unknown total must show a legacy warning and refuse printing, not crash or print an official-looking document.
- A missing or unreadable logo must produce a text-only PDF; logo loading never blocks receipt rendering.
- Maximum-length notes (2000 characters) and reversal reasons (500 characters) on 80mm must produce a positive, content-sized page, not overflow or a collapsed document.
- Mixed formats must respect print history: an A4 original makes a later 80mm print COPY.
- Null customer phone, company address/phone, reference, and notes must be omitted cleanly, never rendered as “null” or dangling labels.

---

## File Structure

**Backend**
- Create `src-tauri/migrations/0004_receipt_snapshots.sql` — logo versions, receipt snapshots, allocation snapshots, print history, triggers, indexes, and backfill.
- Create `src-tauri/src/services/company.rs` — company settings, logo validation/versioning, company snapshot loader.
- Create `src-tauri/src/services/receipts.rs` — receipt read model, print tracking, PDF storage.
- Create `src-tauri/src/commands/company.rs` and `src-tauri/src/commands/receipts.rs` — thin handlers.
- Modify `src-tauri/src/services/settings_store.rs` — connection-level get/set helpers for atomic settings writes.
- Modify `src-tauri/src/services/mod.rs`, `src-tauri/src/commands/mod.rs`, `src-tauri/src/lib.rs` — exports, state, command registration.
- Modify `src-tauri/src/settings.rs` — add `receipts_dir`.
- Modify `src-tauri/src/services/payments.rs` — write the receipt snapshot and require a company name.
- Modify `src-tauri/src/services/crypto.rs` — expose existing base64 helpers to the crate.
- Create `src-tauri/tests/company.rs` and `src-tauri/tests/receipts.rs`; modify `src-tauri/tests/payments.rs` and `src-tauri/tests/migrations.rs`.
- Modify `src-tauri/Cargo.toml` — add `sha2`.

**Frontend**
- Create `src/features/receipts/api.ts` — receipt types, query keys, IPC methods.
- Create `src/features/receipts/document.ts` — pure receipt document model shared by preview and PDF.
- Create `src/features/receipts/pdf.ts` — jsPDF A4/80mm renderer.
- Create `src/features/receipts/ReceiptPage.tsx` — preview, print actions, print history, legacy/reversal states.
- Create `src/features/receipts/receipts.test.tsx`, `document.test.ts`, `pdf.test.ts`.
- Create `src/features/settings/api.ts` — company settings types and IPC methods.
- Modify `src/features/settings/SettingsPage.tsx` and `settings.test.tsx` — company card.
- Modify `src/features/payments/PaymentProfilePage.tsx`, `PaymentsPage.tsx`, `payments.test.tsx` — receipt links.
- Modify `src/app/router.tsx` — receipt route.
- Modify `package.json` / `package-lock.json` — add `jspdf`.

**Documentation**
- Modify `DATABASE_SCHEMA.md`, `DATABASE_MIGRATIONS.md`, `ARCHITECTURE.md`, `TESTING.md`, `IMPLEMENTATION_PLAN.md`, `README.md`, `CHANGELOG.md`.
- Update this plan’s checkboxes and Execution Evidence.

---

### Task 1: Migration 0004 — receipt snapshots, logos, and prints

**Files:**
- Create: `src-tauri/migrations/0004_receipt_snapshots.sql`
- Modify: `src-tauri/tests/migrations.rs`
- Modify: `src-tauri/tests/database.rs`
- Modify: `DATABASE_SCHEMA.md`, `DATABASE_MIGRATIONS.md`

**Interfaces:**
- Tables: `company_logos`, `receipt_snapshots`, `receipt_snapshot_allocations`, `receipt_prints`.
- Settings keys used by the backfill only: `company.name`, `company.address`, `company.phone`.
- Print formats: `a4`, `thermal_80mm`.
- Append-only triggers: `trg_company_logos_no_update`, `trg_company_logos_no_delete`, `trg_receipt_snapshots_no_update`, `trg_receipt_snapshots_no_delete`, `trg_receipt_snapshot_allocations_no_update`, `trg_receipt_snapshot_allocations_no_delete`, `trg_receipt_prints_no_update`, `trg_receipt_prints_no_delete`.
- Guard trigger: `trg_receipt_snapshots_new_only`.
- Indexes: `idx_receipt_prints_payment`, unique partial `idx_receipt_prints_original`.

- [x] **Step 1: Write the failing migration tests**

Add to `src-tauri/tests/migrations.rs`:

```rust
async fn v3_pool() -> (TempDir, SqlitePool)

#[tokio::test]
async fn migration_0004_backfills_receipt_snapshots()

#[tokio::test]
async fn migration_0004_enforces_snapshot_guards()
```

`v3_pool()` starts from `v1_pool()`, applies `0002_original_amount_correction.sql`, then applies `0003_company_payment_methods.sql` inside `BEGIN IMMEDIATE` / `COMMIT`, mirroring startup.

Seed a pre-M7 database with a customer (`Legacy Customer`), one active debt (`Tuition`, 5000 cents, debt date `2025-01-01`), one `source_type = 'new'` payment (`pay-legacy`, 2000 cents, `RCPT-2025-000001`), and one allocation (previous 5000, amount 2000, new 3000). Insert `app_settings` keys `company.name = 'Legacy Co'`, `company.address = '1 Old Road'`, and `company.phone = '555-0100'`.

Apply `0004_receipt_snapshots.sql` inside `BEGIN IMMEDIATE` / `COMMIT`.

Assert in the backfill test:
- `receipt_snapshots` has one row for `pay-legacy` with `backfilled = 1`, `company_name = 'Legacy Co'`, `customer_name = 'Legacy Customer'`, `administrator = 'Administrator'`, `company_logo_id IS NULL`, `total_balance_after_cents IS NULL`, and `created_at` equal to the payment timestamp.
- `receipt_snapshot_allocations` has one row with the copied description, debt date, amount, previous/new balance, `sequence = 0`, and the same id as the payment allocation.
- The four tables and the two indexes exist in `sqlite_master`.

Assert in the guard test, after applying 0004:
- Updating or deleting `receipt_snapshots`, `receipt_snapshot_allocations`, or `receipt_prints` fails.
- Inserting and then deleting/updating a `company_logos` row fails on the mutation.
- Inserting an invalid logo MIME type, empty bytes, or bytes longer than 2,097,152 fails.
- Inserting a second `receipt_prints` row with `is_copy = 0` for the same payment fails.
- Inserting a receipt snapshot for an `source_type = 'imported'` payment fails.

Also update `schema_contains_all_tables_and_triggers` in `src-tauri/tests/database.rs`: the table count becomes 19 and the trigger count becomes 30.

- [x] **Step 2: Run the tests to confirm failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test migrations migration_0004`
Expected: FAIL — migration 0004 does not exist.

- [x] **Step 3: Create migration 0004**

Create the four tables exactly as specified in design §6.1, including all `STRICT`, `CHECK`, `UNIQUE`, foreign-key, trigger, and index definitions. Then backfill:

```sql
INSERT INTO receipt_snapshots (
    payment_id, company_name, company_address, company_phone, company_logo_id,
    customer_name, customer_phone, administrator, total_balance_after_cents,
    backfilled, created_at
)
SELECT
    p.id,
    COALESCE((SELECT value FROM app_settings WHERE key = 'company.name'), ''),
    NULLIF((SELECT value FROM app_settings WHERE key = 'company.address'), ''),
    NULLIF((SELECT value FROM app_settings WHERE key = 'company.phone'), ''),
    NULL,
    c.name,
    c.phone,
    COALESCE((SELECT display_name FROM admin_credentials WHERE id = 1), 'Administrator'),
    NULL,
    1,
    p.created_at
FROM payments p
JOIN customers c ON c.id = p.customer_id
WHERE p.source_type = 'new';

INSERT INTO receipt_snapshot_allocations (
    id, payment_id, debt_id, description, debt_date, amount_cents,
    previous_balance_cents, new_balance_cents, sequence, created_at
)
SELECT
    pa.id,
    pa.payment_id,
    pa.debt_id,
    d.description,
    d.debt_date,
    pa.amount_cents,
    pa.previous_balance_cents,
    pa.new_balance_cents,
    ROW_NUMBER() OVER (
        PARTITION BY pa.payment_id
        ORDER BY d.debt_date, d.created_at, d.id
    ) - 1,
    pa.created_at
FROM payment_allocations pa
JOIN debts d ON d.id = pa.debt_id
JOIN receipt_snapshots rs ON rs.payment_id = pa.payment_id;
```

- [x] **Step 4: Run the migration tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test migrations migration_0004`
Run: `cargo test --manifest-path src-tauri/Cargo.toml --test database schema_contains_all_tables_and_triggers`
Expected: PASS.

- [x] **Step 5: Update the schema and migration docs**

Add the four tables, settings keys, backfill semantics, and append-only guarantees to `DATABASE_SCHEMA.md` and `DATABASE_MIGRATIONS.md`.

- [x] **Step 6: Commit**

```bash
git add src-tauri/migrations/0004_receipt_snapshots.sql src-tauri/tests/migrations.rs src-tauri/tests/database.rs DATABASE_SCHEMA.md DATABASE_MIGRATIONS.md
git commit -m "feat: add receipt snapshot schema"
```

---

### Task 2: Company settings and versioned logo backend

**Files:**
- Create: `src-tauri/src/services/company.rs`
- Create: `src-tauri/src/commands/company.rs`
- Create: `src-tauri/tests/company.rs`
- Modify: `src-tauri/src/services/settings_store.rs`
- Modify: `src-tauri/src/services/mod.rs`, `src-tauri/src/commands/mod.rs`, `src-tauri/src/lib.rs`
- Modify: `src-tauri/src/services/crypto.rs`
- Modify: `src-tauri/Cargo.toml`

**Interfaces:**
- `CompanySettings { name: String, address: Option<String>, phone: Option<String>, logo_data_url: Option<String> }`, serde camelCase.
- `company::get(db: &Database, state: &SecurityState) -> AppResult<CompanySettings>`.
- `company::update(db, state, name: String, address: Option<String>, phone: Option<String>) -> AppResult<CompanySettings>`.
- `company::set_logo(db, state, bytes: &[u8]) -> AppResult<CompanySettings>`.
- `company::remove_logo(db, state) -> AppResult<CompanySettings>`.
- `pub(crate) struct CompanySnapshot { pub(crate) name: String, pub(crate) address: Option<String>, pub(crate) phone: Option<String>, pub(crate) logo_id: Option<String> }`.
- `company::load_snapshot(connection: &mut SqliteConnection) -> AppResult<CompanySnapshot>` — errors with `Validation("Set the company name in Settings before recording payments.")` when the trimmed name is empty. Task 3 consumes this inside the payment transaction.
- `settings_store::get_raw_on(connection: &mut SqliteConnection, key: &str) -> AppResult<Option<String>>`.
- `settings_store::set_raw_on(connection: &mut SqliteConnection, key: &str, value: &str) -> AppResult<()>`.
- Commands: `company_get`, `company_update`, `company_set_logo { data_base64 }`, `company_remove_logo`.
- Settings keys: `company.name`, `company.address`, `company.phone`, `company.logo_id` (empty string means absent).
- Audit actions: `settings_company_updated`, `settings_company_logo_updated`, `settings_company_logo_removed`, entity type `settings`, entity id `company`.

- [x] **Step 1: Write the failing company tests**

Create `src-tauri/tests/company.rs` with the usual `test_database()`, `security_state()`, and `setup_admin()` helpers. Add:

```rust
#[tokio::test]
async fn company_update_persists_trimmed_values_and_audits()

#[tokio::test]
async fn company_name_is_required()

#[tokio::test]
async fn company_logo_accepts_png_and_jpeg_and_deduplicates()

#[tokio::test]
async fn company_logo_rejects_invalid_type_and_oversize()

#[tokio::test]
async fn company_logo_remove_clears_current_logo_but_keeps_history()
```

Assert:
- `update` trims the name/address/phone, stores them under the four keys, returns them, and writes one `settings_company_updated` audit row with actor `Owner`.
- A missing/blank name is a `Validation` error and writes no setting/audit row.
- `set_logo` with `PNG_MAGIC` bytes returns `Some("data:image/png;base64,...")`; calling it again with the same bytes leaves one `company_logos` row.
- Uploading `JPEG_MAGIC` bytes creates a second row and points `company.logo_id` at it.
- Plain text bytes and a 2,097,153-byte PNG are `Validation` errors.
- `remove_logo` clears the current pointer, returns `logo_data_url = None`, keeps both logo rows, and audits `settings_company_logo_removed`.

Fixtures:

```rust
const PNG_MAGIC: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00];
const JPEG_MAGIC: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00];
```

- [x] **Step 2: Run the tests to confirm failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test company`
Expected: FAIL — `company` module does not exist.

- [x] **Step 3: Implement the company service and commands**

Add `sha2 = "0.10"` to `Cargo.toml` and `crypto::{base64_encode, base64_decode}` as `pub(crate)`.

In `settings_store.rs`, add the connection-level get/set helpers with the same SQL as the pool versions; `company::load_snapshot`, `company::update`, `set_logo`, and `remove_logo` use them inside `write_session` so settings and audit commit together. Implement `load_snapshot` in this task even though Task 3 is its first caller.

`set_logo` sniffs the PNG signature (`89 50 4E 47 0D 0A 1A 0A`) or JPEG prefix (`FF D8 FF`), computes the SHA-256 hex digest, inserts only when the digest is new, points `company.logo_id` at it, and audits. `get` normalizes empty address/phone/logo keys to `None` and builds the logo data URL from `company_logos`.

Register the four commands in `lib.rs` and the modules in `services/mod.rs` / `commands/mod.rs`.

- [x] **Step 4: Run the company tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test company`
Expected: PASS.

- [x] **Step 5: Commit**

```bash
git add src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/src/services/company.rs src-tauri/src/commands/company.rs src-tauri/src/services/settings_store.rs src-tauri/src/services/crypto.rs src-tauri/src/services/mod.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs src-tauri/tests/company.rs
git commit -m "feat: add company profile and logo storage"
```

---

### Task 3: Freeze receipt data during payment recording

**Files:**
- Modify: `src-tauri/src/services/payments.rs`
- Modify: `src-tauri/tests/payments.rs`

**Interfaces:**
- Consumes: `company::load_snapshot(&mut SqliteConnection) -> AppResult<CompanySnapshot>` from Task 2.
- `payments::record` now rejects with `Validation("Set the company name in Settings before recording payments.")` when the company name is empty, before any write.
- Snapshot allocation id equals the payment allocation id; `sequence` is 0-based allocation order.

- [x] **Step 1: Write the failing snapshot tests**

In `src-tauri/tests/payments.rs`, change `setup_admin` to also seed:

```rust
INSERT INTO app_settings (key, value, updated_at)
VALUES ('company.name', 'Test Company', <now>)
ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at
```

Add:

```rust
#[tokio::test]
async fn payment_snapshot_captures_company_customer_administrator_and_allocations()

#[tokio::test]
async fn payment_snapshot_total_balance_is_after_payment()

#[tokio::test]
async fn payment_record_requires_company_name_without_writing_anything()

#[tokio::test]
async fn snapshot_failure_rolls_back_the_whole_payment()
```

Assert:
- Before recording, set address `1 Test Road` and phone `555-0100` through `company::update`; a multi-debt payment writes one snapshot with company name/address/phone, customer name/phone, administrator `Owner`, `backfilled = 0`, and the total of all non-cancelled debt balances after payment.
- Snapshot allocations are in `debt_date`, `created_at`, `id` order with `sequence` 0..n-1 and copy description, date, amount, previous balance, and new balance. Their ids match `payment_allocations.id`.
- Removing `company.name` before recording makes `record` return `Validation`, with zero payments, allocations, receipt snapshots, audit rows, and sequence rows.
- A test-only `BEFORE INSERT ON receipt_snapshots` trigger that raises `ABORT` makes `record` fail and leaves zero payments, allocations, receipt sequence rows, audit rows, snapshot rows, and debt balance changes.

- [x] **Step 2: Run the tests to confirm failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test payments payment_snapshot payment_record_requires_company snapshot_failure`
Expected: FAIL — snapshots are not written, and payments still succeed without a company name.

- [x] **Step 3: Implement snapshot creation**

In `payments::record`, after the idempotency check and before any writes:

1. Call `company::load_snapshot(&mut *connection)`; its empty-name error is the required validation.
2. Extend the customer query to read `name` and `phone`.
3. Add `description: Option<String>` to `TargetAllocation` and select `description` with the debt row.
4. Generate each allocation id once and retain it with the target.
5. After the allocation/debt update loop, compute the customer’s total balance after payment with the same `status <> 'cancelled'` sum.
6. Insert `receipt_snapshots` and then each `receipt_snapshot_allocations` row before the audit/event block.

Do not move idempotency: a duplicate request still returns the existing payment without reading company settings or writing a snapshot.

- [x] **Step 4: Run the payment tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test payments`
Expected: PASS — all existing payment tests plus the four new snapshot tests.

- [x] **Step 5: Commit**

```bash
git add src-tauri/src/services/payments.rs src-tauri/tests/payments.rs
git commit -m "feat: freeze receipt data during payment recording"
```

---

### Task 4: Receipt read model and `receipt_get`

**Files:**
- Create: `src-tauri/src/services/receipts.rs`
- Create: `src-tauri/src/commands/receipts.rs`
- Create: `src-tauri/tests/receipts.rs`
- Modify: `src-tauri/src/services/mod.rs`, `src-tauri/src/commands/mod.rs`, `src-tauri/src/lib.rs`

**Interfaces:**
- `ReceiptCompany { name: String, address: Option<String>, phone: Option<String>, logo_data_url: Option<String> }`
- `ReceiptCustomer { name: String, phone: Option<String> }`
- `ReceiptAllocation { debt_id: String, description: Option<String>, debt_date: String, amount_cents: i64, previous_balance_cents: i64, new_balance_cents: i64 }`
- `ReceiptReversal { reversed_on: String, reason: String, administrator: String, recorded_at: String }`
- `ReceiptPrint { id: String, format: String, is_copy: bool, printed_at: String }`
- `Receipt { payment_id, receipt_number, payment_date, amount_cents, method, reference, notes, status, company, customer, administrator, total_balance_after_cents, allocations, reversal, prints, next_print_is_copy, legacy }`
- `receipts::get(db: &Database, state: &SecurityState, payment_id: &str) -> AppResult<Receipt>`.
- Command: `receipt_get(payment_id) -> Receipt`.
- All structs serialize camelCase.

- [x] **Step 1: Write the failing receipt read tests**

Create `src-tauri/tests/receipts.rs` with helpers copied from `tests/payments.rs` (including the company seed). Add:

```rust
#[tokio::test]
async fn receipt_returns_frozen_snapshot_values()

#[tokio::test]
async fn receipt_is_unchanged_by_customer_debt_company_and_admin_edits()

#[tokio::test]
async fn receipt_reports_reversal_and_keeps_snapshot()

#[tokio::test]
async fn receipt_numbers_are_gap_free_and_roll_over_by_payment_year()

#[tokio::test]
async fn receipt_rejects_payments_without_snapshots_and_imported_payments()

#[tokio::test]
async fn receipt_reports_legacy_backfill_without_total_balance()
```

Assert:
- `get` returns the frozen company/customer/administrator/allocations, `legacy = false`, `next_print_is_copy = false`, and empty `prints`.
- Upload logo A before payment, then logo B after; the receipt returns A’s data URL. Rename the customer, change its phone, edit the debt description, update the company name, and rename the administrator; every receipt value is unchanged.
- Reversing the payment returns `status = "reversed"` and reversal date/reason/administrator while customer and allocation values stay frozen.
- With debts dated the previous year and payments on previous-year-12-31 plus two current-year dates, numbers are `prev-000001`, `current-000001`, `current-000002`; reversing one and recording another gives `current-000003`. Force a snapshot-insert failure after the sequence advance (test-only trigger); the next successful payment receives the next consecutive number, proving a rollback does not leave a gap.
- A payment without a snapshot (raw `source_type = 'new'` row) and an imported payment both return `NotFound("This payment has no receipt.")`.
- A raw backfilled snapshot with `backfilled = 1`, blank company, and null total returns `legacy = true` and `total_balance_after_cents = None`.

- [x] **Step 2: Run the tests to confirm failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test receipts`
Expected: FAIL — `receipts` module does not exist.

- [x] **Step 3: Implement the receipt read model**

Use one read transaction (`db.pool().begin()`) to load the payment joined to `receipt_snapshots`, the logo row by `company_logo_id`, allocations ordered by `sequence`, the reversal row, and prints ordered by `printed_at, id`. Build the logo data URL with `crypto::base64_encode`. A missing snapshot is `NotFound`. `next_print_is_copy` is `!prints.is_empty()`. Register `receipt_get`.

- [x] **Step 4: Run the receipt tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test receipts`
Expected: PASS.

- [x] **Step 5: Commit**

```bash
git add src-tauri/src/services/receipts.rs src-tauri/src/commands/receipts.rs src-tauri/src/services/mod.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs src-tauri/tests/receipts.rs
git commit -m "feat: add receipt read model"
```

---

### Task 5: Print tracking, PDF storage, and `receipt_print`

**Files:**
- Modify: `src-tauri/src/services/receipts.rs`
- Modify: `src-tauri/src/commands/receipts.rs`
- Modify: `src-tauri/src/settings.rs`
- Modify: `src-tauri/src/lib.rs`
- Modify: `src-tauri/tests/receipts.rs`

**Interfaces:**
- `PrintOutcome { print: ReceiptPrint, file_path: String }`.
- `receipts::record_print(db, state, receipts_dir: &Path, payment_id: &str, format: &str, expected_copy: bool, expected_reversed: bool, pdf: &[u8]) -> AppResult<PrintOutcome>`.
- `ReceiptPrintResult { print: ReceiptPrint, file_path: String, opened: bool }` (command return).
- Command: `receipt_print(payment_id, format, expected_copy, expected_reversed, pdf_base64)`.
- `AppPaths` gains `receipts_dir: String` (`data_dir/receipts`, created at startup).
- File name: `{receipt_number}-{format}-{print_id}.pdf`.
- PDF validation: 8 bytes–10 MiB and starts with `%PDF-`.

- [x] **Step 1: Write the failing print tests**

Append to `src-tauri/tests/receipts.rs` using a temporary directory for `receipts_dir`:

```rust
#[tokio::test]
async fn first_print_is_original_and_writes_pdf()

#[tokio::test]
async fn later_prints_are_copies_across_formats()

#[tokio::test]
async fn print_rejects_stale_copy_state_without_row_or_file()

#[tokio::test]
async fn print_rejects_stale_reversal_state_without_row_or_file()

#[tokio::test]
async fn print_rejects_invalid_format_pdf_and_legacy_receipts()

#[tokio::test]
async fn receipt_read_model_exposes_print_history_and_next_copy()
```

Use `const PDF: &[u8] = b"%PDF-1.4\n%%EOF";`. Assert:
- First `record_print` returns `is_copy = false`, writes the exact bytes to the returned path, and the file name contains the receipt number and format.
- A second print with `expected_copy = true`, including a different format, returns `is_copy = true`; `receipt_get` lists both prints in order and reports `next_print_is_copy = true`.
- A second print with stale `expected_copy = false` is a `Conflict`, leaves one print row and one PDF file.
- A print with `expected_reversed = true` against a valid payment is a `Conflict` with no row/file; after reversal, the same call succeeds.
- Invalid format, empty/non-PDF/oversized bytes, and a legacy snapshot with blank company are `Validation` errors with no row/file.
- A second original inserted directly is blocked by `idx_receipt_prints_original` (covered by Task 1; re-assert through the service conflict path).

- [x] **Step 2: Run the tests to confirm failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test receipts print_ receipt_read_model_exposes`
Expected: FAIL — printing is not implemented.

- [x] **Step 3: Implement print tracking and storage**

Add `receipts_dir` to `AppPaths` and create it in `resolve`. Register the command in `lib.rs`.

`record_print` validates the format and PDF, reads the payment status/receipt number/snapshot company, rejects a legacy blank company, generates a print UUID, writes the PDF through a temporary file plus rename, then runs `write_session` to re-check `expected_reversed` and `expected_copy`, insert the print row, and return it. On any transaction error, delete the written PDF. Compute `actual_copy` from `EXISTS(... WHERE is_copy = 0)`.

The command decodes base64 with `crypto::base64_decode`, calls `record_print`, then opens the file with `app.opener().open_path(file_path.clone(), None::<&str>)`. Opening failure is not a command failure: return `opened = false` and log a warning.

- [x] **Step 4: Run the receipt tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test receipts`
Expected: PASS.

- [x] **Step 5: Commit**

```bash
git add src-tauri/src/services/receipts.rs src-tauri/src/commands/receipts.rs src-tauri/src/settings.rs src-tauri/src/lib.rs src-tauri/tests/receipts.rs
git commit -m "feat: record receipt prints and store pdfs"
```

---

### Task 6: Receipt document model and PDF renderer

**Files:**
- Modify: `package.json`, `package-lock.json` (add `jspdf`)
- Create: `src/features/receipts/api.ts`
- Create: `src/features/receipts/document.ts`
- Create: `src/features/receipts/pdf.ts`
- Create: `src/features/receipts/document.test.ts`
- Create: `src/features/receipts/pdf.test.ts`

**Interfaces:**
- Types:

```ts
export type ReceiptFormat = "a4" | "thermal_80mm";

export interface Receipt {
  paymentId: string;
  receiptNumber: string;
  paymentDate: string;
  amountCents: number;
  method: string;
  reference: string | null;
  notes: string | null;
  status: "valid" | "reversed";
  company: { name: string; address: string | null; phone: string | null; logoDataUrl: string | null };
  customer: { name: string; phone: string | null };
  administrator: string;
  totalBalanceAfterCents: number | null;
  allocations: Array<{
    debtId: string;
    description: string | null;
    debtDate: string;
    amountCents: number;
    previousBalanceCents: number;
    newBalanceCents: number;
  }>;
  reversal: { reversedOn: string; reason: string; administrator: string; recordedAt: string } | null;
  prints: Array<{ id: string; format: ReceiptFormat; isCopy: boolean; printedAt: string }>;
  nextPrintIsCopy: boolean;
  legacy: boolean;
}

export interface ReceiptPrintResult {
  print: { id: string; format: ReceiptFormat; isCopy: boolean; printedAt: string };
  filePath: string;
  opened: boolean;
}
```

- `receiptKeys = { all: ["receipts"], detail(paymentId) }`.
- `receiptsApi.get(paymentId) -> Receipt` invoking `receipt_get`.
- `receiptsApi.print(paymentId, format, expectedCopy, expectedReversed, pdfBase64) -> ReceiptPrintResult` invoking `receipt_print`.
- `buildReceiptDocument(receipt: Receipt, format: ReceiptFormat): ReceiptDocument`.
- `renderReceiptPdf(document: ReceiptDocument): { base64: string; widthMm: number; heightMm: number }`.

- [x] **Step 1: Write the failing document tests**

Create fixtures in `document.test.ts` for a valid multi-allocation receipt, a null-optional receipt, a COPY/reversed receipt, and a legacy receipt. Add:

```ts
it("builds the full A4 document content")
it("omits null phone, address, reference, and notes")
it("marks COPY and REVERSED for a repeated print of a reversed receipt")
it("keeps allocation order and formats cents exactly")
it("keeps a 2000-character note and a 500-character reversal reason")
it("reports an unknown total for a legacy receipt")
```

Assert every required label/value from design §6.4/§6.6, `statusLabel = "COPY"` when `nextPrintIsCopy`, allocation order preserved, `$0.01` formatting, and no block whose value is `"null"`.

- [x] **Step 2: Write the failing PDF tests**

Create `pdf.test.ts`:

```ts
it("renders an A4 PDF with the expected page size")
it("renders a dynamically sized 80mm PDF")
it("renders without a logo")
it("renders with an unreadable logo data URL")
it("returns base64 that decodes to a PDF")
```

Decode with `Uint8Array.from(atob(base64), c => c.charCodeAt(0))`, assert the `%PDF-` prefix, A4 width 210/height 297 (±0.5), thermal width 80, and thermal height ≥ 120. The long-note document and the unreadable-logo document must not throw.

- [x] **Step 3: Run the tests to confirm failure**

Run: `npm test -- document.test.ts pdf.test.ts`
Expected: FAIL — modules do not exist.

- [x] **Step 4: Implement the model and renderer**

Run: `npm install jspdf`.

`buildReceiptDocument` uses `formatCents` and `paymentMethodLabel`, labels the status from `nextPrintIsCopy`, includes the reversal block when `receipt.reversal` is present, and uses `description ?? \`Debt dated ${debtDate}\`` for allocation headings.

`renderReceiptPdf` creates `new jsPDF({ unit: "mm", format: "a4" })` or `format: [80, height]` with a content-based height (`Math.max(120, ...)`), draws the company header/logo, status label, meta, customer, payment, allocation table or stack, totals, administrator, and reversal block. Wrap the logo `addImage` in try/catch so a missing/invalid image falls back to text. Return base64 from `doc.output("arraybuffer")`.

- [x] **Step 5: Run the frontend receipt unit tests**

Run: `npm test -- document.test.ts pdf.test.ts`
Expected: PASS.

- [x] **Step 6: Commit**

```bash
git add package.json package-lock.json src/features/receipts/api.ts src/features/receipts/document.ts src/features/receipts/pdf.ts src/features/receipts/document.test.ts src/features/receipts/pdf.test.ts
git commit -m "feat: build receipt documents and pdfs"
```

---

### Task 7: Receipt screen, route, and payment links

**Files:**
- Create: `src/features/receipts/ReceiptPage.tsx`
- Create: `src/features/receipts/receipts.test.tsx`
- Modify: `src/app/router.tsx`
- Modify: `src/features/payments/PaymentProfilePage.tsx`
- Modify: `src/features/payments/PaymentsPage.tsx`
- Modify: `src/features/payments/payments.test.tsx`

**Interfaces:**
- Consumes: `receiptsApi`, `receiptKeys`, `buildReceiptDocument`, `renderReceiptPdf` from Task 6.
- Route: `/payments/:paymentId/receipt`.
- Print button labels: `Print A4`, `Print 80mm`.
- Preview toggle labels: `A4 preview`, `80mm preview`.

- [x] **Step 1: Write the failing receipt page tests**

Create `receipts.test.tsx` with `auth_status`/`auth_activity`, `receipt_get`, and `receipt_print` mocks. Add:

```ts
it("renders frozen values and the ORIGINAL label")
it("marks COPY after a print and lists print history")
it("marks REVERSED with date, reason, and administrator")
it("disables printing for a legacy blank-company receipt")
it("prints the selected format with expected flags")
it("shows a conflict and asks the administrator to retry")
```

Assert:
- The receipt number, company, customer, allocations, total, administrator, and notes are visible.
- After a successful print, invalidated `receipt_get` returns `nextPrintIsCopy: true`; the page shows `COPY` and the print row.
- Reversed receipts show `REVERSED`, the date, reason, and reversing administrator.
- Legacy blank-company receipts show a warning and both print buttons are disabled.
- Clicking `Print 80mm` invokes `receipt_print` with `format: "thermal_80mm"`, `expectedCopy`, `expectedReversed`, and a `pdfBase64` that decodes to `%PDF-`.
- A conflict response renders its message and the page refetches.

Also assert `PaymentsPage` exposes a `Receipt` link for a payment and `PaymentProfilePage` exposes a `View receipt` link.

- [x] **Step 2: Run the tests to confirm failure**

Run: `npm test -- receipts.test.tsx`
Expected: FAIL — `ReceiptPage` and the route do not exist.

- [x] **Step 3: Implement the page and navigation**

Build `ReceiptPage` with:

- `useQuery` on `receiptKeys.detail(paymentId)`.
- A local `format` state and a preview rendered from `buildReceiptDocument`.
- A print mutation that builds the PDF for the clicked format, calls `receiptsApi.print` with `receipt.nextPrintIsCopy` and `receipt.status === "reversed"`, invalidates the receipt query on success, and reports `opened === false` with the saved path.
- Inline error display using `IpcError.message`; on `conflict`, refetch and tell the administrator to retry.
- Print history list and status label/banners.

Add the route, the payment-list `Receipt` action, and the profile `View receipt` button. Keep existing payment tests passing.

- [x] **Step 4: Run the receipt and payment UI tests**

Run: `npm test -- receipts.test.tsx payments.test.tsx`
Expected: PASS.

- [x] **Step 5: Commit**

```bash
git add src/features/receipts/ReceiptPage.tsx src/features/receipts/receipts.test.tsx src/app/router.tsx src/features/payments/PaymentProfilePage.tsx src/features/payments/PaymentsPage.tsx src/features/payments/payments.test.tsx
git commit -m "feat: add receipt screen and print actions"
```

---

### Task 8: Company profile in Settings

**Files:**
- Create: `src/features/settings/api.ts`
- Modify: `src/features/settings/SettingsPage.tsx`
- Modify: `src/features/settings/settings.test.tsx`

**Interfaces:**
- `CompanySettings { name: string; address: string | null; phone: string | null; logoDataUrl: string | null }`.
- `companyKeys = { all: ["company"] }`.
- `companyApi.get()`, `update(name, address, phone)`, `setLogo(dataBase64)`, `removeLogo()`.
- Commands: `company_get`, `company_update`, `company_set_logo`, `company_remove_logo`.

- [x] **Step 1: Write the failing settings tests**

Extend `settings.test.tsx` and update every existing mock to answer `company_get`. Add:

```ts
it("loads and saves company details")
it("rejects a blank company name before calling the backend")
it("uploads and removes a company logo")
it("rejects non-image and oversized logo files")
```

Assert:
- Fields show loaded company values; saving calls `company_update` with trimmed values and shows a success status.
- A blank name shows `Company name is required.` and does not invoke `company_update`.
- Uploading a PNG `File` invokes `company_set_logo` with a non-empty `dataBase64`; a returned `logoDataUrl` renders an image with alt `Company logo`; `Remove logo` invokes `company_remove_logo`.
- A `text/plain` file and a 2,097,153-byte PNG show validation errors and do not invoke `company_set_logo`.

- [x] **Step 2: Run the tests to confirm failure**

Run: `npm test -- settings.test.tsx`
Expected: FAIL — the company card is missing.

- [x] **Step 3: Implement the company card**

Add a Company section above or below the administrator profile with name/address/phone fields, logo preview, `<input type="file" accept=".png,.jpg,.jpeg">`, remove button, and save button. Load via `useQuery(companyKeys.all, companyApi.get)`, seed fields with `useEffect`, save with a mutation, and invalidate `companyKeys.all` on success. Read files with `FileReader.readAsDataURL`, take the substring after the comma as `dataBase64`, and validate MIME/size before invoking. Use inline error/status paragraphs like the existing forms.

- [x] **Step 4: Run the settings tests**

Run: `npm test -- settings.test.tsx`
Expected: PASS.

- [x] **Step 5: Commit**

```bash
git add src/features/settings/api.ts src/features/settings/SettingsPage.tsx src/features/settings/settings.test.tsx
git commit -m "feat: add company profile settings"
```

---

### Task 9: Documentation, full gate, and milestone evidence

**Files:**
- Modify: `DATABASE_SCHEMA.md`, `DATABASE_MIGRATIONS.md`, `ARCHITECTURE.md`, `TESTING.md`, `IMPLEMENTATION_PLAN.md`, `README.md`, `CHANGELOG.md`
- Modify: `docs/superpowers/plans/2026-12-14-milestone-7-receipts.md`

- [x] **Step 1: Update the documentation**

- `DATABASE_SCHEMA.md`: four new tables, settings keys, append-only rules, backfill semantics.
- `DATABASE_MIGRATIONS.md`: migration 0004 behavior and best-effort backfill.
- `ARCHITECTURE.md`: company/receipt services, jsPDF plus Rust file storage/opening, no new capabilities.
- `TESTING.md`: M7 automated evidence list, a manual real-printer checklist for A4 and 80mm, and the limitation that previously generated PDFs are not revoked on reversal.
- `IMPLEMENTATION_PLAN.md`: M7 notes — snapshots, company profile, A4/80mm, 58mm deferred, sign-off pending.
- `README.md`: M7 implementation status; state that real-printer sign-off is pending and M8 is next.
- `CHANGELOG.md`: M7 entry with the final test counts.

- [x] **Step 2: Run every gate command**

Run, in order, and capture results:

```bash
npm run lint
npm run format:check
npm run build
npm test
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
```

Expected: every command exits 0. Fix issues in the owning task’s files, then rerun the failed command and the suite.

- [x] **Step 3: Record execution evidence**

Tick every completed plan step. Add an **Execution Evidence** section at the bottom with commit range, test counts per target (show the `test result:` lines), gate outcomes, and this note:

> Real-printer sign-off for A4 and 80mm remains a manual user step; automated tests verify document content, page sizes, COPY/REVERSED state, and print tracking only.

- [x] **Step 4: Commit**

```bash
git add DATABASE_SCHEMA.md DATABASE_MIGRATIONS.md ARCHITECTURE.md TESTING.md IMPLEMENTATION_PLAN.md README.md CHANGELOG.md docs/superpowers/plans/2026-12-14-milestone-7-receipts.md
git commit -m "docs: record milestone 7 implementation"
```

---

## Execution Evidence

Completed 2026-12-14.

- Base commit: `c469350` (plan clarification; feature branch cut from `milestone-4-customers-guarantors`).
- Feature commits: `07725bc` through the docs commit containing this evidence.
- Task commits:
  - Task 1: `07725bc` — receipt snapshot schema and migration tests.
  - Task 2: `d496e2d` — company profile and versioned logo storage.
  - Task 3: `4ef38ae` — frozen receipt data during payment recording.
  - Task 4: `73e64f8` — receipt read model and `receipt_get`.
  - Task 5: `aa64d87` — print tracking, PDF storage, and `receipt_print`.
  - Task 6: `e030f94` — receipt document model and jsPDF renderer.
  - Task 7: `c68a42d` — receipt screen, route, and payment links.
  - Task 8: `48878da` — company profile settings card.
  - Clippy fix: `9b195f8` — targeted allow for the plan-specified eight-argument print service.
  - Task 9: docs commit containing this evidence.
- Gate results (Windows, exit codes captured directly):
  - `npm run lint` → 0
  - `npm run format:check` → 0
  - `npm run build` → 0
  - `npm test` → 0
  - `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` → 0
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` → 0
  - `cargo check --manifest-path src-tauri/Cargo.toml` → 0
  - `cargo test --manifest-path src-tauri/Cargo.toml` → 0
- Automated test counts:
  - Frontend: `npm test` → 11 test files, 65 tests passed.
  - Rust: 93 tests passed across all targets:
    ```text
    lib:                   test result: ok. 7 passed; 0 failed
    auth:                  test result: ok. 9 passed; 0 failed
    company:               test result: ok. 5 passed; 0 failed
    customers:             test result: ok. 8 passed; 0 failed
    database:              test result: ok. 10 passed; 0 failed
    debts:                 test result: ok. 12 passed; 0 failed
    guarantors:            test result: ok. 4 passed; 0 failed
    migrations:            test result: ok. 4 passed; 0 failed
    payments:              test result: ok. 22 passed; 0 failed
    receipts:              test result: ok. 12 passed; 0 failed
    main/doc-tests:        test result: ok. 0 passed; 0 failed
    ```
- Final review (whole branch, fresh reviewer): verdict "With fixes" — two Important 80mm layout defects (maximum-length wide text clipped by the height estimator; wrapped company/administrator names on fixed single-line advances). Fixed in `fix: measure 80mm receipt layout from real text metrics`: the 80mm page height is now measured by rendering once and sizing the page to the measured content, company/administrator names advance per wrapped line, and two regression tests assert every text baseline stays inside the page (RED→GREEN; `npm test` now 11 files, 67 tests). Four Minor findings deferred to the ledger. Review Focus #1, #2, #4, #5 passed; #3 passes after the fix.
- Real-printer sign-off: pending user verification for A4 and 80mm.

> Real-printer sign-off for A4 and 80mm remains a manual user step; automated tests verify document content, page sizes, COPY/REVERSED state, and print tracking only.
