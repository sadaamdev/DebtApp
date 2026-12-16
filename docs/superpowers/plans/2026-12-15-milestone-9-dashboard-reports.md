# Milestone 9 — Dashboard and Reports — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Dashboard metrics and eight reconciling reports (outstanding, collections, payment methods, overdue, partial, paid, import batches, customer statement) with PDF/Excel/CSV exports.

**Architecture:** One Rust module per concern — `services/dashboard.rs` (one summary query set), `services/reports/` (generic `ReportData`, per-kind queries in `queries.rs`, the `financial_events` statement in `statement.rs`, CSV/Excel/PDF-file writers in `export.rs) — behind thin Tauri commands. The frontend renders backend responses only; the PDF export reuses the receipt jsPDF pattern; Excel uses `rust_xlsxwriter` promoted to a real dependency.

**Tech Stack:** Rust + sqlx/SQLite, `rust_xlsxwriter`, `csv`, React 19 + TanStack Query + jsPDF (existing), Vitest.

**Spec:** `docs/superpowers/specs/2026-12-15-milestone-9-dashboard-reports-design.md`

## Global Constraints

- Integer cents everywhere; the frontend never computes financial values (`FINANCIAL_LOGIC.md` §Principles).
- "New debt today" = `source_type='new' AND recorded_business_date = crypto::business_date()`.
- "Collected today" reuses `payments::collected_cents_on` verbatim (valid, `source_type='new'`, `payment_date = today`).
- Overdue = active, balance > 0, `due_date IS NOT NULL AND due_date < today`. Unpaid = active, `paid = 0`. Partial = active, `0 < paid < charged`. Paid = `status='paid'`. Cancelled debts appear in no debt count.
- Reports include imported records on their original dates and label them; only the dashboard's "collected/new debt today" excludes imports.
- Every command session-checks via `auth::require_session`.
- Export paths must end `.csv` / `.xlsx` / `.pdf` respectively; PDF bytes must start `%PDF-` and be ≤ 10 MiB.
- Money labels use the same algorithm as `services/imports/validate.rs::format_cents` → `format!("${dollars}.{cents:02}")`.
- All eight gates must pass at the end: `npm run lint`, `npm run format:check`, `npm run build`, `npm test`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo check`, `cargo test`.

## Review Focus

1. **A report total that drifts from its rows** (filter applied to rows but not totals). Pinned by Task 2/3/4 tests asserting `report.rows` sums equal `report.totals` under a date range.
2. **Imports inflating dashboard "today" figures.** Pinned by Task 1 test `imports_do_not_move_today_metrics` (canonical fixture committed, figures unchanged).
3. **Statement opening/running/closing replay** after reversal, adjustment, and cancel. Pinned by Task 5 tests.
4. **Export/screen mismatch** — CSV/Excel byte-parsed back and compared to `report_get` rows/totals. Pinned by Task 6 tests.
5. **Locked session or wrong extension reaching exports.** Pinned by Task 6 tests (`.txt` path rejected, locked session rejected).

---

### Task 1: Dashboard service, command, and wiring

**Files:**
- Create: `src-tauri/src/services/dashboard.rs`
- Create: `src-tauri/src/commands/dashboard.rs`
- Modify: `src-tauri/src/services/mod.rs` (add `pub mod dashboard;`), `src-tauri/src/commands/mod.rs` (add `pub mod dashboard;`), `src-tauri/src/lib.rs` (register `commands::dashboard::dashboard_summary`)
- Test: `src-tauri/tests/dashboard.rs`

**Interfaces:**
- Consumes: `payments::collected_cents_on(db, state, &crypto::business_date())`; `auth::require_session`; existing `PAYMENT_SELECT`-style joins.
- Produces: `dashboard::summary(db: &Database, state: &SecurityState) -> AppResult<DashboardSummary>`; `#[tauri::command] pub async fn dashboard_summary(db: State<'_, Database>, security: State<'_, SecurityState>) -> AppResult<DashboardSummary>`.

`DashboardSummary` (serde `camelCase`): `total_outstanding_cents: i64`, `collected_today_cents: i64`, `new_debt_today_count: i64`, `new_debt_today_cents: i64`, `customers_total: i64`, `customers_owing: i64`, `debts_unpaid: i64`, `debts_partial: i64`, `debts_paid: i64`, `debts_overdue: i64`, `recent_payments: Vec<DashboardPayment>` (`id, customer_name, amount_cents, payment_date, source_type`), `recent_activity: Vec<DashboardActivity>` (`action, entity_type, entity_id: Option<String>, administrator, business_date`).

Queries (one `summary` fn, several `query_scalar`/`fetch_all` calls, all read-only):
- `total_outstanding_cents`: `SELECT COALESCE(SUM(current_balance_cents),0) FROM debts WHERE status <> 'cancelled'`.
- `new_debt_today`: `SELECT COUNT(*), COALESCE(SUM(original_amount_cents),0) FROM debts WHERE source_type='new' AND recorded_business_date = ?` (bind business date).
- `customers_total`: `SELECT COUNT(*) FROM customers WHERE status='active'`.
- `customers_owing`: `SELECT COUNT(DISTINCT customer_id) FROM debts WHERE status <> 'cancelled' AND current_balance_cents > 0`.
- Unpaid/partial/paid: from one query over debts with the `DEBT_SELECT`-style paid subquery:
  `SELECT CASE WHEN d.status='active' AND paid=0 THEN 'unpaid' WHEN d.status='active' AND paid>0 AND d.current_balance_cents>0 THEN 'partial' WHEN d.status='paid' THEN 'paid' END AS bucket, COUNT(*) ...` (paid = valid-allocation sum; cancelled excluded).
- `debts_overdue`: `SELECT COUNT(*) FROM debts WHERE status='active' AND current_balance_cents > 0 AND due_date IS NOT NULL AND due_date < ?` (bind business date).
- `recent_payments`: newest 5 `status='valid'` payments by `created_at DESC, id DESC` joined to customers.
- `recent_activity`: newest 5 `activity_logs` by `created_at DESC, id DESC`.

- [x] **Step 1: Write failing tests in `src-tauri/tests/dashboard.rs`** — copy the helper block from `src-tauri/tests/payments.rs` lines 14-115 (`test_database`, `security_state`, `setup_admin`, `create_customer`, `date_after`, `debt_input`, `payment_input`, `count`). Tests:
  - `dashboard_summary_matches_the_fixture`: Customer A debt 50_000 due `date_after(-1)`; Customer B debt 100_000 + payment 20_000 today (`request_id "b1"`); Customer C debt 30_000 + payment 30_000 today (`request_id "c1"`). Assert `total_outstanding_cents == 130_000`, `collected_today_cents == 50_000`, `new_debt_today_count == 3`, `new_debt_today_cents == 180_000`, `customers_total == 3`, `customers_owing == 2`, `debts_unpaid == 1`, `debts_partial == 1`, `debts_paid == 1`, `debts_overdue == 1`, `recent_payments.len() == 2`.
  - `imports_do_not_move_today_metrics`: record the summary, commit the canonical import fixture (`imports::commit` with the helpers from `src-tauri/tests/imports.rs` lines 148-157 pattern), assert `collected_today_cents`, `new_debt_today_count`, `new_debt_today_cents` are unchanged and `customers_total` grew by 3.
  - `dashboard_requires_an_unlocked_session`: summary without setup returns `AppError::Unauthorized`.
- [x] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml --test dashboard` — expect FAIL (module missing).
- [x] **Step 3: Implement** `services/dashboard.rs` + `commands/dashboard.rs` + registrations exactly as in Interfaces.
- [x] **Step 4: Run** the same command — expect 3 passed.
- [x] **Step 5: Commit** `git add src-tauri/src/services/dashboard.rs src-tauri/src/services/mod.rs src-tauri/src/commands/dashboard.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs src-tauri/tests/dashboard.rs && git commit -m "feat: compute dashboard summary in rust"`.

### Task 2: Reports core + outstanding/partial/paid

**Files:**
- Create: `src-tauri/src/services/reports/mod.rs`, `src-tauri/src/services/reports/queries.rs`
- Create: `src-tauri/src/commands/reports.rs` (command `report_get(db, security, request: ReportRequest)`; export/save commands arrive in Task 6)
- Modify: `services/mod.rs`, `commands/mod.rs`, `lib.rs` (register `report_get`)
- Test: `src-tauri/tests/reports.rs`

**Interfaces:**
- Produces:
  - `#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)] #[serde(rename_all = "snake_case")] pub enum ReportKind { Outstanding, Collections, PaymentMethods, Overdue, Partial, Paid, ImportBatches, Statement }`
  - `pub struct ReportRequest { pub kind: ReportKind, pub from: Option<String>, pub to: Option<String>, pub customer_id: Option<String> }` (serde camelCase)
  - `pub struct ReportCell { pub text: String, pub money_cents: Option<i64>, pub href: Option<String> }`
  - `pub struct ReportColumn { pub key: &'static str, pub label: &'static str, pub money: bool }`
  - `pub struct StatementHeader { pub customer_name: String, pub opening_cents: i64, pub closing_cents: i64 }`
  - `pub struct ReportData { pub kind: ReportKind, pub title: &'static str, pub columns: Vec<ReportColumn>, pub rows: Vec<Vec<ReportCell>>, pub totals: Vec<Option<i64>>, pub filters: ReportFilters, pub statement: Option<StatementHeader> }`
  - `pub struct ReportFilters { pub from: Option<String>, pub to: Option<String>, pub customer_id: Option<String> }`
  - `pub fn money_label(cents: i64) -> String` (same output as `format_cents`).
  - `pub fn get(db, state, request: &ReportRequest) -> AppResult<ReportData>` dispatching per kind; `pub(crate) fn debt_rows(...)`, `pub(crate) fn parse_date_range(from, to) -> AppResult<(Option<NaiveDate>, Option<NaiveDate>)>` rejecting `from > to` with `AppError::Validation("The start date must be on or before the end date.")`.
- Column keys pinned for these kinds — outstanding: `customer,debt_date,due_date,description,charged,paid,outstanding,status`; partial/paid: `customer,debt_date,description,charged,paid,outstanding`.

- [x] **Step 1: Failing tests in `tests/reports.rs`** (helpers copied from `tests/payments.rs` as in Task 1):
  - `outstanding_report_reconciles_with_a_date_range`: fixture A debt 50_000 (`debt_date = date_after(-2)`), B debt 100_000 + payment 20_000 today, C debt 30_000 + payment 30_000 (debt `date_after(-2)`). `report_get(Outstanding, from = date_after(-2), to = date_after(-2))` → rows for A and C only; totals on the charged/paid/outstanding columns are `[Some(80_000), Some(30_000), Some(50_000)]`; each row's money cells sum to the totals (asserted via a `sum_money(&report, key)` test helper). Same report with `from = date_after(-1)` → 0 rows, zero totals.
  - `partial_and_paid_reports_split_the_ledger`: same fixture; `Partial` → exactly B's row; `Paid` → exactly C's row with outstanding `Some(0)`.
  - `report_rejects_an_inverted_range`: `from = date_after(1), to = today` → `AppError::Validation`.
  - `money_label_formats_cents`: `money_label(123_456) == "$1,234.56"` and `money_label(80_000) == "$800.00"`.
- [x] **Step 2: Run** `cargo test --manifest-path src-tauri/Cargo.toml --test reports` — expect FAIL.
- [x] **Step 3: Implement** `mod.rs` types + dispatch + `money_label`; `queries.rs` charged/paid subquery (copy the `DEBT_SELECT` paid subquery pattern from `services/debts.rs` lines 19-27) filtered by `debt_date BETWEEN ? AND ?` only when both bounds are `Some` (a missing bound means unbounded on that side). Command `report_get` + registration.
- [x] **Step 4: Run** — expect 4 passed.
- [x] **Step 5: Commit** `git add ... && git commit -m "feat: add outstanding partial and paid reports"`.

### Task 3: Collections and payment methods

**Files:**
- Modify: `services/reports/queries.rs`, `services/reports/mod.rs` (dispatch arms only)
- Test: `src-tauri/tests/reports.rs`

**Interfaces:**
- Collections columns: `payment_date,customer,method,reference,receipt,source,amount` (money: amount). Rows: `payments p JOIN customers c` where `p.status='valid'` and `p.payment_date` in range, ordered `payment_date DESC, created_at DESC`; `source` text = "Imported" when `source_type <> 'new'` else "". Receipt empty for imported. `href` on customer cell = `#/payments/{id}`.
- Payment methods columns: `method,payments,amount`. Fixed method order `["cash","evc_plus","sahal","premier_wallet","bank_transfer","other"]`, labels `["Cash","EVC Plus","Sahal","Premier Wallet","Bank Transfer","Other"]`; only methods present in range appear. Totals: `[None, Some(count), Some(amount_cents)]`.

- [x] **Step 1: Failing tests** (append to `tests/reports.rs`):
  - `collections_report_lists_payments_in_range_with_imports_on_original_dates`: B pays 20_000 today (cash); commit a known-history import whose CSV pays $100 cash on `2024-01-15` (write the CSV in the test like `tests/imports.rs::known_history_groups_rows_and_orders_payments` does). `report_get(Collections, from="2024-01-01", to=crypto::business_date())` → 2 rows; the imported row shows `payment_date "2024-01-15"`, source "Imported", empty receipt; totals `Some(120_000)`; narrower range `from = date_after(-1)` → only today's row, totals `Some(20_000)`.
  - `payment_methods_report_aggregates_by_method`: same fixture; `PaymentMethods` with full range → one `Cash` row with count 2 and amount `Some(120_000)`.
- [x] **Step 2: Run** — FAIL. **Step 3: Implement** the two query arms. **Step 4: Run** — pass. **Step 5: Commit** `git commit -m "feat: add collections and payment method reports"`.

### Task 4: Overdue and import batches

**Files:**
- Modify: `services/reports/queries.rs`, `mod.rs` dispatch
- Test: `src-tauri/tests/reports.rs`

**Interfaces:**
- Overdue columns: `customer,debt_date,due_date,days_overdue,outstanding` (money: outstanding); rows = overdue definition with optional `due_date` range; `days_overdue` = `(today - due_date).num_days()` as text.
- Import batches columns: `import_date,file,method,rows,original,payments,outstanding` (money on the cents columns); rows from `import_batches ORDER BY created_at DESC, id DESC`; cents read from `summary_json` (`original_cents`, `payment_cents`, `outstanding_cents`); `method` rendered via the import labels ("Opening balances"/"Known history"); every row's first cell text starts with "Imported — "? No: the report *title* is "Import batches (imported records)"; row label column `file` shows the file name, and a `source` column is unnecessary because the whole report is labeled. Totals: rows, original, payments, outstanding.

- [x] **Step 1: Failing tests**:
  - `overdue_report_counts_days_past_due`: A debt 50_000 due `date_after(-1)` → row with `days_overdue "1"` and outstanding `Some(50_000)`; range `from = date_after(-1), to = date_after(-1)` keeps it, `to = date_after(-2)` drops it.
  - `import_batches_report_lists_the_canonical_batch`: commit the canonical fixture → 1 row, `rows "3"`, original `Some(422_700)`, and totals `[Some(3), Some(422_700), Some(0), Some(422_700)]` (payments 0, outstanding 422_700).
- [x] **Step 2-5:** run/RED → implement → run/GREEN → `git commit -m "feat: add overdue and import batch reports"`.

### Task 5: Customer statement

**Files:**
- Create: `src-tauri/src/services/reports/statement.rs`
- Modify: `services/reports/mod.rs` (dispatch), `queries.rs` (shared `parse_date_range` use)
- Test: `src-tauri/tests/reports.rs`

**Interfaces:**
- `pub(crate) fn statement(db, state, request) -> AppResult<ReportData>`; `customer_id` required (`AppError::Validation("Choose a customer for the statement.")` when `None`).
- Source: `SELECT e.business_date, e.event_type, e.balance_effect_cents, d.description AS debt_description FROM financial_events e JOIN debts d ON d.id = e.debt_id WHERE e.customer_id = ? [AND e.business_date BETWEEN ? AND ?] ORDER BY e.business_date, e.occurred_at, e.id`.
- Event labels: `debt_created`→"Debt recorded", `adjustment_increase`→"Increase adjustment", `adjustment_decrease`→"Decrease adjustment", `payment_allocated`→"Payment received", `payment_reversed`→"Payment reversed", `debt_cancelled`→"Debt cancelled", `imported_debt`→"Imported debt", `imported_payment`→"Imported payment".
- Columns: `date,event,debt,effect,balance` (money: effect, balance). Opening = `SUM(balance_effect_cents)` where `business_date < from` (0 when `from` is `None`); running starts at opening; `statement.closing_cents = opening + Σ effects in range`.

- [x] **Step 1: Failing tests**:
  - `statement_replays_full_history_with_running_balance`: B debt 100_000, payment 20_000 → rows `["Debt recorded", Some(100_000), running 100_000]`, `["Payment received", Some(-20_000), running 80_000]`; `statement.opening_cents == 0`, `closing_cents == 80_000`.
  - `statement_replays_reversals_adjustments_and_cancellation`: after recording, reverse the payment (`payments::reverse(db, state, &payment_id, "duplicate")`), then `debts::increase(db, state, &debt_id, 10_000, "fee")`, then `debts::cancel(db, state, &debt_id, "mistake")` → five rows, final running 0, closing 0.
  - `statement_range_sets_the_opening_balance`: same data with a payment dated `date_after(-1)` and a debt dated `date_after(-2)`; `from = today` → `opening_cents == balance_after_of_last_event_before_today` (assert equal to the full-history running value before today) and only today's events appear.
  - `statement_requires_a_customer`: `ReportRequest { kind: Statement, customer_id: None, .. }` → Validation error.
- [x] **Step 2-5:** RED → implement `statement.rs` → GREEN → `git commit -m "feat: build the customer statement from financial events"`.

### Task 6: CSV/Excel exports and PDF save

**Files:**
- Create: `src-tauri/src/services/reports/export.rs`
- Modify: `Cargo.toml` (move `rust_xlsxwriter` to `[dependencies]`), `services/reports/mod.rs`, `commands/reports.rs` (`report_export_csv`, `report_export_excel`, `report_save_pdf`), `lib.rs`
- Test: `src-tauri/tests/reports.rs`

**Interfaces:**
- `pub fn export_csv(db, state, request, path: &str) -> AppResult<usize>` / `pub fn export_excel(...) -> AppResult<usize>` — both return the row count; both run the identical `get()` path first, then write. Extension enforced (`AppError::Validation("Choose a .csv file for the export.")` / `... .xlsx ...`).
- CSV layout: BOM; line 1 = title; line 2 = `From,<v>,To,<v>` (only filters present); header row of column labels; one row per `ReportCell` (money via `money_label`); totals line `Totals,,,<money labels>`. Statement: after the totals row, blank line + `Opening,<money>` / `Closing,<money>`.
- Excel layout (one sheet, sheet name = title): title row 1, filter row 2, header row 3, data from row 4 (money cells written `cents as f64 / 100.0` with num format `#,##0.00`), totals row; statement opening/closing rows after totals.
- `pub fn save_pdf(path: &str, pdf_base64: &str) -> AppResult<String>` — `.pdf` extension; decode via `crypto::base64_decode`; reject non-`%PDF-` (`AppError::Validation("The report PDF is invalid.")`) and > 10 MiB; returns the path.

- [x] **Step 1: Failing tests**:
  - `csv_export_mirrors_the_report`: outstanding report (Task 2 fixture, range `date_after(-2)`..`date_after(-2)`) exported to `temp/outstanding.csv`; read back, assert the first line is the title, a line contains `"Test A"` and `$500.00`, and the totals line contains `$800.00` / `$300.00` / `$500.00` (charged/paid/outstanding).
  - `excel_export_parses_back_to_the_same_rows`: export `.xlsx`, read with `calamine::open_workbook_auto` (already a dependency), assert header labels in row 3 and the money cell for B's outstanding equals `800.00` within `1e-9`.
  - `exports_reject_wrong_extensions_and_locked_sessions`: `.txt` path → Validation; locked session → Unauthorized.
  - `save_pdf_validates_magic_and_size`: valid `%PDF-1.7` bytes written and returned; `"abc"` base64 → Validation; 11 MiB of `%PDF-` padding → Validation.
- [x] **Step 2-5:** RED → implement → GREEN → `git commit -m "feat: export reports to csv excel and pdf"`.

### Task 7: Frontend dashboard

**Files:**
- Create: `src/features/dashboard/api.ts`, `src/features/dashboard/DashboardPage.tsx`
- Modify: `src/app/router.tsx` (index route → `<DashboardPage />`)
- Modify: `src/app/router.test.tsx` (still expects heading "Dashboard" — keep the heading text so the test passes unchanged if possible; adjust only if the assertion queries the placeholder)
- Test: `src/features/dashboard/dashboard.test.tsx`

**Interfaces:**
- `dashboardKeys = { summary: ["dashboard", "summary"] as const }`; `dashboardApi.summary(): Promise<DashboardSummary>` via `invokeCommand("dashboard_summary")`. Types mirror the Rust structs (camelCase).
- Page: `<h1>Dashboard</h1>`; metric cards labelled exactly `Total outstanding`, `Collected today`, `New debt today` (value = `newDebtTodayCount`), `Customers owing` (`owing` over `total`), and a debt-status strip `Unpaid/Partial/Paid/Overdue`; then `Recent payments` (each row links to `#/payments/{id}`, shows `formatCents(amountCents)`, date, and a "No receipt" note when `sourceType !== 'new'`) and `Recent activity` (action, entity, administrator, date).

- [x] **Step 1: Failing tests** (`dashboard.test.tsx`, mocking `@/lib/ipc` the way `src/features/imports/imports.test.tsx` does): `renders the dashboard metrics from the backend summary` (mock summary with the Task 1 fixture values; assert all card labels and `formatCents` strings), `shows recent payments with a no-receipt note for imported payments`, `shows recent activity entries`.
- [x] **Step 2:** `npx vitest run src/features/dashboard/dashboard.test.tsx` — FAIL. **Step 3:** implement api + page. **Step 4:** pass. **Step 5:** `git commit -m "feat: render the dashboard from backend metrics"`.

### Task 8: Frontend reports page and exports

**Files:**
- Create: `src/features/reports/api.ts`, `src/features/reports/ReportsPage.tsx`, `src/features/reports/ReportView.tsx`, `src/features/reports/pdf.ts`
- Modify: `src/app/router.tsx` (`/reports` → `<ReportsPage />`; remove the placeholder entry)
- Test: `src/features/reports/reports.test.tsx`

**Interfaces:**
- `reportKeys = { report: (req: ReportRequest) => ["reports", req] as const }`; `reportsApi.get(request)`, `reportsApi.exportCsv(request, path)`, `reportsApi.exportExcel(request, path)` (`invokeCommand("report_get" | "report_export_csv" | "report_export_excel")`), `reportsApi.savePdf(path, base64)`.
- `ReportView` props `{ report: ReportData; onExportPdf: () => void; exporting: boolean }` — renders title, filter echo, table from `columns`/`rows` (money cells via `formatCents(moneyCents)`, `href` cells as `<Link to>`), totals row from `totals`, and the statement header (`Opening`/`Closing`) when present.
- `ReportsPage`: kind select (labels: `Outstanding balances`, `Collections`, `Payment methods`, `Overdue debts`, `Partial debts`, `Paid debts`, `Import batches`, `Customer statement`), date inputs (from/to; shown for every kind except `import_batches`; statement adds a customer select fed by `customersApi.list`), Export buttons disabled until the query succeeds. PDF: `src/features/reports/pdf.ts` builds a jsPDF A4 table from the same `ReportData` (reuse the receipt document's `formatCents`, mm layout, and title/header drawing approach from `src/features/receipts/pdf.ts`), then saves via dialog `save({ filters: [{ name: "PDF", extensions: ["pdf"] }] })` → `reportsApi.savePdf`.

- [x] **Step 1: Failing tests** (`reports.test.tsx`; mock `@/lib/ipc` and `@tauri-apps/plugin-dialog`): `renders the outstanding report with totals`, `switching kind changes columns and hides the date filter for import batches`, `statement renders opening and closing balances`, `export csv and excel pass the current filters to the backend`, `export pdf saves a document to the chosen path` (assert `savePdf` called with base64 starting `"JVBERi"` — `%PDF-` base64 prefix — and the dialog path).
- [x] **Step 2:** run — FAIL. **Step 3:** implement. **Step 4:** run + `npm test` (all files) — pass. **Step 5:** `git commit -m "feat: add the reports page with csv excel and pdf exports"`.

### Task 9: Statement page and routes

**Files:**
- Create: `src/features/reports/CustomerStatementPage.tsx`
- Modify: `src/app/router.tsx` (add `/customers/:customerId/statement`), `src/features/customers/CustomerProfilePage.tsx` (add a `Statement` link/button)
- Test: `src/features/reports/statement.test.tsx`

**Interfaces:**
- Reuses `ReportView` with `kind: "statement"`, `customerId` from `useParams`, date inputs; back link to the profile.

- [x] **Step 1: Failing tests**: `renders the statement for the route customer` (mock `report_get` returning a statement `ReportData`; assert opening/closing labels), `links to the statement from the customer profile` (extend or copy the existing profile test pattern from `src/features/customers/`).
- [x] **Step 2-5:** RED → implement → GREEN (`npm test`) → `git commit -m "feat: add the customer statement page"`.

### Task 10: Docs and final gates

**Files:**
- Modify: `ARCHITECTURE.md` (commands table rows for `dashboard`/`reports`; new §8.6/§8.7 flow lines), `TESTING.md` (M9 evidence section), `CHANGELOG.md` (M9 entry + status line), `IMPLEMENTATION_PLAN.md` (M9 status), `README.md` (status → M10 next)
- No code changes.

- [x] **Step 1:** Run all eight gates; record exact totals from `npm test` and `cargo test` outputs.
- [x] **Step 2:** Write the docs with those exact counts; list M9 evidence bullets (dashboard fixture totals, import exclusion, reconciliation, statement replay, export parity).
- [x] **Step 3:** `git add` the five docs and `git commit -m "docs: record milestone 9 dashboard and reports"`; push to `origin main`.
- [x] **Step 4:** Whole-branch review request or inline closure per session state; fix findings test-first if any.

## Task Evidence

- Task 1: commit `5da77a7` — `cargo test --test dashboard`: 3 passed (fixture pins 130000 outstanding, 50000 collected today, 3 / 180000 new debt today).
- Task 2: commit `6fadce6` — reports core, outstanding/partial/paid: 4 report tests plus `money_label` unit test.
- Task 3: commit `2d8cd6d` — collections and payment methods: 7 report tests total.
- Task 4: commit `513b958` — overdue and import batches: 9 report tests total; canonical imported original 422700.
- Task 5: commit `d36cd1b` — customer statement: 13 report tests total.
- Task 6: commit `e0d26e9` — CSV/Excel exports and PDF save: 18 report tests total; full `cargo test` 157 passed.
- Task 7: commit `2a43c80` — dashboard UI: 3 dashboard tests green; router suite green.
- Task 8: commit `90962b6` — reports page with CSV/Excel/PDF exports: 5 tests green; full `npm test` 90 passed at that point.
- Task 9: commit `cabc0eb` — customer statement page and profile link: 2 tests green; full `npm test` 92 passed across 15 files.
- Task 10: all eight gates run fresh on 2026-12-16 — `npm run lint`, `npm run format:check`, `npm run build`, `npm test` (92 tests, 15 files), `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo check`, `cargo test` (157 tests, 0 failures). Two clippy lints found by the first run (manual `is_multiple_of`, collapsible `if let`) were fixed in `services/reports/mod.rs` before the clean run. Docs commit recorded below.
- Review: a design-conformance check found `report_save_pdf` was not session-checked although all report commands are. Fixed test-first in `146e44a`: the test now asserts `Unauthorized` for a locked session, and the service/command take the database and security state. Rust gates re-ran clean with the same 157 tests.
