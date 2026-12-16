# Architecture

HALAAL Debt Manager is an offline-first Windows desktop application built with Tauri v2, React 19, Rust, and SQLite. This document describes the system structure, the IPC boundary, and the rules that keep financial behavior correct.

Related documents: [REQUIREMENTS.md](REQUIREMENTS.md), [BUSINESS_RULES.md](BUSINESS_RULES.md), [DATABASE_SCHEMA.md](DATABASE_SCHEMA.md), [DATABASE_MIGRATIONS.md](DATABASE_MIGRATIONS.md), [FINANCIAL_LOGIC.md](FINANCIAL_LOGIC.md), [SECURITY.md](SECURITY.md), [BACKUP_AND_RESTORE.md](BACKUP_AND_RESTORE.md), [TESTING.md](TESTING.md).

## 1. Principles

- The Rust backend is the only authority for financial calculations and state changes.
- React renders state and sends typed commands. It never runs SQL and never computes authoritative balances.
- Every financial operation runs in one database transaction together with its audit entry and financial event.
- Money is stored and transported as integer cents. Floats are never used for money.
- Business dates are calendar dates (`YYYY-MM-DD`). They are never shifted by timezone conversion.
- The application is fully usable offline. No core feature depends on an internet connection.
- Correctness is never traded for speed.

## 2. System Overview

```mermaid
flowchart LR
  subgraph UI["React 19 + TypeScript"]
    Screens --> FeatureHooks["Feature hooks / TanStack Query"]
    FeatureHooks --> IPCClient["Typed IPC client"]
  end

  IPCClient -->|"invoke command"| Tauri["Tauri IPC boundary"]

  subgraph Backend["Rust backend"]
    Tauri --> Handlers["Command handlers"]
    Handlers --> Services["Domain services"]
    Services --> Audit["Audit + financial events"]
    Services --> SQLx["SQLx"]
  end

  SQLx --> SQLite[("SQLite (WAL)")]
  Services --> Crypto["Argon2id / AES-256-GCM / DPAPI"]
  Services --> Files["Backup files, logo storage"]
```

| Layer | Responsibility |
| --- | --- |
| Presentation (React) | Screens, forms, tables, filters, display formatting. Sends commands and renders results. |
| IPC boundary (Tauri) | Typed command surface. Serializes requests and responses. Enforces command availability. |
| Domain services (Rust) | Validation, authorization checks, allocation, adjustments, reversals, imports, receipts, reports, audit, transactions. |
| Persistence (SQLite via SQLx) | Relational storage, constraints, triggers, WAL. No access from React or JavaScript. |
| System integration (Rust/OS) | Local file storage, DPAPI key protection, PDF/printing handoff, backup folder access. |

## 3. Technology Stack

| Area | Choice |
| --- | --- |
| Shell | Tauri v2 |
| Frontend | React 19, TypeScript, Vite |
| Styling | Tailwind CSS v4, shadcn/ui, Lucide icons |
| Routing | React Router |
| Server state | TanStack Query |
| Client state | Zustand |
| Forms and validation | React Hook Form + Zod (UI-level), Rust re-validates all input |
| Tables | TanStack Table |
| Charts | Recharts |
| PDF | jsPDF (A4 and 80mm receipt output) |
| Spreadsheets | ExcelJS (exports), calamine (XLSX imports, Rust) |
| Notifications | Sonner |
| Dates | date-fns (display only); business dates come from Rust |
| Database | SQLite via SQLx only |
| Tests | Vitest + React Testing Library, `cargo test`, WebdriverIO + tauri-driver |
| Quality | ESLint, Prettier, rustfmt, clippy |

Forbidden dependencies: the Tauri SQL plugin and `rusqlite`. All database access goes through SQLx inside Rust services.

## 4. Request Lifecycle

1. A screen calls a typed command through the IPC client, for example `payments.record`.
2. The Tauri command handler receives `{ requestId, payload }`.
3. The handler checks that a session is unlocked and that the caller is allowed to perform the command.
4. The domain service validates the payload (types, ranges, required fields, business rules).
5. Financial work opens a SQLite transaction with `BEGIN IMMEDIATE`.
6. The service writes the financial rows, the activity log, and the financial events.
7. The balance invariant is checked inside the same transaction. Any violation aborts the transaction.
8. The transaction commits. Only then does the backend return the result.
9. The response is a typed DTO. The frontend caches are updated and the screen re-renders.

A command either completes fully or changes nothing.

## 5. IPC Contract

### 5.1 Command naming

Commands are named `<domain>.<action>`, for example:

| Domain | Commands |
| --- | --- |
| `auth` | `setup`, `unlock`, `lock`, `change_password`, `reset_with_recovery` |
| `customers` | `list`, `get`, `create`, `update`, `archive`, `restore` |
| `guarantors` | `list`, `get`, `create`, `update`, `archive`, `restore` |
| `debts` | `list`, `get`, `create`, `update`, `cancel`, `adjust` |
| `payments` | `record`, `list`, `get`, `reverse` |
| `receipts` | `get`, `print` |
| `company` | `get`, `update`, `set_logo`, `remove_logo` |
| `imports` | `inspect`, `preview`, `commit`, `list`, `get`, `save_error_report` |
| `dashboard` | `summary` |
| `reports` | `get`, `export_csv`, `export_excel`, `save_pdf` |
| `backup` | `create`, `restore`, `list`, `verify` |
| `settings` | `get`, `update` |
| `audit` | `list` |

### 5.2 Envelope

Every command uses the same envelope and returns a typed result.

```ts
type CommandRequest<T> = {
  requestId: string; // UUID; idempotency key for financial commands
  payload: T;
};

type AppError = {
  code:
    | "validation"
    | "unauthorized"
    | "forbidden"
    | "not_found"
    | "conflict"
    | "rate_limited"
    | "internal";
  message: string; // safe to display
  details?: Record<string, unknown>;
};

type AppResult<T> = { ok: true; data: T } | { ok: false; error: AppError };
```

The frontend uses one typed wrapper (`invokeCommand<TPayload, TResult>`) so command names and payload types stay in one place.

### 5.3 DTO conventions

| Data | Representation |
| --- | --- |
| Identifiers | UUID strings |
| Money | `amountCents: number` — integer cents only (`-` never used for stored amounts; signs appear only in computed effects) |
| Business dates | `YYYY-MM-DD` strings |
| Timestamps | ISO-8601 UTC strings |
| Lists | `{ items, total, page, pageSize }` with server-side pagination |
| Status values | Lowercase enums, for example `active`, `paid`, `cancelled`, `valid`, `reversed` |

The frontend formats cents and dates for display (`$1,234.56`, `08/12/2026`). Formatting never changes stored values.

Reports return a complete `columns`/`rows`/`totals` payload without pagination because the screen and exports must mirror every row. Entity lists keep server-side pagination.

### 5.4 Error model

| Code | Meaning |
| --- | --- |
| `validation` | Invalid or missing input, broken business rule, failed parse |
| `unauthorized` | No unlocked session |
| `forbidden` | Action not allowed |
| `not_found` | Entity does not exist or is not visible |
| `conflict` | Duplicate or state conflict (for example re-import, double reversal) |
| `rate_limited` | Too many failed attempts or requests |
| `internal` | Unexpected failure; details are logged locally, not exposed |

Database error text, SQL, stack traces, and secrets are never returned to the UI.

### 5.5 Idempotency

Financial commands accept a `requestId`. `payments.record` stores it in `payments.request_id` with a unique constraint. Repeating the same request returns the existing payment result instead of creating a second payment. Other write commands may use the same pattern where retries are possible.

## 6. Backend Modules

```text
src-tauri/src/
  main.rs            application bootstrap
  commands/          thin Tauri command handlers, one per domain
  domain/
    auth.rs          setup, unlock, lock, password change, recovery, rate limiting
    customers.rs     customer service
    guarantors.rs    guarantor service
    debts.rs         debt lifecycle, corrections, cancellation, adjustments
    payments.rs      payment recording, allocation, reversal
    receipts.rs      receipt read model, print tracking, PDF file storage
    company.rs       company profile and versioned logos
    imports.rs       inspect, preview, validation, mapping, commit, history, error report
    reports.rs       report queries and export data
    dashboard.rs     dashboard aggregates
    backup.rs        encrypted backup and restore
    settings.rs      settings keys and preferences
    audit.rs         activity log writes
  db/
    mod.rs           pool, pragmas, transaction helpers
    migrations.rs    embedded migration runner
    invariant.rs     balance invariant checks
  support/
    money.rs         integer cent parsing and arithmetic helpers
    time.rs          local business date, UTC timestamps
    error.rs         AppError mapping
    crypto.rs        Argon2id hashing, AES-256-GCM, DPAPI key wrap
```

Rules:

- Command handlers contain no business logic. They validate session state, call a service, and map the result.
- Services own validation and transaction scope.
- Any function that changes money runs inside a single transaction.
- Audit and financial event writes are part of that transaction, never a separate follow-up.
- Migrations run once at startup, before any command is accepted.

## 7. Frontend Structure

```text
src/
  app/               routing, providers, application shell
  components/        shared UI primitives (shadcn/ui based)
  features/
    auth/            login, first-run setup, recovery, change password
    dashboard/       summary cards and activity
    customers/       list, profile, add/edit, archive
    debts/           list, details, add/edit, cancel, adjustments
    payments/        record payment, payment list
    receipts/        receipt document model, preview, print/reprint
    imports/         file selection, mapping, preview, error report
    reports/         report screens, filters, export
    backup/          backup, restore, auto-backup status
    settings/        company details, logo, preferences
  lib/
    ipc.ts           typed command client and error normalization
    format.ts        cents/date display helpers
    schemas.ts       Zod schemas for form-level validation
  styles/            Tailwind entry and design tokens
```

Screen inventory (per specification §7 and §12): Login, Dashboard, Customers, Customer Profile, Debt Details, Add/Edit Debt, Record Payment, Payment Receipt, Import, Reports, Backup & Restore, Settings.

Frontend rules:

- Balances and totals are always requested from the backend; they are never derived from cached lists.
- Mutations invalidate the affected TanStack Query keys after success.
- Optimistic updates are not used for financial data.
- Forms validate shape and format; Rust re-validates value and business rules.
- Empty, loading, and error states are designed, not accidental.
- Amount inputs accept decimals from the user and are converted to cents before sending; the backend validates the integer cents.

## 8. Core Data Flows

### 8.1 Record payment

```mermaid
sequenceDiagram
  participant U as React UI
  participant H as Rust command handler
  participant S as Payment service
  participant D as SQLite

  U->>H: payments.record(requestId, payload)
  H->>H: check unlocked session
  H->>S: execute(requestId, payload)
  S->>S: validate amount, date, customer, method, company name
  S->>D: BEGIN IMMEDIATE
  S->>D: load open debts (oldest first)
  S->>D: reject over-allocation / over-payment
  S->>D: reserve receipt number
  S->>D: insert payment, allocations
  S->>D: insert frozen receipt snapshot and allocation snapshots
  S->>D: update debt balances and statuses
  S->>D: insert activity log and financial events
  S->>D: check balance invariant
  S->>D: COMMIT
  S-->>H: payment profile DTO
  H-->>U: AppResult<PaymentProfile>
```

Guarantees:

- One payment produces one receipt number and one frozen receipt snapshot; a snapshot failure rolls back the payment, allocations, and sequence advance together.
- Allocations never exceed outstanding balances or the payment amount.
- Amount above the customer's total outstanding is rejected.
- Payment date cannot be in the future and cannot precede the debt date.
- The invariant check runs before commit.

### 8.2 Adjust debt

1. Validate session, debt existence, type, amount, reason, business date.
2. Reject `decrease` when the resulting balance would fall below the amount already paid.
3. Reject any adjustment on a cancelled debt.
4. In one transaction: insert the adjustment with previous and new balances, update the debt balance and status, insert the activity log and financial event.
5. Reject the transaction if audit or event writes fail.
6. Commit and return the updated debt.

### 8.3 Reverse payment

1. Validate session, payment existence, current status (`valid` only), reason, business date.
2. In one transaction: set the payment to `reversed`, restore every allocated debt balance, recalculate debt statuses, insert the reversal record, insert `payment_reversed` financial events, write the activity log.
3. The original payment, allocations, and receipt number remain stored. The receipt displays as REVERSED.
4. A second reversal is rejected.

### 8.4 Import

1. `import_inspect(path, sheet?)` validates the session, extension (`.csv`, `.xlsx`, `.xls`), 10 MiB size, and 20,000-row cap; it reads the file once, computes SHA-256, detects CSV delimiters/BOM, lists Excel sheets, and returns headers and sample rows. An already-imported SHA-256 is reported before mapping.
2. `import_preview(request)` applies the explicit column mapping and method: Method A opening balances or Method B known history (one sheet, optional debt-key grouping, ordered payments). It builds records, validates every row, computes normalized row hashes, and matches customers. Preview is stateless; no staging table or partial rows are written. Blank-only files and CSV rows whose field count differs from the header are rejected; a missing opening date is a row error.
3. Any invalid row blocks the whole file. `import_save_error_report` re-reads the file with the same request and fingerprint and writes a CSV with the row-level problems.
4. Likely duplicates and same-name matches are warnings, not auto-links. An exact unique phone may suggest a customer; ambiguous matches and same-name-only rows require an explicit per-row choice or acknowledgement. Archived customers cannot be linked.
5. `import_commit` reads the file once, verifies SHA-256 against the preview plus a fingerprint of sheet/method/mapping/date settings, and re-validates and re-checks file-level and row-level duplicates from that same parse inside one transaction. The transaction writes the import batch, imported rows, customers, guarantors, debts, imported payments and allocations, financial events, and one audit entry. Any failure rolls everything back.
6. Imported payments copy historical dates, amounts, and methods exactly; unknown values stay null and are never invented. They receive no receipt numbers and are excluded from "Collected today".
7. Re-import of the same file bytes (including a rename) is blocked by the unique `file_sha256`; a normalized row hash blocks the same row in a different file. `import_list` and `import_get` return batches and row references for history.
8. File reading, parsing, validation, and error-report rendering run in blocking tasks so the async command runtime stays responsive.

### 8.5 Print or reprint a receipt

1. `receipt_get(payment_id)` reads the frozen snapshot, ordered allocations, append-only reversal, and print history in one read transaction. A missing snapshot is `NotFound`.
2. The frontend builds one document model from the frozen data and renders the selected A4 or 80mm PDF with jsPDF.
3. `receipt_print(payment_id, format, expected_copy, expected_reversed, pdf_base64)` validates the PDF magic and size, re-checks the payment status and frozen company name, writes the file under `data_dir/receipts/{receipt_number}-{format}-{print_id}.pdf`, and inserts the print row with the computed ORIGINAL/COPY flag.
4. A stale COPY or reversal expectation is a `Conflict`; no print row is written and the just-written file is deleted. The partial unique index prevents a second original.
5. After commit, the Rust command opens the saved PDF with the existing opener plugin. If opening fails, the print remains recorded and the command returns `opened = false` with the saved path.
6. Printing is not a financial event and creates no audit row. Reverse a payment to mark future renderings REVERSED; previously generated PDF files are not revoked.

### 8.6 Dashboard summary

1. `dashboard_summary` requires an unlocked session and runs its aggregates in one read transaction against the local business date.
2. Total outstanding sums outstanding balances of non-cancelled debts; customer counts, owing counts, and unpaid/partial/paid/overdue counts use the same balance and status definitions as the list screens.
3. "Collected today" sums valid payments whose payment date is today and whose source is not imported. "New debt today" counts debts dated today and excludes imported debts. All other metrics include imported records.
4. Recent payments and recent activity are bounded lists with backend-formatted labels. Every money value is returned as integer cents; the frontend only formats it.

### 8.7 Reports and exports

1. `report_get(kind, from, to, customer_id)` validates the unlocked session and date range, then dispatches to a backend report builder. Kinds are `outstanding`, `collections`, `payment_methods`, `overdue`, `partial`, `paid`, `import_batches`, and `statement`.
2. Each result carries column metadata, row cells (text, optional money cents, optional in-app link), and a totals row. The statement adds opening and closing balances and replays financial events chronologically; when unbounded, closing equals the customer's current outstanding.
3. Reports are unpaginated so the screen and every export render the same complete row set. Imported records appear on their original business dates and are labelled by method or batch; dashboard "today" exclusions never remove them from reports.
4. `report_export_csv` and `report_export_excel` re-run the same backend query and write the chosen path. CSV mirrors the on-screen layout with a UTF-8 BOM; Excel writes numeric money cells and a sanitized 31-character sheet name.
5. `report_save_pdf` requires an unlocked session, receives a jsPDF document rendered by the frontend from the same report payload, validates the `%PDF-` magic and 10 MiB limit, and writes the chosen path. The frontend never computes totals.

## 9. Transactions and Concurrency

SQLite configuration:

| Pragma | Value | Reason |
| --- | --- | --- |
| `journal_mode` | `WAL` | Readers do not block the writer |
| `foreign_keys` | `ON` | Referential integrity |
| `busy_timeout` | `5000` | Short contention tolerance |
| `synchronous` | `FULL` | Durability of committed financial data |

- Financial writes acquire a single application-level async write lock and open `BEGIN IMMEDIATE`. Two payment operations can never interleave.
- The balance invariant query must return zero rows inside every financial transaction.
- Audit and financial event insertion failure aborts the transaction.
- Report and list queries are read-only and may run concurrently on the pool.
- Long work (imports, backup, large exports) runs off the UI thread and reports progress; the UI remains responsive.
- The database is closed cleanly on exit; WAL is checkpointed by SQLite normally.

## 10. Security Boundaries

- No SQL and no direct database access from JavaScript.
- Minimal Tauri command surface; each command validates its own input.
- Minimal plugin permissions: file dialogs for choosing a backup folder and a logo, and opening generated PDFs with the system handler. No shell execution, no arbitrary filesystem plugin.
- Credentials are hashed with Argon2id. Plaintext passwords and recovery codes are never stored or logged.
- Backup encryption uses AES-256-GCM with a random nonce and a master key protected by DPAPI locally and wrapped by a backup passphrase for portability.
- The login password is never reused as a backup encryption key.
- No passwords, recovery codes, or encryption keys appear in audit logs, error messages, or diagnostics.
- CSP is configured for local content only; no remote scripts or telemetry.

See [SECURITY.md](SECURITY.md) and [BACKUP_AND_RESTORE.md](BACKUP_AND_RESTORE.md).

## 11. Performance

- Indexed lookups for customer, debt, payment, and date queries (see [DATABASE_SCHEMA.md](DATABASE_SCHEMA.md)).
- Server-side pagination for all entity lists; default page size 50. Reports are intentionally unpaginated because the screen, CSV, Excel, and PDF must show the same complete result set on a local desktop database.
- Dashboard and reports use aggregate SQL, not loading all rows into the frontend.
- Debounced search on customer and debt lists.
- Receipt and statement data loaded on demand.
- No business query blocks the UI thread.
- Performance work never weakens the invariant or the transaction rules.

## 12. Key Decisions

| ID | Decision |
| --- | --- |
| D1 | Receipt numbers use `RCPT-{YYYY}-{NNNNNN}`, are yearly, gap-free, never reused. The sequence is advanced inside the payment transaction. |
| D2 | Credentials are included in encrypted backups. Restore warns that the password and recovery code may revert; the administrator may set a new password after restore. |
| D3 | An automatic backup runs on first unlock when at least 24 hours have passed. The newest 30 verified automatic backups are retained. Manual backups are never deleted automatically. The last verified backup is never deleted. |
| D4 | Password minimum is 10 characters with no forced character classes. Hashing uses Argon2id. |
| D5 | Any invalid import row blocks the whole file. The user receives a downloadable error report. |
| D6 | Re-import is blocked by file SHA-256 and by a normalized per-row hash, globally, even after renaming. Likely duplicate customers require confirmation. |
| D7 | Payment method `other` requires a non-empty reference. |
| D8 | A customer with an outstanding balance cannot be archived. Guarantors may be archived at any time. |
| D9 | PDFs are generated with jsPDF at A4 and 80mm. Printing hands the saved PDF to the default system handler from Rust. 58mm is deferred until a driver is verified. Real-printer sign-off is required. |
| D10 | "Today" is the Rust local business date. "New debt today" means `source_type = 'new'` and `recorded_business_date = today`. |
| D11 | Statements show full history by default, with an optional date range: opening balance, rows, running balance, closing balance. |
| D12 | Company logos are versioned PNG/JPEG rows in SQLite, deduplicated by SHA-256 and capped at 2 MiB each, so backups include them and historical receipts keep the logo version used at payment time. |
| D13 | Import customer matching is explicit per row when ambiguous. An exact normalized phone may auto-match. Customers are never merged by name alone. |
| D14 | The administrator display name is configurable (default `Administrator`) and is snapshotted onto receipts and audit entries. |
| D15 | The recovery code is single-use. A new code is issued after a successful recovery reset. |

## 13. Related Documents

- [DATABASE_SCHEMA.md](DATABASE_SCHEMA.md) — tables, constraints, triggers, invariant.
- [DATABASE_MIGRATIONS.md](DATABASE_MIGRATIONS.md) — migration rules and versioning.
- [FINANCIAL_LOGIC.md](FINANCIAL_LOGIC.md) — formulas, allocation, reversal, receipts, test vectors.
- [SECURITY.md](SECURITY.md) — authentication, recovery, session, encryption, logging.
- [BACKUP_AND_RESTORE.md](BACKUP_AND_RESTORE.md) — backup format, verification, restore.
- [TESTING.md](TESTING.md) — mandatory tests and release checks.
- [IMPLEMENTATION_PLAN.md](IMPLEMENTATION_PLAN.md) — milestone sequence.
