# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Planning documentation set (Milestone 0):
  - `README.md` - project overview, requirements, setup, and documentation index
  - `REQUIREMENTS.md` - functional and non-functional requirements
  - `BUSINESS_RULES.md` - canonical definitions and financial rules
  - `ARCHITECTURE.md` - stack, process model, IPC, and decisions D1-D15
  - `DATABASE_SCHEMA.md` - tables, constraints, indexes, triggers, and invariants
  - `DATABASE_MIGRATIONS.md` - migration and compatibility policy
  - `FINANCIAL_LOGIC.md` - formulas, allocation, adjustments, reversals, and receipts
  - `SECURITY.md` - authentication, encryption, audit, and IPC hardening
  - `BACKUP_AND_RESTORE.md` - backup format, verification, and restore policy
  - `TESTING.md` - test layers, commands, mandatory scenarios, and manual checklist
  - `IMPLEMENTATION_PLAN.md` - milestones 1-11, exit criteria, and risks
  - `CHANGELOG.md` - this changelog
- Foundation application shell and tooling (Milestone 1):
  - Tauri v2, React 19, TypeScript, Vite, Tailwind CSS v4, ESLint, and Prettier scaffold
  - Rust foundation with structured logging, typed IPC error model, and app info command
  - Offline React shell with routing, providers, and error boundary
- Database layer (Milestone 2):
  - Complete SQLite schema with 15 STRICT tables, 26 indexes, and 21 triggers enforcing append-only history, payment immutability, balance consistency, and deletion guards
  - Invariant-enforcing transactional `write_session` with immediate write locking, rollback on error, and balance/status verification before commit
  - Eight integration tests covering schema invariants, transaction rollback, concurrent write serialization, and financial history guards
- Authentication (Milestone 3):
  - First-run administrator setup with Argon2id hashing, a single credential row, and a 10-character minimum password
  - DPAPI-protected 256-bit master key and AES-256-GCM encrypted application settings
  - Unlock, manual lock, 15-minute inactivity lock enforced in Rust, and exponential rate limiting after five failed attempts (1 s doubling to a 30 s cap)
  - Single-use 128-bit Crockford Base32 recovery codes, normalized input, and automatic replacement code issuance after a reset
  - Administrator display-name changes and audit entries for setup, unlock, lock, failed attempts, rate limiting, password changes, display-name changes, and recovery use
  - Typed IPC error layer, authentication gate, setup/login/recovery screens, administrator settings page, and sidebar lock control
  - Nine authentication integration tests plus rate-limit unit tests and fourteen frontend tests
- Customers and guarantors (Milestone 4):
  - Customer and guarantor CRUD with trimmed contact validation and optional digits-only phone normalization; names are not unique and phone numbers are never identity
  - Case-insensitive name/phone search plus active, archived, and all status filters
  - Duplicate-name warnings that require explicit confirmation and never merge or block distinct customers
  - Archive guards: customers only at zero outstanding balance, guarantors at any time; restore keeps all history and no hard deletes are exposed
  - Customer balance summaries computed only in Rust/SQL from debts and valid payment allocations, with active, paid, and overdue counts
  - Guarantor profiles with read-only linked debts and distinct customers through `debt_guarantors`, presented without any guarantor liability total
  - Entity-scoped audit entries for customer and guarantor create, update, archive, and restore operations
  - Customer and guarantor list, create/edit, and profile screens backed by typed Tauri commands
  - Eight customer and four guarantor integration tests plus eleven frontend tests (25 frontend tests total)
- Debts (Milestone 5):
  - Validated debt creation with integer-cent amounts, no future debt dates, due-date ordering, optional description/notes, and deduplicated guarantor links
  - Debt list with search, status (active/paid/cancelled/all), and due-date (any/overdue/has due date/no due date) filters, backend-computed paid amounts, overdue flags, guarantor counts, and allocation counts
  - Metadata edits (description, due date, notes, guarantor links) with added/removed guarantor auditing; customer, debt date, and original amount are immutable
  - Original-amount correction through migration 0002's signed `original_amount_correction` adjustment rows, allowed only before any payment allocation ever exists (reversed allocations still block), with a matching balance delta, `adjustment_increase`/`adjustment_decrease` event, and `debt_original_corrected` audit entry
  - Increase/decrease adjustments with required reasons, `paid` at a zero balance, `active` otherwise, and complete adjustment, event, and audit history
  - Cancellation with a required reason that rejects valid allocations, clears any remaining balance with a full-balance decrease adjustment, writes a `debt_cancelled` event, and keeps all history
  - Eight thin Tauri commands, typed debt API, dollar-input parsing/formatting, debt list, form, and profile screens with action forms, and customer-profile debt history
  - Twelve debt integration tests and 35 frontend tests across 7 files (51 Rust tests total)
- Payments (Milestone 6):
  - Migration 0003 limits payment methods to Cash, EVC Plus, Sahal, Premier Wallet, Bank Transfer, and Other, with a required reference for Other
  - Oldest-first allocation suggestions by `debt_date`, `created_at`, and `id`, with per-debt caps, exact-cent sums, payment-date floor against covered debt dates, and no future dates
  - Whole-payment recording with `request_id` idempotency: an identical retry returns the recorded payment while a reused id with different details is rejected
  - Yearly `RCPT-{YYYY}-{NNNNNN}` receipt numbers reserved inside the payment transaction with no sequence gaps on rollback
  - Atomic payment, allocation, balance, event, and audit writes guarded by the balance invariant; zero balances become `paid`
  - Whole-payment reversal once, with a required reason, previous/new allocation balances kept, balances restored, `payment_reversed` events, and `payment.reversed` audit entries
  - Typed payment API plus history list, recording form with suggested and editable allocations, payment profile with allocation history, and reversal UI
  - Eighteen payment integration tests and 44 frontend tests across 8 files (70 Rust tests total)
- Receipts (Milestone 7):
  - Migration 0004 adds append-only `company_logos`, `receipt_snapshots`, `receipt_snapshot_allocations`, and `receipt_prints`, with a new-payment-only snapshot guard, one-original partial index, and best-effort backfill for pre-M7 development payments
  - Payment recording now requires a company name and freezes company, logo version, customer, administrator, total balance after payment, and ordered allocation details inside the payment transaction
  - Versioned PNG/JPEG company logos stored in SQLite by SHA-256 (maximum 2 MiB) so database backups include them and historical receipts keep the logo used at payment time
  - Company profile card in Settings with name, address, phone, logo upload, logo removal, and inline validation
  - A4 (210×297mm) and dynamically sized 80mm receipt documents and PDFs rendered by jsPDF from one shared document model; 58mm is deferred
  - Receipt screen with preview toggle, `ORIGINAL`/`COPY` labelling, `REVERSED` reversal details, print history, payment-list and payment-profile links
  - Backend stores generated PDFs under the application data receipts directory, records each print, and opens the file with the system handler; stale COPY or reversal state returns a conflict
  - Legacy backfilled receipts warn when the company was not captured and refuse printing when the frozen company name is empty
  - Twelve receipt integration tests, two migration tests, five company tests, twenty-two payment tests, and 65 frontend tests across 11 files (93 Rust tests total)
- Import (Milestone 8):
  - CSV, XLSX, and XLS inspection with BOM and delimiter detection, Excel sheet selection, real Excel dates, a 10 MiB / 20,000-row cap, SHA-256 file identity, and in-file header/row checks
  - Explicit column mapping for Method A opening balances and Method B known history, including date formats, opening balance dates, debt keys, and optional payment columns
  - Full-file validation for amounts, dates, required fields, conflicting debt-key fields, per-debt over-allocation, duplicate headers, and duplicate rows; any invalid row blocks the file and a CSV error report can be downloaded
  - Review hardening: blank-only files and short CSV rows are rejected, a missing per-row opening date is a row error, keyed rows normalize guarantor comparisons and validate later-row phones, commit reuses the checked parse to close a TOCTOU window, and file parsing/validation/report rendering run off the async runtime
  - File-level re-import blocking by SHA-256 (including renamed copies), global normalized row-hash blocking, and likely-duplicate warnings that require explicit acknowledgement
  - Customer matching by unique normalized phone, same-name warnings that never merge customers, explicit choices for ambiguous or same-name-only rows, and archived customers excluded from linking
  - One-transaction commit of the batch, customers, guarantors, debts, imported payments and allocations, financial events, and audit entry; copied dates and amounts are never invented
  - Imported payments create no receipt numbers and are excluded from "Collected today"; the canonical fixture imports exactly $4,227 with blanks stored as null and same-name customers kept separate
  - Import wizard (file, mapping, preview, errors, warnings, choices, result) and import history with batch detail, plus receipt links hidden for imported payments
  - Thirty-five import integration tests and 82 frontend tests across 12 files (136 Rust tests total)
- Dashboard and reports (Milestone 9):
  - Backend dashboard summary with total outstanding, collected today, new debt today, customer and owing counts, unpaid/partial/paid/overdue counts, and recent payments and activity; integer cents throughout
  - Imported records are excluded only from "collected today" and "new debt today"; every other metric and report includes them on their original business dates, and overdue uses the plain definition with no import toggle
  - Eight backend reports: outstanding, collections, payment methods, overdue, partial, paid, import batches (labelled), and customer statement, all with date-range validation, column metadata, in-app links, and totals computed in Rust
  - Customer statement replays `financial_events` chronologically with opening and closing balances, adjustments, cancellations, imported payments, and reversals; unbounded statements close at the current outstanding
  - CSV exports mirror the on-screen layout and totals with a BOM; Excel workbooks carry numeric money cells and sanitized sheet names; PDFs are rendered by jsPDF from the same payload and validated (`%PDF-`, 10 MiB) before saving
  - Dashboard UI, reports page with kind/date/customer filters and export buttons, customer statement page and profile link, plus typed report APIs
  - Three dashboard and eighteen report integration tests plus ten frontend tests across three files (157 Rust tests and 92 frontend tests in 15 files total)

Milestone 1 (Foundation) is complete: the application shell, Rust backend foundation, and verification tooling are in place.

Milestone 2 (Database) is complete: schema, transactions, and tests are passing.

Milestone 3 (Authentication) is complete: setup, lock/unlock, rate limiting, inactivity expiry, recovery rotation, DPAPI round-trip, encrypted settings, and the authentication UI are all covered by passing tests.

Milestone 4 (Customers and guarantors) is complete: validated CRUD, duplicate-name warnings, search and status filters, archive guards, backend balance summaries, and read-only guarantor links are covered by 36 Rust tests and 25 frontend tests.

Milestone 5 (Debts) is complete: validated creation, metadata edits, original-amount correction, increase/decrease adjustments, cancellation guards, guarantor links, list filters, and per-debt history are covered by 51 Rust tests and 35 frontend tests.

Milestone 6 (Payments) is complete: company payment methods, oldest-first allocation suggestions, idempotent recording, yearly receipt numbering, atomic balances and events, whole-payment reversal, and the payment history, form, and profile screens are covered by 70 Rust tests and 44 frontend tests.

Milestone 7 (Receipts) is implemented: atomic receipt snapshots, a versioned company logo and profile, A4 and dynamically sized 80mm PDFs from one document model, COPY and REVERSED marking, print history, and payment-screen receipt links are covered by 93 Rust tests and 65 frontend tests. Real-printer sign-off for A4 and 80mm remains a manual user step; 58mm is deferred.

Milestone 8 (Import) is implemented: CSV/XLSX/XLS inspection, explicit mapping for opening balances and known history, full-file validation with downloadable error reports, SHA-256 and row-hash duplicate blocking, explicit customer matching and warning acknowledgement, single-transaction commits, batch history, and no-receipt imported payments are covered by 136 Rust tests and 82 frontend tests across 12 files. The canonical fixture imports exactly $4,227.

Milestone 9 (Dashboard and reports) is implemented: the Rust dashboard summary, eight reconciling reports, the customer statement replay, and CSV, Excel, and PDF exports that mirror the requested filters and totals are covered by 157 Rust tests and 92 frontend tests across 15 files. Imported records stay on their original dates everywhere except the two dashboard "today" metrics, and overdue has no import toggle.

## [0.1.0] - TBD

First planned release after Milestones 1-11 are complete.
