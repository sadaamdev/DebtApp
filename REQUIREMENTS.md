# Requirements

Source: `Debt.md` sections 2-19. This document defines what the application must do; business rules live in BUSINESS_RULES.md.

## Functional requirements

### FR-1 Authentication and session
- First-run setup creates the single administrator password and generates a one-time recovery code.
- Login with password; password visibility toggle on the login screen.
- Inactivity lock returns to login without closing the app.
- Password change requires the current password.
- Recovery workflow uses the recovery code; a successful reset invalidates the code and issues a new one.
- Failed attempts are rate-limited and recorded in the audit log.

### FR-2 Dashboard
- Total outstanding across active customers.
- Collected today.
- New debt recorded today (imports excluded).
- Customer counts and customers owing.
- Unpaid, partially paid and overdue debt counts.
- Recent payments and recent activity.
- Every figure comes from backend queries, not frontend arithmetic.

### FR-3 Customers
- List, search, filter, add, edit, archive.
- Duplicate-name warning on create/edit (names are not unique).
- A customer with an outstanding balance cannot be archived.
- Customer profile shows details, total debt recorded, total paid and outstanding balance.

### FR-4 Guarantors
- Maintain guarantor records (name, phone, address, notes).
- Attach zero or more guarantors to a debt; remove links without deleting history.
- A guarantor is never automatically liable for a debt.

### FR-5 Debts
- Record original amount, debt date, optional due date, description, notes and guarantors.
- List and filter by status and due date; debt detail shows history.
- Correct the original amount only when the debt has no allocations ever (including reversed ones).
- Cancel only when the debt has no active allocations.
- No due date means the debt is never overdue.

### FR-6 Payments
- Record customer payment with date, amount, method, reference (required for "Other") and allocation.
- Allocate to one or more debts, oldest first by default, with editable amounts.
- Reject allocation above outstanding balance, above customer total, future dates and dates before the debt date.
- Idempotent submission via a unique request ID.
- Whole payment only; partial deletion is not supported.

### FR-7 Adjustments
- Increase or decrease a debt with a required reason.
- Record previous balance and new balance.
- Never reduce below the amount already paid.
- Never edit or delete an adjustment; correct by another adjustment.

### FR-8 Reversals
- Reverse a whole payment once with a required reason.
- Restore affected debt balances and mark the receipt REVERSED.
- Double reversal is rejected.

### FR-9 Receipts and printing
- One receipt per payment, numbered uniquely and never reused.
- Formats: A4 PDF, 80mm thermal PDF, optional 58mm.
- Reprint keeps the receipt number and is marked COPY; it creates no payment.
- Stored receipt values are fixed at payment time so reprints never change.
- Print through installed Windows printer drivers; verify on the company's real printer.

### FR-10 Paper-ledger import
- Import CSV or Excel:
  - Method A: opening outstanding balances.
  - Method B: known historical transactions.
- Workflow: file selection, validation, column mapping, preview, missing-field/duplicate/invalid detection, customer matching, error report, confirmation, single-transaction execution, summary.
- Never silently discard rows. Invalid rows block the whole file.
- Record each import batch with file fingerprint and row references.
- Block re-import of the same file or row (including after rename).
- Never invent dates, payments, original amounts or guarantor details.
- Imported historical payments create no receipts and are not counted as collected today.

### FR-11 Reports
- Outstanding balances, collections, payment methods, overdue debts.
- Date-range filters; totals always reconcile with detail.
- Export to Excel; report filters and totals mirrored in exports.
- Imported records counted on their original dates, never the import date.

### FR-12 Statements
- Customer statement: opening balance, transaction rows, running balance, closing balance.
- Full history by default with an optional date range.

### FR-13 Backup and restore
- Manual and scheduled encrypted backups (`*.hdbbackup`).
- Verify every backup (read-back, decryption, SQLite `integrity_check`).
- Restore validates, decrypts, checks compatibility, backs up the current database, confirms, restores and verifies.
- Never overwrite the live database with an invalid backup.
- Restoring may revert the password and recovery code; warn the administrator.

### FR-14 Settings
- Company name, address, phone and logo (PNG/JPG up to 2 MB, copied into app data).
- Administrator display name (default "Administrator") used on receipts and logs.
- Backup schedule; recovery code rotation.

### FR-15 Audit and activity log
- Immutable activity log for login, setup, customer/debt/payment/adjustment/reversal, import, backup, restore, settings and security events.
- Viewable and filterable by the administrator.

## Non-functional requirements

- Offline by default; no core feature requires internet.
- Fast startup; paginated and indexed queries; no UI-blocking database work.
- Safe shutdown and no silent data loss; unexpected closure handled gracefully.
- Clear, actionable error messages.
- Consistent design system and typography per §13; usable at 1366x768 and 1920x1080.
- Secure local storage: Argon2id password hashing, encrypted backup, minimal Tauri capabilities.
- Maintainable layered architecture with typed IPC contracts.

## Out of scope

Multi-user accounts and roles, multi-currency, tax, discounts, POS/inventory/payroll/accounting, automatic customer merging, advance payments/credits, cloud sync (Google Drive backup is an optional future feature only).
