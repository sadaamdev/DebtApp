# Testing Strategy - HALAAL Debt Manager

Version 1.0 - Milestone 0

This document defines how HALAAL Debt Manager is tested: what must be tested, at which layer, with which commands, and what evidence is required before a milestone is considered complete. It implements `Debt.md` section 17 and the engineering requirements in `Debt.md` section 22.

## 1. Purpose and principles

- Financial correctness is verified below the UI. Every rule that affects money, balances, allocations, receipts, audit records, or backups is tested in Rust against a real SQLite database with the production migrations applied.
- Tests use synthetic data only. Real company records must never appear in tests, fixtures, examples, or screenshots until Milestone 11 is complete and a backup has been successfully restored on a second computer (`Debt.md` section 22.4).
- A milestone is not complete until its required tests pass on Windows and the results are recorded in that milestone's summary.
- Bugs in financial logic are fixed at the source. The UI must never compensate for a backend calculation error.
- Tests are part of the change. A behavioral change without updated or added tests is incomplete.

## 2. Test layers

| Layer | Scope | Tooling | Location |
|---|---|---|---|
| Rust unit tests | Pure functions: money arithmetic, allocation ordering, validation helpers, receipt formatting, normalization | `cargo test` | `src-tauri/src/**` (`#[cfg(test)]`) |
| Rust integration tests | Repositories, services, migrations, constraints, triggers, transactions, rollback, invariants, backup encryption | `cargo test` with a temporary database per test | `src-tauri/tests/` |
| Frontend unit and component tests | Components, forms, validation messages, routing, stores, formatting | Vitest + React Testing Library | `src/**/*.test.ts(x)` |
| End-to-end tests | Packaged Windows application: login, CRUD, payment, receipt, import, backup/restore | WebdriverIO + `tauri-driver` | `e2e/` |
| Manual verification | Real printers, installer lifecycle, second-computer restore, visual checks | Checklist in section 9 | Physical Windows machine |

The frontend layer never asserts an authoritative balance computed in TypeScript. It asserts that backend-provided values are displayed and that invalid input is rejected before submission. Tauri IPC boundaries are mocked in component tests.

Playwright is not used for the desktop application because it cannot drive Tauri windows. It may only be used for browser-only tooling if such tooling is ever added.

## 3. Commands

From the repository root:

```powershell
npm test                            # Vitest + React Testing Library
cargo test --manifest-path src-tauri/Cargo.toml
npm run build                       # TypeScript check + Vite production build
cargo check --manifest-path src-tauri/Cargo.toml
npm run test:e2e                    # WebdriverIO + tauri-driver (from Milestone 6)
```

Linting and formatting commands (`npm run lint`, `npm run format:check`) are added in Milestone 1 when ESLint and Prettier are configured; they join the run order in section 11.

Rust integration tests create an isolated temporary database, apply the embedded migrations through `sqlx::migrate!`, and remove the database afterward. They never touch the application data directory and never reuse a developer's database.

## 4. Test data and fixtures

Fixtures live under `src-tauri/tests/fixtures/` and `e2e/fixtures/`. All values are synthetic.

The canonical import sample contains exactly:

| Customer | Debt | Phone | Guarantor |
|---|---|---|---|
| Test Customer A | $752 | (blank) | (blank) |
| Test Customer B | $1,493 | 610000001 | Test Guarantor |
| Test Customer B | $1,982 | 610000002 | (blank) |

The expected imported total is **$4,227** across 3 debts. The two "Test Customer B" rows must remain separate customers because the UI cannot prove they are the same person; blanks must be stored as null, not as empty strings. The committed fixture is `src-tauri/tests/fixtures/imports/canonical-opening-balances.csv`; `src-tauri/tests/imports.rs` asserts the preview and commit totals, nulls, and separate customer records.

Additional fixtures cover: a $500 debt with a $200 payment (tests 1-2), two debts owned by one customer for allocation ordering (tests 3 and 13), and a nearly exhausted balance for over-allocation tests (test 4). Backup fixtures are generated at test time, not committed, because each uses a random salt and nonce.

## 5. Mandatory financial and behavioral tests

These 18 scenarios are mandatory. They are the acceptance floor for the milestones that own them.

| # | Scenario | Expected result | Milestone |
|---|---|---|---|
| 1 | $500 debt, $200 payment | Outstanding $300; debt partially paid | M6 |
| 2 | Additional $300 payment on the same debt | Balance $0; status Paid | M6 |
| 3 | One payment covering two debts | Allocations sum exactly to the payment; each debt reduced correctly | M6 |
| 4 | Payment allocation exceeds a debt's outstanding | Entire payment rejected; nothing written | M6 |
| 5 | Payment exceeds the customer's total outstanding | Rejected; nothing written | M6 |
| 6 | Reversal of a valid payment | Balances restored to pre-payment values; reversal recorded once with reason | M6 |
| 7 | Second reversal of the same payment | Rejected | M6 |
| 8 | Audit insert fails during a payment transaction | Whole transaction rolls back; no payment, allocation, balance change, or audit row remains | M2 |
| 9 | Same `request_id` submitted twice | Exactly one payment exists; second request returns the recorded result | M6 |
| 10 | Cancel a debt with valid allocations | Rejected | M5 |
| 11 | Decrease adjustment below amount already paid | Rejected | M5 |
| 12 | Payment dated in the future, or before a covered debt's debt date | Rejected | M6 |
| 13 | Allocation across debts | Oldest first by `debt_date`, then `created_at`, then `id` | M6 |
| 14 | Import the canonical sample | Total exactly $4,227; blanks null; same-name customers separate | M8 |
| 15 | Re-import the identical file | Blocked by file SHA-256; no rows written | M8 |
| 16 | Imported payments | No receipts generated; excluded from "Collected today" | M8 |
| 17 | Restore a backup | Balances, customers, debts, payments, events, and receipt numbers match; also verified on a second computer using the recovery passphrase | M10 |
| 18 | Dashboard and report fixtures | Outstanding $1,300.00; collected today $500.00; new debt today 3 / $1,800.00; statement opening plus effects equals closing | M9 |

Test 8 is a schema-and-transaction test in Milestone 2 because it validates that audit failure aborts the transaction. Tests 10-11 are enforced by debt and adjustment services in Milestone 5 and re-run with the full suite. Tests 14-16 run against the import pipeline and its fixtures. Test 18 runs in the dashboard and reports integration suites.

## 6. Database reliability tests (`Debt.md` section 22.1)

Every financial transaction test checks the balance invariant inside the transaction; a transaction that would leave the database inconsistent must fail and roll back.

- Mid-transaction failure: force a constraint violation after some inserts and verify that no partial payment, allocation, adjustment, event, or audit row remains.
- Process termination: kill the development application during repeated payment writes; on restart the database opens, `PRAGMA integrity_check` returns `ok`, and every balance matches the invariant.
- WAL recovery: open a database with a live WAL file produced by an interrupted write; recovery must yield consistent committed data.
- Corruption handling: a truncated or corrupt database fails closed with a clear error and no silent repair or data invention.
- Migration safety: a fresh database runs all migrations; an upgrade fixture from the previous schema migrates forward; a failed migration leaves the database usable or restorable from its pre-migration backup.
- Concurrency: two simultaneous payment attempts cannot over-allocate the same debt; `BEGIN IMMEDIATE` plus the application write lock is exercised by a test.
- Backup integrity: backup creation writes to a temporary file, verifies read-back, and renames atomically; restore rejects a newer schema version and always creates a safety backup first.

## 7. Per-milestone requirements

| Milestone | Required evidence before completion |
|---|---|
| M1 Foundation | `npm run build`, `cargo check`, `cargo test`, lint, and format pass; app launches on Windows; shell routes and error boundary render |
| M2 Database | All tables, constraints, indexes, triggers, migrations, invariant and rollback tests pass; test 8 passes; concurrent-write guard test passes |
| M3 Authentication | First-run setup, unlock, wrong-password rate limit, inactivity lock, recovery code single use, new recovery code after reset, DPAPI key round-trip tests |
| M4 Customers and guarantors | CRUD, validation, search, archive rules (D8), zero-balance enforcement, profile data loading tests |
| M5 Debts | Create/edit validation, original amount correction only before allocations, cancellation rules, due-date rules, guarantor linking; tests 10-11 pass |
| M6 Payments | Tests 1-7, 9, 12, 13 pass; allocation and idempotency tests; transaction rollback tests |
| M7 Receipts | Receipt numbering including year rollover and gap check; A4 and 80mm output content; COPY and REVERSED flows; frozen snapshots and company/logo versioning; print-state conflicts; real-printer manual sign-off (pending user step) |
| M8 Import | Tests 14-16 pass; malformed rows block the file with a downloadable error report; duplicate detection; single-transaction execution |
| M9 Dashboard and reports | Dashboard metrics and report formulas match fixtures; exports match filters and totals; date-range behavior |
| M10 Backup and restore | Test 17 passes; auto-backup retention (30), verification, restore safety backup, schema rejection, new-password offer, recovery-passphrase restore |
| M11 QA and release | Full regression, E2E matrix, manual Windows checklist, clean install and upgrade, second-computer restore, performance targets |

### 7.1 M7 receipt automated evidence

Rust (`cargo test`):

- Migration 0004 backfills snapshots and allocations for pre-M7 payments and enforces the new append-only, logo-size, one-original, and new-payment-only guards.
- Company settings validation, trimmed values, audit entries, PNG/JPEG sniffing, SHA-256 logo deduplication, 2 MiB rejection, and logo removal that keeps historical rows.
- Payment snapshots freeze company, logo version, customer, administrator, total balance after payment, and ordered allocation descriptions, dates, amounts, and before/after balances; a missing company name or snapshot failure writes nothing.
- Receipt reads are unchanged by customer, debt, company, logo, and administrator edits; reversal adds REVERSED data without changing the snapshot; legacy backfills report an unknown total.
- Receipt numbers are gap-free, reset by payment year, survive reversal, and do not advance after a rollback.
- First print is ORIGINAL, later prints are COPY across formats, stale COPY or reversal state is a conflict with no row or file, invalid PDFs and legacy blank-company receipts are refused, and print history drives `nextPrintIsCopy`.
- A4 and dynamically sized 80mm PDFs are generated from one shared document model; missing or unreadable logos fall back to text; ORIGINAL/COPY and REVERSED/COPY combinations render.
- The receipt screen renders frozen values, COPY/REVERSED states, print history, legacy warnings, expected print flags, and conflict retry guidance; payment screens link to receipts.

Manual evidence remains required: check the A4 and 80mm items in section 9 on the company's real printers and record the machine, printer models, and date. Automated tests do not prove physical printer output.

### 7.2 M8 import automated evidence

Rust (`cargo test`, 35 import integration tests in `src-tauri/tests/imports.rs`):

- CSV inspection reports headers, rows, and SHA-256; duplicate headers and unknown extensions are rejected; semicolon delimiters and one leading BOM are handled; XLSX sheet listing and real Excel dates are read; an unlocked session is required.
- The canonical fixture previews and commits 3 opening balances totalling exactly $4,227; blanks stay null and the two same-name customers remain separate.
- An invalid amount blocks the whole file; error reports contain row details, raw rows, and a BOM; no rows are written until the file is clean.
- Re-import of the same file and of a renamed copy is blocked by SHA-256; a changed file SHA with the same normalized row is blocked by row hash; commit rejects a file changed after preview and a changed interpretation of the same file.
- Same-name warnings require explicit acknowledgement; an exact normalized phone suggests an existing customer; conflicting debt-key fields, a phone missing from the anchor row, and blank Excel rows before the last data row are handled without inventing values.
- Method B groups by debt key, orders payments by date, preserves original dates, blocks over-allocation on grouped and single rows, uses the selected date format for opening date columns, and accepts a debt-only anchor row followed by payment rows.
- Ambiguous phone matches can be resolved with an explicit customer choice; archived customers cannot be linked; a row can link to an earlier row's customer but not a later row.
- A missing per-row opening date with no batch date blocks the file instead of dropping the record; blank-only files and CSV rows whose width differs from the header are rejected, so no empty batch can commit.
- Keyed rows accept case/spacing-equivalent guarantors, validate later-row phones with the contact rules, reject a phone missing from the anchor, and return commit rows in physical order.
- Commit parses the checked file once, and file parsing, validation, and error-report rendering run in blocking tasks rather than on the async runtime.
- Imported payments create no receipt numbers and are excluded from `collected_cents_on`; history lists batches newest first with row references.

Frontend (`npm test`, 13 import tests in `src/features/imports/imports.test.tsx`):

- File selection and header display, Excel sheet switching, already-imported blocking, required name/amount mappings, method and mapping request payloads, row errors with commit disabled, error-report saving, warning acknowledgement, customer choices and commit summary, ambiguous-match choices, newest-first history, and imported-payment batch detail.
- Payment screens hide receipt links and receipt actions for imported payments; two additional payment tests cover this.

Full gates: `npm run lint`, `npm run format:check`, `npm run build`, `npm test` (82 tests, 12 files), `cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo check`, and `cargo test` (136 tests, 0 failures) all pass.

### 7.3 M9 dashboard and reports automated evidence

Rust (`cargo test`, 3 dashboard tests and 18 report tests):

- The dashboard fixture pins total outstanding 130000 cents, collected today 50000 cents, new debt today 3 debts / 180000 cents, customer and status counts, and recent payments and activity. Imported payments are excluded from collected today and imported debts from new debt today.
- Outstanding, partial, paid, collections, payment-method, overdue, and import-batch reports reconcile with the ledger and the canonical import fixture (imported original 422700 cents). Date ranges filter business dates and inverted ranges are rejected.
- Overdue uses the plain definition with no import toggle; imported debts appear on their original dates.
- Statements replay opening, adjustments, cancellations, imported payments, and reversals. Opening plus effects equals closing, and an unbounded statement closes at the customer's current outstanding.
- CSV exports mirror the report layout and totals with a BOM. Excel workbooks parse back to the same headers, rows, and numeric totals with a sanitized 31-character sheet name. PDF saving validates the `%PDF-` magic and 10 MiB cap. Wrong extensions and locked sessions are rejected.

Frontend (`npm test`, 3 dashboard tests, 5 reports tests, and 2 statement tests):

- Dashboard cards, the status strip, recent payments (including the no-receipt label for imports), and recent activity render from the backend summary.
- Reports switch kinds and columns, hide date filters for import batches, render totals, and pass the current filters to CSV and Excel exports. PDF export saves base64 output through the dialog path.
- The customer statement route renders opening and closing balances and links back to the profile; the customer profile links to the statement.

Full gates: `npm run lint`, `npm run format:check`, `npm run build`, `npm test` (92 tests, 15 files), `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo check`, and `cargo test` (157 tests, 0 failures) all pass.

### 7.4 Deferred and documented limitations

- 58mm receipt layout is not offered in M7; it remains deferred until the installed driver is verified.
- A reversed payment does not revoke PDFs already generated or paper already handed to a customer. In-app rendering and future reprints show REVERSED; existing files are outside the application's control.

## 8. End-to-end scenarios

Once payments and receipts exist (Milestone 6 onward), E2E tests cover:

- First-run password setup, lock, unlock, and recovery reset with a new recovery code.
- Create a customer and a guarantor; link the guarantor to a debt.
- Create a debt, record a partial payment, record the balance-clearing payment, and verify status becomes Paid.
- Reverse a payment and verify balances and audit display.
- Attempt a prohibited action (archive a customer with debt, cancel a debt with allocations) and verify the message and unchanged state.
- Record a multi-debt payment and verify oldest-first allocation and one receipt.
- Import the canonical sample, verify $4,227, and confirm re-import is blocked.
- Create a backup, change data, restore the backup, and verify exact balances.

The full matrix runs in Milestone 11 against the packaged installer.

## 9. Manual Windows checklist

- [ ] A4 receipt prints correctly on a real printer (layout, page break, fonts, amounts).
- [ ] 80mm thermal receipt prints correctly on a real printer.
- [ ] 58mm receipt printing remains deferred; no 58mm layout is offered in M7 until the installed driver is verified.
- [ ] Reprint shows the same receipt number marked COPY.
- [ ] Reversed receipt is marked REVERSED with the reversal date and reference.
- [ ] Dashboard totals reconcile with a hand-counted daily ledger.
- [ ] CSV, Excel, and PDF report exports open correctly and match on-screen totals.
- [ ] Clean install, upgrade over a previous version, and uninstall behave as documented.
- [ ] Second computer restores a backup with the recovery passphrase and matches all balances.
- [ ] Application starts in under 3 seconds on the target machine with a representative dataset.
- [ ] Layout is usable at 1366x768 and 1920x1080.
- [ ] All core features work with the network disconnected.
- [ ] Killing the app during idle and during a write leaves the database consistent on restart.

Mark each item when verified and record the machine, printer models, and date in the milestone summary.

## 10. Coverage expectations

Coverage is targeted, not driven by a single global percentage threshold:

- Core financial logic (allocation, balances, adjustments, reversal, cancellation, invariants): near-exhaustive branch coverage; every rule has at least one positive and one negative test.
- Import validation, duplicate detection, and error reporting: every rejection path tested.
- Backup, encryption, restore, authentication, and rate limiting: every failure mode tested.
- UI rendering and forms: state and validation paths for critical screens; no attempt to exhaust trivial styling code.
- A global coverage gate may be added later, but it must never lower the financial-critical expectations above.

## 11. Run order and CI

Local run order before committing:

```powershell
npm run lint
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npm test
```

CI (Windows runner) runs the same order plus `npm run test:e2e` from Milestone 6. A failing financial test blocks the branch. E2E tests may be marked retry-once for flaky driver startup only; financial assertions are never retried differently from the first run.

## 12. Definition of done

A change is done when:

- Required tests for the milestone pass and new behavior has tests.
- `npm run build`, `cargo check`, `cargo test`, and `npm test` pass (plus lint and format once configured).
- Financial invariants are checked inside the relevant transactions and the invariant test suite passes.
- Failure paths (validation, rollback, rate limit, restore rejection) are tested, not only happy paths.
- Documentation and `TESTING.md` are updated when behavior changes.
- No real company data appears in test artifacts.

## 13. Known constraints

- End-to-end testing is Windows-only because `tauri-driver` and WebView2 are required.
- Printer tests depend on hardware and drivers; they are manual and must be recorded with model names.
- A reversed payment does not revoke PDFs already generated or paper already handed out; only in-app rendering and future reprints show REVERSED.
- jsPDF's built-in Helvetica covers Latin-1 only; non-Latin receipt fonts are out of scope for M7.
- The canonical import fixture is synthetic; real imports are tested only with anonymized copies after M11 sign-off.
- Startup and large-dataset timings are hardware-dependent; record the reference machine and dataset size.
- SQLite rollback and process-kill behavior is tested on Windows; differences on other platforms are out of scope because the product is Windows-only.
