# Milestone 9 — Dashboard and Reports — Design

Date: 2026-12-15
Status: approved in conversation 2026-12-15 ("go and build")
Inputs: `IMPLEMENTATION_PLAN.md` (M9), `REQUIREMENTS.md` FR-2/FR-11/FR-12, `FINANCIAL_LOGIC.md`, `ARCHITECTURE.md` §§8.6-8.7, `DATABASE_SCHEMA.md` §§3.3-3.10, existing services (`payments.rs`, `debts.rs`, `imports.rs`, `activity`).

## 1. Intent and why

The company currently sees balances only by browsing customers and debts. M9 gives the
administrator a trustworthy daily picture (dashboard) and printable/exportable reports with
totals that always reconcile with the detail rows. Everything financial stays computed in Rust;
the frontend only renders backend results.

## 2. Goals

- Dashboard metrics computed in one backend query: total outstanding, collected today,
  new debt today (imports excluded), customer counts, customers owing, unpaid/partial/paid/
  overdue debt counts, recent payments, recent activity.
- Reports: outstanding balances, collections, payment methods, overdue debts, partial debts,
  paid debts, import batches (labeled), and the customer statement (full history by default,
  optional range).
- Exports: PDF, Excel, and CSV that mirror the on-screen filters and totals exactly.
- Imported records count on their original dates, never the import date.
- Every figure comes from backend queries; no frontend arithmetic on financial values.

## 3. Non-goals

- No charts/graphs on the dashboard (no new frontend dependency; cards and lists only).
- No scheduled/emailed reports; exports are user-initiated file saves.
- No new migrations; M9 is read-only over the existing schema.
- No editing from reports; rows link to existing profile pages.

## 4. Anti-goals (failure modes)

- Totals that disagree between screen and an exported file.
- Imported history inflating "collected today" or "new debt today".
- Frontend summing or filtering authoritative money values.
- A report whose date filter silently changes which rows a total covers.

## 5. Constraints

- Integer cents everywhere; SQLite via sqlx; every query session-checked.
- Money/status definitions come from `FINANCIAL_LOGIC.md` (§Core Definitions) and D1-D15.
- Business dates are local `YYYY-MM-DD`; UTC timestamps never decide "today" (`FINANCIAL_LOGIC`
  §Core). `debts.recorded_business_date` is the "entered the app" date, so "new debt today" is
  `source_type = 'new' AND recorded_business_date = <business date>` — no timestamp math.
- `collected_cents_on` (payments.rs) already defines collected-today as
  `status='valid' AND source_type='new' AND payment_date = today`. The dashboard reuses it.
- Export writes go only to a user-chosen path (same privacy stance as the import error report).
- All eight project gates must pass (lint, format, build, vitest, cargo fmt/clippy/check/test).

## 6. Approaches considered

1. **Backend report service + thin frontend tables (chosen).** One Rust module owns every
   query and total; the frontend renders and hands the same response to the PDF renderer.
   Totals reconcile by construction; tests pin the math.
2. **Client-computed reports from existing list commands.** Rejected: it moves money math into
   TypeScript, violating the backend-authority principle, and ranges/filters would drift
   between screen and exports.
3. **Chart-heavy dashboard (e.g. recharts).** Rejected: no requirement asks for graphs; it
   adds a dependency to an offline app for decoration.

## 7. Backend design

### 7.1 Dashboard — `services/dashboard.rs`, command `dashboard_summary()`

One `DashboardSummary` response, one session check, parallel-friendly queries:

| Field | Definition (pinned) |
|---|---|
| `total_outstanding_cents` | `SUM(current_balance_cents)` over debts `status <> 'cancelled'` |
| `collected_today_cents` | `payments::collected_cents_on(today)` — valid, `source_type='new'`, `payment_date = today` |
| `new_debt_today_count` / `_cents` | debts `source_type='new' AND recorded_business_date = today`; count and `SUM(original_amount_cents)` |
| `customers_total` | customers `status='active'` |
| `customers_owing` | distinct customers with `current_balance_cents > 0` on a non-cancelled debt |
| `debts_unpaid` | `status='active'` and no valid allocation cents (`paid = 0`) |
| `debts_partial` | `status='active'` and `0 < paid < charged` |
| `debts_paid` | `status='paid'` |
| `debts_overdue` | `status='active'`, balance > 0, `due_date < today` |
| `recent_payments` | newest 5 valid payments (any source) by `created_at`: id, customer, amount, date, source_type |
| `recent_activity` | newest 5 `activity_logs` rows: action, entity type/id, administrator, business date |

Cancelled debts are excluded from every debt count. Unpaid/partial use the charged amount
(`original_amount_cents` + adjustments − corrections, which the schema stores as the current
`original_amount_cents` plus signed correction history; the service computes charged via the
same SQL the debts list uses).

### 7.2 Reports — `services/reports.rs`

One `ReportKind` enum: `outstanding | collections | payment_methods | overdue | partial |
paid | import_batches | statement`. Each report is a struct with `columns` metadata (ids +
labels), `rows`, `totals` (money cells only), and `generated_for` (filters echoed back) so the
UI and the PDF renderer stay generic.

| Report | Rows | Date filter (optional) | Totals |
|---|---|---|---|
| `outstanding` | one per debt with balance > 0: customer, debt date, due date, description, charged, paid, outstanding, status label | `debt_date` range | charged, paid, outstanding |
| `collections` | one per valid payment in `payment_date` range (imported included, labeled `source_type`): customer, date, method, reference, receipt, amount | `payment_date` | amount |
| `payment_methods` | one per method in range: method label, payment count, amount | `payment_date` | count, amount |
| `overdue` | one per overdue debt (definition above): customer, debt date, due date, days overdue, outstanding | `due_date` range | outstanding |
| `partial` / `paid` | one per matching debt (definitions above): customer, debt date, charged, paid, outstanding | `debt_date` range | charged, paid, outstanding |
| `import_batches` | one per batch (newest first): import date, file, method, rows, original/payment/outstanding cents; every row labeled "Imported" | none | rows, cents |
| `statement` | one per `financial_events` row for the customer in range, chronological (`business_date`, then `occurred_at`): date, event label, debt description, effect, running balance; header carries opening/closing | transaction `business_date` range; default full history | effect sum = closing − opening |

**Statement math (pinned).** `financial_events` is the append-only per-debt balance history.
Opening = `SUM(balance_effect_cents)` over the customer's events with `business_date < from`
(0 when no range start). Each row's running balance = opening + cumulative effects. Closing =
opening + range sum. Cancelled debts net to zero through `debt_cancelled`, so the statement
matches the customer's current outstanding at "full history" — asserted by tests.

**Commands** (all session-checked, in `commands/reports.rs` / `commands/dashboard.rs`):

- `dashboard_summary`
- `report_get(kind, from?, to?, customer_id?)` — returns the report struct
- `report_export_csv(kind, from?, to?, customer_id?, path)`
- `report_export_excel(kind, from?, to?, customer_id?, path)`
- `report_save_pdf(path, base64)` — writes user-chosen PDF from the frontend renderer
  (validates `%PDF-` magic and a 10 MiB cap, mirroring receipt rules)

`.csv`/`.xlsx` extensions are enforced like the import error report. Export commands re-run
the identical query path as `report_get`; they never accept rows from the frontend.

### 7.3 Excel/CSV writers

- Excel: promote `rust_xlsxwriter` from `[dev-dependencies]` to `[dependencies]`. One sheet per
  report: title row (report label + generated date), filter row, header row, data rows, totals
  row. Money cells are integer cents formatted `#,##0.00` via a cents→f64? **No** — write
  `amount_cents / 100.0` is forbidden; instead write the integer cents into a number format
  `#,##0.00` after dividing in **Rust with integer-safe math**: cents are i64; Excel cells get
  `cents as f64 / 100.0` only for display in the export file, which is a *rendering* of the
  authoritative integer, never used back as money. Tests assert the rendered value matches
  `format_cents` on the same rows.
- CSV: the existing `csv` crate with a BOM, mirroring `render_error_report` conventions
  (row per line, money formatted by `format_cents`).

## 8. Frontend design

- **`DashboardPage`** (replaces the index placeholder): metric cards (total outstanding,
  collected today, new debt today, customers owing/total, unpaid/partial/paid/overdue counts),
  then Recent payments (links to payment profiles; imported payments show their no-receipt
  rule) and Recent activity list. React Query `dashboardKeys.summary`.
- **`ReportsPage`** (replaces `/reports`): report selector, date-range inputs (per-report
  applicability), customer selector for statements, generic table from `columns`, totals row,
  and Export PDF / Excel / CSV buttons (dialog save paths; PDF renders via jsPDF from the same
  response using the receipt document patterns).
- **Statement:** `/customers/:customerId/statement` page (linked from the customer profile)
  reusing the reports table/export components with `kind='statement'`.
- API modules: `src/features/dashboard/api.ts`, `src/features/reports/api.ts` (types mirror the
  backend structs; `invokeCommand` only).

## 9. Tests (exit criteria)

Rust integration tests (`src-tauri/tests/dashboard.rs`, `src-tauri/tests/reports.rs`) on the
existing fixtures (canonical $4,227 data, $500 debt/$200 payment, two-debt customer):

1. Dashboard totals match hand-computed fixture values; imports do not move collected-today or
   new-debt-today; overdue/partial/unpaid/paid counts match.
2. Each report returns rows + totals that reconcile (sum of rows equals totals) and date filters
   include/exclude the boundary rows correctly.
3. Statement: opening/running/closing replay to the customer's current outstanding; reversals
   and adjustments appear with correct effects; range default is full history.
4. CSV and Excel exports byte-parse back to the same rows/totals as `report_get`; extension
   guards reject wrong extensions; locked session is rejected.
5. `report_save_pdf` validates magic/size.

Frontend (`vitest`): dashboard renders every metric from a mocked summary; reports page swaps
kinds, shows/hides date filters, renders rows and totals, disables exports until data loads;
statement page renders opening/running/closing.

## 10. What is left to the builder

- Exact SQL shape (single queries vs small sums) as long as definitions above hold.
- Column labels/wording consistent with existing screens.
- File naming suggestions for exports (default names include report kind + date).
- Test fixture construction details, reusing existing helpers.

## 11. Documentation

`ARCHITECTURE.md` commands table + §§8.6/8.7 flow, `TESTING.md` M9 evidence, `CHANGELOG.md`,
`IMPLEMENTATION_PLAN.md` status line, `README.md` pointer move to M10.
