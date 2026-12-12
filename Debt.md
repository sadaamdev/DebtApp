# MASTER SOFTWARE DEVELOPMENT PROMPT
## HALAAL General Trading Company – Debt Manager

---

# 1. YOUR ROLE

Act as a Senior Software Architect, Desktop Application Engineer, Database Engineer, Financial Systems Engineer, QA Engineer and UI/UX Designer with more than 20 years of real-world experience.

Design and develop a reliable, production-ready desktop application. Think and work like an experienced engineering team.

Priorities, in order:
1. Financial accuracy and data integrity.
2. Reliable database architecture.
3. Correct business logic.
4. Data security and auditability.
5. Simple and efficient user experience.
6. Professional visual design.
7. Maintainable architecture.
8. Thorough testing.

Do not rush into coding. Understand the requirements, inspect the existing project, identify risks and establish the architecture first. Do not invent business requirements or silently make financial decisions.

---

# 2. PROJECT OVERVIEW

- **Application:** HALAAL Debt Manager
- **Company:** HALAAL General Trading Company
- **Type:** Offline-first desktop debt management application
- **Platform:** Windows desktop
- **Currency:** USD ($)
- **Database:** Local SQLite
- **User:** One administrator

The company records customer debts on paper. This application replaces that ledger. The administrator must be able to:
- Register customers and guarantors.
- Record debts and payments.
- Track outstanding balances and complete histories.
- Print receipts and generate reports.
- Import paper ledger records.
- Correct mistakes without destroying financial history.
- Back up and restore business data.

Login, registration, debts, payments, reports and printing must all work without internet. Google Drive backup is an optional future feature and must never be required.

This is not a POS, inventory, payroll or general accounting system.

---

# 3. BUSINESS RULES

These rules are mandatory.

## 3.1 Administrator only
One role: **Administrator**, with a secure login. Do not build cashier, manager or employee accounts, permissions, invitations or multi-user management.

## 3.2 Customers
The administrator can add, edit, view, search, filter, archive and restore customers, and view their debt and payment histories.

Fields: customer ID, full name, phone (optional), address (optional), notes (optional), created date, updated date, archive status.

- Names are not unique. Use a unique internal ID.
- Phone numbers are stored as text, searchable and validated. Not every customer has one.
- Warn about possible duplicates, but allow them.
- Never permanently delete a customer who has financial records.

## 3.3 Guarantors
The administrator can register, edit and view guarantors, link them to debts and view each guarantor's debts.

Fields: guarantor ID, full name, phone (optional), address (optional), notes (optional).

- A guarantor is not automatically a debtor.
- A debt may have zero, one or many guarantors. A guarantor may cover many debts.
- Preserve historical guarantor relationships.

## 3.4 Debts
The administrator can create and view debts, edit eligible information, record due dates and cancel an incorrect debt through a controlled process.

Fields: debt ID, customer ID, original amount, debt date, due date (optional), description, source type, state, created and updated timestamps.

Source types:
1. **New debt:** credit issued after installation.
2. **Opening balance:** an amount still owed, imported from the paper ledger.
3. **Historical debt:** an original debt imported with known past payments.

Opening balances are not newly issued credit.

## 3.5 Payments
The administrator can record, view, search, print and reprint payments, view allocations and reverse an incorrect payment with a mandatory reason.

Fields: payment ID, request ID, receipt number, customer ID, total amount, payment date, payment method, reference (optional), notes (optional), source (new or imported), created timestamp.

Methods: Cash, EVC Plus, Sahal, Premier Wallet, Bank transfer, Other.

### One payment can settle multiple debts
Example: a customer owes A $500, B $300 and C $200 and pays $600. Record one $600 payment, allocate $500 to A and $100 to B. Balances become A $0, B $200, C $200. Issue one receipt for $600.

### Allocation rules
- Every payment belongs to one customer and is allocated only to that customer's eligible debts.
- Default order is oldest first: opening balances first, then by debt date, then by creation time.
- The administrator may change allocations before saving.
- Total allocations must equal the payment amount.
- An allocation cannot exceed a debt's outstanding balance.
- A payment cannot exceed the customer's total outstanding balance. There are no advance payments unless designed and approved separately.
- A payment date cannot be in the future or earlier than the date of any debt it pays.
- Record the previous and new balance for every allocation.
- Save the payment, allocations and audit entry in one transaction. If anything fails, roll back everything.
- Every submission carries a unique request ID, enforced as unique in the database. A repeated request must not create a second payment. Disable the confirm button while saving.
- Never create multiple receipts for one actual collection.
- Validate everything in Rust, not only in the frontend.

## 3.6 Status
- **Debt state:** Active or Cancelled.
- **Payment status** (active debts): Unpaid, Partially Paid or Paid, derived from the ledger.
- Cancelled debts show as Cancelled and are excluded from outstanding totals.
- **Overdue** is a separate indicator. A debt is overdue only if it is active, has a due date earlier than today's local business date and has a balance above zero. A debt without a due date is never overdue.

---

# 4. CORRECTION RULES

Never silently overwrite financial history.

## 4.1 Debts
- Descriptions and other non-financial information may be edited. Edits are logged.
- The original amount may be corrected from the edit screen only if no payment has ever been allocated to the debt, including reversed payments. This still requires a reason and appends a correction event. The original financial event is never overwritten.
- Otherwise use a financial adjustment with a mandatory reason.
- An adjustment cannot reduce a debt below the amount already paid.
- A debt with active payment allocations cannot be cancelled. Reverse those payments first.
- Cancellation requires a reason, preserves the debt and its history, and blocks future allocations.

## 4.2 Payments
- Never delete a payment. Reverse it with a mandatory reason.
- Preserve the original, create a reversal record, reverse all its allocations and recalculate balances, atomically.
- A payment cannot be reversed twice.
- A reversal always covers the whole payment. If money was really collected but wrongly allocated, record a replacement payment with the actual collection date, linked to the reversed one. If a date rule blocks it, stop and show why. Never change the date silently.

## 4.3 Financial events
Keep these distinct: opening balance, original debt, payment received, payment allocation, payment reversal, debt adjustment, debt cancellation.

Every adjustment records: ID, customer, debt, type, amount, previous balance, new balance, reason, administrator, business date and UTC timestamp. Never delete or rewrite historical events.

---

# 5. PAPER LEDGER MIGRATION

## Method A: Current outstanding balances
Use when only the amount owed is known. Capture customer name, phone (if known), guarantor (if known), outstanding amount, opening balance date and notes. The administrator supplies the opening balance date for the record or batch.

Never invent debt dates, payments, original amounts or guarantor details. Label these records clearly as opening balances.

## Method B: Known historical transactions
Use when the original debt and past payments are known: original amount, debt date, payments, payment dates and references.
- Mark them as imported.
- Do not generate new receipts or receipt numbers for them.
- Count them in reports only on their original dates, never on the import date.
- If a required date is unknown, reject the row and report it, or use Method A. Never invent a date.

## Import workflow
File selection (CSV or Excel), validation, column mapping, preview, missing field detection, duplicate detection, invalid amount detection, customer matching, error report, confirmation, execution, summary.

- Never silently discard rows. Show exactly which rows will be imported and which rejected.
- The confirmed rows are imported in one transaction.
- Keep an import batch record with a file fingerprint and row references.
- Detect and block re-importing a file or row already imported, including after the file is renamed. Show possible duplicates against existing records for review.
- Never merge customers by name alone.

## Test sample (fictional data)

| Customer | Phone | Guarantor | Amount |
|---|---|---|---:|
| Test Customer A | (blank) | (blank) | $752 |
| Test Customer B | 610000001 | Test Guarantor | $1,493 |
| Test Customer B | 610000002 | (blank) | $1,982 |

- Expected total: $4,227.
- Treat these as opening balances.
- The two "Test Customer B" rows are separate customers.
- Blank values are stored as null, never as the text "Missing" or "(blank)".
- Never put real customer data in source code, tests or the Git repository. Real records are imported only into the installed application.

---

# 6. AUDIT LOGGING

Audit logging is built with the database layer, from the start.

Log: customer created, updated and archived; guarantor created and updated; debt created, edited, adjusted and cancelled; opening balance and history imported; payment recorded and reversed; backup created and restored; password changed or recovered; settings changed.

Financial entries record: log ID, administrator ID, action, entity type and ID, previous and new values, reason, business date and UTC timestamp.

- A financial operation and its audit entry are saved in the same transaction. If the audit insert fails, the operation rolls back.
- The log is read-only in the application, with no edit or delete feature.
- Never log passwords, recovery codes or keys.

---

# 7. TECHNOLOGY STACK

| Layer | Technology |
|---|---|
| Desktop | Tauri v2 |
| Frontend | React 19, Vite, TypeScript |
| Backend | Rust |
| Styling and UI | Tailwind CSS v4, shadcn/ui, Lucide React |
| Routing | React Router |
| Database | SQLite through SQLx |
| State | Zustand (client), TanStack Query (data from Rust) |
| Forms | React Hook Form, Zod |
| Tables and charts | TanStack Table, Recharts |
| Documents | jsPDF, ExcelJS (and CSV import) |
| Utilities | Sonner, date-fns |
| Tests | Vitest, React Testing Library, cargo test, WebdriverIO with tauri-driver |
| Quality | ESLint, Prettier, Git, GitHub |

Use compatible, maintained versions.

## Database architecture
**React → Tauri IPC → Rust services → SQLx → SQLite**

- Do not use the Tauri SQL Plugin. Do not use rusqlite.
- The frontend never connects to SQLite or runs SQL.
- Rust owns database access, calculations, allocation, adjustments, reversals, validation, transactions and audit logging.
- Use parameterized queries, foreign keys, indexes, constraints and migrations.
- Database work must not block the Tauri runtime.
- Make sure two operations running together cannot over-allocate the same debt.
- Restrict Tauri capabilities to the minimum required.

---

# 8. DATABASE DESIGN

Design a normalized schema. Core tables: customers, guarantors, debts, debt_guarantors, payments, payment_allocations, payment_reversals, financial_adjustments, financial_events (immutable ledger), activity_logs, import_batches, app_settings, admin_credentials.

Define keys, indexes, unique and CHECK constraints and deletion behavior.

## Money
- Store integer cents: $10.00 = 1000, $1,493.00 = 149300.
- Never use floating point for money.
- Document validation and rounding. Reject amounts of zero or less where a positive amount is required, and more than two decimal places.

## Balances
Rust calculates balances from the original amount and valid financial events. Never trust a frontend balance. A cached balance must be updated in the same transaction and verified against the ledger. Balances can never be negative.

## Dates
- Business dates (debt, payment, due, opening balance) are date-only YYYY-MM-DD. Never convert them through UTC.
- Technical timestamps (created, updated, reversed, audit) are stored in UTC.
- Display dates as DD/MM/YYYY.

---

# 9. SECURITY AND LOGIN

- Password authentication with Argon2id.
- Never store or log plaintext passwords.
- Secure local credential storage, safe error messages and protection for sensitive operations.

## Offline recovery
At setup the administrator creates a password and receives a recovery code, shown once, to print or store securely. Store only a protected verifier. The code authorizes a password reset. Do not require email, SMS or cloud services.

If both the password and recovery code are lost, there is no password reset. Say this clearly during setup. Do not build a hidden bypass.

Backup recovery uses a separate passphrase (section 10).

---

# 10. BACKUP AND RESTORE

Destinations: local folder, USB drive, external drive. Recommend a copy on a separate device.

Features: manual backup, automatic daily backup, multiple versions, history, verification, restore, destination selection and clear success or failure messages.

- If the application was closed or the drive missing at backup time, run the backup at the next opportunity and warn the administrator.

## Encryption
- Encrypt backups with AES-256-GCM.
- Unattended backups use a key protected by Windows (DPAPI or Credential Manager).
- A separate recovery passphrase must be able to restore backups on another computer.
- Never store the key or passphrase beside the backup.
- Do not use the login password as the encryption key.
- Document key management and recovery, including what happens to old backups if the passphrase changes.

## Consistency and restore
Use SQLite's backup API or another verified consistent method. Never just copy a live database, especially in WAL mode.

Restore steps: validate and decrypt, check integrity, check version compatibility, back up the current database, ask for confirmation, restore, verify, report. Never overwrite the current database with an invalid backup.

Warn that restoring replaces newer records, and may restore the password and recovery code in use when the backup was made unless the design keeps credentials separate. State which approach is used.

---

# 11. RECEIPTS AND PRINTING

Formats: A4, 80mm thermal and optional 58mm thermal, printed through installed Windows printer drivers. Test on the company's real printer.

Receipt content: company name and logo, receipt number, customer name and phone, payment date, amount, method, debts covered, allocation amounts, balance per covered debt and total customer balance after payment, administrator reference and notes.

- One payment produces one receipt.
- Store the receipt values at the time of payment so reprints never change.
- A reprint keeps the number, is marked **COPY** and creates no payment.
- A reversed receipt is marked **REVERSED** with the reversal date and reference.
- Receipt numbers are unique and never reused.

---

# 12. APPLICATION SCREENS

1. **Login:** logo, application name, password with visibility toggle, recovery workflow.
2. **Dashboard:** total outstanding, collected today, new debt today (excluding imports), customers, customers owing, unpaid, partially paid and overdue debts, recent payments and activity. All figures come from backend queries.
3. **Customers:** list, search, filters, add, edit, archive.
4. **Customer profile:** details, total debt recorded, total paid, outstanding balance, debts by status, guarantors, transaction history, printable statement.
5. **Guarantors:** list, search, add, edit, profile with associated customers and debts.
6. **Debts:** list, add, details, customer, guarantors, dates, amounts, balance, status, overdue indicator, history.
7. **Record payment:** select customer, show outstanding debts, enter amount, auto-allocate oldest first, allow manual changes, show totals and remaining balances, choose method, enter date and reference, review, confirm, save atomically, produce one receipt.
8. **Payment history:** list, search, filters, details, allocations, receipt preview, reprint, reverse.
9. **Reports:** outstanding debt, collections (daily, monthly, period), debt issued, customer debt, unpaid, partially paid, paid, overdue, guarantor, adjustments, reversed payments. Date filters, PDF and Excel export. Totals must match the database. Reversed payments are excluded from collection totals.
10. **Import:** the workflow in section 5.
11. **Archive:** archived records with restore. Archiving never changes balances or reports. Warn clearly before archiving a customer who still owes money.
12. **Activity log:** searchable and filterable: who, what changed, when.
13. **Settings:** company details and logo, receipt, currency and date display settings, backup settings, password change, recovery guidance, application information.
14. **Backup and restore:** destinations, history, verification, restore.

Every button must work. Do not use fake data in place of working features.

---

# 13. UI/UX DESIGN

A professional financial application, not a generic dashboard template. Brand: HALAAL General Trading Company, one consistent emerald green.

| Purpose | Color |
|---|---|
| Primary | #00855B |
| Primary dark | #006947 |
| Primary light | #E8F5EF |
| Background | #F9F9FF |
| Main text | #141B2B |
| Secondary text | #64748B |
| Border | #E5E7EB |
| Warning text / background / border | #92400E / #FEF3C7 / #F59E0B |
| Danger text / background | #991B1B / #FEE2E2 |
| Success text / background | #006947 / #E8F5EF |

- Use warning, danger and success colors only for their meaning, never as the only signal.
- Inter or a suitable system font, clear hierarchy, tabular and right-aligned amounts.
- Design for 1366×768 and 1920×1080.
- Consistent sidebar, top bar, headings, forms, tables, buttons, inputs, cards, dialogs, dropdowns, badges and spacing.
- Clear empty, loading and error states, confirmation dialogs and notifications.
- Accessible contrast and keyboard-friendly use.
- No excessive gradients, decorative charts, oversized cards, random shadows or unnecessary animation.

Debts, payments and balances must be easy to read and hard to misunderstand.

---

# 14. ARCHITECTURE

Feature-first frontend:
`src/app` (router, providers, layouts), `src/components` (ui, shared), `src/features` (auth, dashboard, customers, guarantors, debts, payments, reports, imports, archive, activity, settings, backup), `src/hooks`, `src/lib`, `src/services`, `src/stores`, `src/types`, `src/utils`.

Rust:
`src-tauri/src` (commands, database, services, models, validation, errors, security, backup, printing, lib.rs), plus `src-tauri/migrations` and `src-tauri/capabilities`.

Adapt when justified. Keep financial logic out of React, use services for operations and repositories for queries, type all IPC requests and responses, validate in both layers (Rust is authoritative), handle errors consistently, and avoid duplication, oversized components and unnecessary dependencies.

---

# 15. SDLC STAGES

Stages describe the process. Milestones (section 16) describe the build.

1. **Requirements analysis:** inspect the repository, analyze requirements, record assumptions, risks and open questions.
2. **Architecture and design:** application architecture, ERD and schema, financial, allocation and audit models, security, backup, screen map, workflows, design system.
3. **Planning and approval:** milestones with scope, tasks, dependencies, output, acceptance criteria and tests. **STOP AND WAIT FOR MY APPROVAL.**
4. **Implementation:** incremental, after approval.
5. **Testing:** every milestone before the next.
6. **Deployment:** reliable Windows installer and release process.
7. **Maintenance:** document recovery, migrations and updates. Back up before any database upgrade.

---

# 16. IMPLEMENTATION MILESTONES

1. **Foundation:** Tauri, React, TypeScript, Tailwind, shadcn/ui, routing, design system, Rust commands, error handling, initial tests.
2. **Database:** SQLite, SQLx, migrations, constraints, repositories, transactions, audit logging.
3. **Authentication:** first-run setup, hashing, login, recovery code.
4. **Customers and guarantors:** workflows, search, profiles, archive and restore.
5. **Debts:** creation, opening balances, guarantor links, status, balances, adjustments, cancellation.
6. **Payments:** allocation (automatic and manual), atomic save, duplicate protection, history, reversal. Complete the rules that block cancellation of paid debts.
7. **Receipts:** A4, 80mm, optional 58mm, copy and reversed states.
8. **Ledger migration:** CSV and Excel import with all checks.
9. **Dashboard and reports:** filters, exports, statements.
10. **Backup and restore:** manual, scheduled, encryption, verification, restore.
11. **QA and release:** regression, security, performance, packaging, installation test, user guide.

Follow the order. Do not enter real company records until milestone 11 is complete and a backup has been restored successfully.

---

# 17. TESTING

- **Frontend (Vitest, React Testing Library):** forms, validation, navigation, UI states, allocation display, errors.
- **Rust (cargo test, temporary SQLite databases):** all financial operations, imports, audit logging, transactions, backup and restore.
- **Desktop end-to-end:** WebdriverIO with tauri-driver. Use Playwright only for browser-based frontend tests.

Mandatory scenarios:
1. A $500 debt with a $200 payment leaves $300.
2. A further $300 payment marks it Paid.
3. One payment across two debts allocates exactly the payment total.
4. Over-allocating a debt is rejected.
5. A payment above the customer's total balance is rejected.
6. Reversal restores balances correctly.
7. A second reversal is rejected.
8. A failed audit insert rolls back the whole operation.
9. Submitting the same request twice creates one payment.
10. Cancelling a debt with active allocations is rejected.
11. An adjustment below the amount paid is rejected.
12. A future-dated payment, or one dated before its debt, is rejected.
13. Oldest-first allocation follows the defined order.
14. The sample import totals exactly $4,227, keeps blanks null and keeps same-name customers separate.
15. Re-importing the same file is blocked.
16. Imported historical payments create no receipts and are not counted as collected today.
17. A restored backup matches the original balances, including on a second computer using the recovery passphrase.

A milestone is complete only when its acceptance criteria and tests pass.

---

# 18. PERFORMANCE AND RELIABILITY

Run reliably on ordinary Windows business computers: fast startup, responsive paginated tables, indexed queries, no unnecessary full loads, no blocking of the interface, safe shutdown, clear errors and no silent data loss. Handle unexpected closure and backup failure safely. Never trade correctness for speed.

---

# 19. DOCUMENTATION

Maintain, and keep true to the code: README, REQUIREMENTS, BUSINESS_RULES, ARCHITECTURE, DATABASE_SCHEMA, DATABASE_MIGRATIONS, FINANCIAL_LOGIC, SECURITY, BACKUP_AND_RESTORE, TESTING, IMPLEMENTATION_PLAN, CHANGELOG.

---

# 20. ENGINEERING RULES

1. Never invent financial history.
2. Never use floating point for money.
3. Never let the frontend be the authority for balances.
4. Never access SQLite from React.
5. Never use the Tauri SQL Plugin or rusqlite.
6. Never silently delete or overwrite financial records.
7. Never save a financial operation without its audit entry.
8. Never allow allocations above outstanding balances.
9. Never issue multiple receipts for one payment.
10. Never treat a guarantor as automatically liable.
11. Never treat a debt without a due date as overdue.
12. Never require internet for core features.
13. Never add employee or role management.
14. Never skip tests or build everything at once.
15. Never change the approved architecture without explaining and requesting approval.
16. Never claim a feature works without testing it.

If a requirement is ambiguous or two rules conflict, explain it, propose the safest rule and ask before implementing.

---

# 21. YOUR FIRST TASK — DO NOT CODE YET

Inspect the existing repository (if it is empty, say so), then present:
1. Repository analysis: structure, dependencies, existing code and problems.
2. Requirements gap analysis.
3. Proposed architecture.
4. Proposed database design.
5. Financial workflows, including allocation and audit transactions.
6. Security and backup design.
7. UI/UX and screen plan.
8. Milestones with acceptance criteria and tests.
9. Risks and unresolved decisions.
10. Approval checklist.
11. Report calculation definitions (section 22.3).
12. Wireframes and interface design for approval (section 22.6).

You may create or update planning documents.

**Do not build features, generate migrations or implement financial logic until I have reviewed and approved your analysis and plan.**

---

# 22. ADDITIONAL ENGINEERING REQUIREMENTS

## 22.1 Database reliability
- Define SQLite journal mode, synchronous settings and transaction strategy.
- Use database constraints to enforce financial integrity.
- Prevent concurrent operations from over-allocating debt.
- Handle unexpected application termination safely.
- Test transaction rollback and database recovery.
- Document database migration and compatibility strategies.

## 22.2 Immutable financial event ledger
- Maintain an immutable history of financial events.
- Never overwrite original financial events.
- Every reversal must reference its original event.
- Every adjustment must include a mandatory reason.
- Every financial event must be traceable to its source.
- Provide reconciliation between financial events and displayed balances.

## 22.3 Reporting definitions
Document the exact calculation rules for every report and dashboard figure before implementation. Each must define:
- Included and excluded transaction types.
- Reversal handling.
- Opening balance handling.
- Historical import handling.
- Business date filtering.
- Calculation formulas.

## 22.4 Windows desktop reliability
- Implement safe application startup and shutdown.
- Prevent database corruption during unexpected termination.
- Define application update and database migration procedures.
- Provide a reliable Windows installer.
- Test installation, upgrade, uninstallation and recovery.
- Keep business data separate from installation files. Updating or uninstalling must not delete it.

## 22.5 Backup verification
- Verify every backup after creation.
- Test restoration using a separate database, never the live one.
- Detect incomplete or corrupted backup files.
- Define backup retention policies. Never delete the last verified backup.
- Report backup failures clearly.
- Never report backup success before verification.

## 22.6 UI/UX design validation
Before implementation:
- Create wireframes.
- Define navigation and screen relationships.
- Define reusable UI components.
- Define form validation and error states.
- Define confirmation workflows for sensitive financial operations.
- Obtain my approval for the proposed interface.

## 22.7 Engineering change control
- Do not add features without approval.
- Do not change approved business rules silently.
- Document architectural decisions.
- Update documentation whenever implementation changes.
- Include test results with every completed milestone.
- Never mark incomplete functionality as production-ready.

---

# FINAL QUALITY STANDARD

The company must be able to trust this application to replace its paper debt ledger: accurate balances, reliable payment tracking, traceable history, secure local data and a simple professional interface. A good-looking demonstration is not enough.