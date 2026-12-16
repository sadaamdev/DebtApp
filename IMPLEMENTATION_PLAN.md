 # Implementation Plan - HALAAL Debt Manager

Version 1.0 - Milestone 0

This plan governs implementation of Milestones 1-11 in order. It converts the specification into milestone deliverables and exit criteria. `Debt.md` and the supporting documents remain authoritative; this plan describes sequence and evidence.

## 1. Purpose and sequencing

- Milestones are implemented in order. No milestone starts before the previous milestone's exit criteria are met.
- No real company data is entered until Milestone 11 is complete and a backup has been restored successfully on a second computer (`Debt.md` section 22.4).
- Financial correctness, database reliability, and auditability take priority over features, polish, and speed.
- Scope changes to financial rules, schema, architecture, or security require approval and a decision record.
- Each milestone produces a working build with tests. Features are never batched untested.

## 2. Global definition of done

Every milestone must satisfy:

- Backend and frontend build; all required tests pass (see `TESTING.md` section 7).
- Financial operations run in Rust with SQLx; no balance authority lives in the frontend.
- Financial mutations and their audit entries share one transaction.
- Database invariants hold; migrations are forward-only and checksummed.
- No new secret, credential, or real customer data in the repository or logs.
- `README.md`, `TESTING.md`, `CHANGELOG.md`, and the relevant documents are updated when behavior changes.
- Acceptance criteria below are met and recorded in the milestone summary.

## 3. Milestones

### Milestone 1 - Foundation

Goal: a runnable, testable shell on Windows with the approved stack.

Deliverables:

- Tauri v2 project tree (`src-tauri`) and React 19 + Vite + TypeScript frontend.
- Tailwind CSS v4, shadcn/ui baseline components, Lucide icons, Inter font.
- React Router shell with the final navigation structure; global error boundary; query and store providers.
- Strict TypeScript, ESLint, Prettier, editor configuration.
- Rust module skeleton (commands, services, repositories, db, error, settings) with app data directory resolution and structured logging baseline.
- Initial `README` script wiring for dev, build, test, and lint.
- `npm test` (Vitest) and `cargo test` run.

Exit criteria:

- `npm run tauri dev` launches on Windows; production build (`npm run tauri build`) succeeds.
- `npm run build`, `cargo check`, `cargo test`, `npm test`, lint, and format checks pass.
- No SQL and no financial logic yet.

Risks: `create-tauri-app` refusing a non-empty repository (scaffold in a temporary directory and move selectively); WebView2 missing on the machine.

### Milestone 2 - Database

Goal: production schema with enforced integrity.

Deliverables:

- SQLx pool with `journal_mode=WAL`, `foreign_keys=ON`, `busy_timeout=5000`, `synchronous=FULL`; `BEGIN IMMEDIATE` transaction helper plus application write lock.
- `migrations/0001_initial.sql`: all 15 tables, constraints, indexes, and triggers from `DATABASE_SCHEMA.md`.
- Repository foundation and a shared balance-invariant checker that runs inside financial transactions.
- Test harness with temporary databases and migration application.
- Startup migration execution that fails closed.

Exit criteria:

- Fresh database migrates cleanly; triggers and constraints reject all prohibited writes.
- Invariant suite passes; test 8 (audit failure rolls back) passes.
- Corruption and WAL-recovery tests behave as specified.

Risks: SQLx compile-time macro setup requiring a live database; trigger mistakes silently allowing mutation (covered by direct trigger tests).

### Milestone 3 - Authentication

Goal: secure single-administrator access.

Deliverables:

- First-run password setup (minimum 10 characters), Argon2id hashing with per-credential parameters, single `admin_credentials` row.
- DPAPI-protected master key; encrypted settings storage.
- Unlock and lock, rate limiting (5 failures, doubling, 30 s cap), 15-minute inactivity lock.
- Recovery code (128-bit Crockford Base32, single use) and reset flow that issues a new recovery code.
- Admin display name setting; audit of security events.

Exit criteria: authentication, rate-limit, lock, recovery, and DPAPI round-trip tests pass; no password or key material logged.

Risks: Argon2 parameters too slow on old machines; recovery code loss requiring a documented support path.

### Milestone 4 - Customers and guarantors

Goal: complete customer and guarantor management.

Deliverables:

- CRUD with validation; names not required to be unique; phone fields never used as identity.
- Search and filter, profile shell, and customer list with balance summary from the backend.
- Archive rules: customers only at zero balance; guarantors at any time; no hard delete.
- Guarantor linking at customer level for later debt selection.

Exit criteria: CRUD, search, and archive-guard tests pass; archived records remain visible historically.

Risks: ambiguous duplicate customers; the UI must present explicit choices rather than merge by name (D13).

### Milestone 5 - Debts

Goal: full debt lifecycle except payments.

Deliverables:

- Create and edit debt; original amount greater than zero; debt date required and not future; due date optional and not before debt date.
- Original amount correction only before any allocation (edit path) with audit event.
- Cancellation rules with a balance-clearing decrease adjustment.
- Guarantors linked per debt; debt list and filters; status transitions.
- Invariant checks on every write.

Exit criteria: tests 10-11 pass; validation and correction tests pass; no debt mutation escapes audit.

Risks: editing semantics confusing original correction with adjustments; the UI must select the correct operation.

### Milestone 6 - Payments

Goal: authoritative allocations and reversals.

Deliverables:

- Allocation engine: payment not above customer total outstanding; per-debt caps; oldest-first by `debt_date`, `created_at`, `id`; allocations sum exactly to the payment.
- Payment date rules: not future, not before the debt date of any covered debt.
- `request_id` idempotency; status transitions to Paid at zero balance.
- Whole-payment reversal once, with reason, `payment_reversals` and events; per-debt previous and new balances stored.
- Audit entry and financial events in the same transaction; balance invariant enforced.

Note: receipt numbers are reserved in M6 because the schema requires them on every payment. M7 owns receipt rendering, A4/80mm layouts, COPY/REVERSED presentation, printing, and reprint flows.

Exit criteria: tests 1-7, 9, 12, 13 pass; idempotency and rollback tests pass.

Risks: floating-point temptation (forbidden); partial writes (covered by invariant and rollback tests).

### Milestone 7 - Receipts

Goal: consistent, reprintable receipts.

Status: implemented 2026-12-14. Automated evidence covers frozen snapshots, year rollover and gap-free numbering, A4/80mm document and PDF output, COPY/REVERSED flows, and print-state conflicts. Real-printer sign-off for A4 and 80mm remains a manual user step.

Deliverables:

- `RCPT-{YYYY}-{NNNNNN}` numbering inside the payment transaction; yearly sequences never reused.
- One snapshot per new payment freezing company name/address/phone and logo version, customer name/phone, administrator, total balance after payment, and ordered allocation descriptions, dates, amounts, and balances.
- A4 (210×297mm) and dynamically sized 80mm layouts from stored payment-time values; 58mm is deferred until the installed driver is verified.
- One receipt per payment; the first print is ORIGINAL; reprints are marked COPY; reversed receipts are marked REVERSED with date, reason, and administrator.
- Company profile in Settings with name/address/phone and SHA-256-deduplicated PNG/JPEG logo versions stored in SQLite (maximum 2 MiB), so backups include logos and old receipts keep their logo version.
- jsPDF PDF generation from one shared document model; Rust stores the PDF under application data, records the print, and opens it with the existing system opener. No new Tauri plugins or capabilities.
- Legacy backfilled receipts warn when the company profile was not captured and refuse printing when the frozen company name is empty.

Exit criteria: numbering, year rollover, snapshots, layout content, COPY/REVERSED flows, and print-state conflicts pass automated tests; real-printer sign-off is recorded as a manual user step.

Risks: printer driver variance; font and measurement differences between screen and PDF; previously generated PDFs cannot be revoked after a reversal.

### Milestone 8 - Import

Goal: safe historical onboarding.

Status: implemented and hardened 2026-12-15. Automated evidence covers 35 import integration tests: canonical $4,227 totals with null blanks and separate same-name customers, file and renamed-file re-import blocking, normalized row-hash blocking, preview fingerprint conflicts, acknowledgement-required warnings, exact-phone suggestions and explicit resolution of ambiguous phone matches, archived-customer rejection and earlier-row customer linking, Method B debt-key grouping, debt-only anchor rows, and payment ordering, over-allocation rejection, Excel blank-row and date handling, CSV/XLSX inspection, error reports, history, and imported-payment receipt/collection exclusion. Review hardening rejects missing opening dates, blank-only files, and header-width mismatches; normalizes keyed guarantor and phone checks; parses each commit once; and returns rows in physical order. All eight gates pass; 136 Rust tests and 82 frontend tests across 12 files are green.

Deliverables:

- CSV and Excel parsing; explicit column mapping; Method A opening balances and Method B known history.
- Validation: malformed values, required fields, dates, missing and duplicate detection; an error report blocks the entire file (D5).
- Duplicate import blocking via file SHA-256; global row-hash duplicates; likely-duplicate warnings with explicit confirmation (D6, D13).
- Single-transaction execution; batch and row records with source fingerprint.
- Canonical sample produces $4,227 exactly; imported payments excluded from receipts and "Collected today".

Exit criteria: tests 14-16 pass; a malformed file produces a downloadable error report and writes nothing.

Risks: inconsistent source formats; users expecting silent corrections (prohibited).

### Milestone 9 - Dashboard and reports

Goal: trustworthy operational visibility.

Status: implemented 2026-12-16. The backend dashboard summary and eight reports reconcile with the ledger fixtures: outstanding 130000 cents, collected today 50000 cents, new debt today 3 debts / 180000 cents, and canonical imported original 422700 cents. Imported records appear on their original dates in reports and are excluded only from the two dashboard "today" metrics; overdue uses the plain definition with no import toggle. Statements replay opening, adjustments, cancellations, imported payments, and reversals to a closing balance. CSV and Excel exports re-run the backend query and mirror totals; PDFs are rendered from the same payload and validated before saving. All eight gates pass; 157 Rust tests and 92 frontend tests across 15 files are green.

Deliverables:

- Dashboard metrics computed in Rust: total outstanding, collected today, new debt today (excludes imports), customer counts, unpaid, partially paid, paid, overdue, recent payments and activity.
- Reports: outstanding, collections, customer statement (full history default, optional range), partial, paid, overdue, import batches (labeled), date ranges.
- Exports: PDF, Excel, CSV mirroring filters and totals.

Exit criteria: formulas match fixtures; exports contain matching totals; date-range tests pass.

Risks: metric definitions drifting from `FINANCIAL_LOGIC.md`; tests pin the definitions.

### Milestone 10 - Backup and restore

Goal: durable, verified data protection.

Deliverables:

- `.hdbbackup` creation: `VACUUM INTO`, `integrity_check`, AES-256-GCM encryption with Argon2id-wrapped key, atomic rename, read-back verification, manifest record.
- Daily auto-backup on first unlock (24 h), 30 verified automatic backups retained, manual backups never auto-deleted, never delete the last verified backup (D3).
- Restore: safety backup, schema compatibility (reject newer, migrate older), D2 warnings, offer a new password, support recovery-passphrase restore.
- Failure handling per `BACKUP_AND_RESTORE.md`.

Exit criteria: test 17 passes; retention and rejection tests pass; second-computer restore recorded.

Risks: forgetting the passphrase (warnings and recovery procedures documented); backups kept on the same disk only (user guidance).

### Milestone 11 - QA and release

Goal: release-ready Windows build.

Deliverables:

- Full regression and E2E matrix.
- Manual Windows checklist: real A4/80mm/58mm printing, clean install, upgrade, uninstall, second-computer restore, kill-during-write recovery, startup target, resolutions, offline operation.
- Reliable installer and upgrade/migration procedure; performance pass; user guide.
- Final documentation review; version tagged; `CHANGELOG.md` release entry.
- Real company data may be entered only after sign-off and a verified backup and restore cycle.

Exit criteria: the release checklist below is complete; no open P0/P1 defects.

Risks: last-minute scope creep; printer availability; installer signing (if required) outside current scope.

## 4. Release checklist

- [ ] All mandatory tests, E2E, and manual checks pass.
- [ ] Installer verified on clean Windows 10/11 x64.
- [ ] Upgrade from the previous released version migrates correctly.
- [ ] Backup created on machine A restores on machine B with the recovery passphrase.
- [ ] No open P0/P1 issues; P2 issues documented.
- [ ] Documentation set complete and current (all 12 documents).
- [ ] `CHANGELOG.md` updated and version tagged.
- [ ] Real-data cutover runbook (backup, import, verification) approved.

## 5. Risk register

| Risk | Impact | Mitigation |
|---|---|---|
| Printer and driver differences | Receipts misaligned or unreadable | Test real printers early (M7); provide A4 and 80mm baselines; document the 58mm constraint |
| SQLite corruption or power loss | Financial data loss | WAL with FULL sync, integrity checks, backups, kill tests (M2, M10) |
| Argon2 cost on old hardware | Slow unlock | Measure tuned parameters on target-class machines; document acceptable ranges |
| Import format chaos | Wrong historical data | Strict validation, full-file blocking, preview, error report, no invention |
| Scope creep | Delays, instability | Change control; the specification is authoritative; the out-of-scope list is enforced |
| Missing toolchain or network | Scaffold blocked | Verify npm and cargo access; document an offline fallback |
| Windows-only testing gaps | Desktop regressions | E2E and manual matrix on Windows; no claims for untested platforms |
| Financial rule drift | Wrong balances | Tests 1-17 and the invariant suite gate every milestone |

## 6. Change control

- Architecture, schema, financial rules, and security changes require approval and a decision record in the relevant document.
- Implementation details may vary from this plan if the specification, tests, and invariants are preserved.
- Milestone order may only be changed with approval; skipping tests is not permitted.
- Every behavior change updates `TESTING.md`, the relevant document, and `CHANGELOG.md`.
