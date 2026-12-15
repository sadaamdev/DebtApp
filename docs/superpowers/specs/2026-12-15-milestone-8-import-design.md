# Milestone 8 — Import Design

**Date:** 2026-12-15
**Status:** Approved 2026-12-15
**Spec sources:** `IMPLEMENTATION_PLAN.md` (Milestone 8), `REQUIREMENTS.md` FR-10, `BUSINESS_RULES.md` §§Imports, `ARCHITECTURE.md` §§5.1, 8.4, D5, D6, D13, `TESTING.md` §4, §5 tests 14–16, `Debt.md` §5, §11.

## 1. Intent and Why

The business is moving a paper ledger into the application. The first import is the riskiest moment in the product's life: a wrong amount, an invented date, a merged customer, or a half-written batch silently corrupts every later balance and report. M8 must make historical onboarding explicit, reviewable, reversible by refusal, and impossible to run twice by accident.

The database already has the pieces this milestone needs:

- `import_batches` stores file name, SHA-256 (globally unique), size, method, counts, summary, and import date.
- `imported_rows` stores a source row number, a globally unique normalized row hash, and the customer/debt/payment it produced.
- `debts` has `source_type IN ('new','opening_balance','imported')` and `import_batch_id`.
- `payments` has `source_type IN ('new','imported')` and a check that imported payments have no receipt number.
- `financial_events` has `imported_debt` and `imported_payment` event types and an `import_batch` reference type.
- `activity_logs` is append-only.

What is missing is the import service, the commands, the screen, and the tests that prove the rules. **M8 needs no database migration for its core flow.** The only schema-adjacent decision is that imported payment methods must be mapped or explicitly defaulted by the administrator; the existing method check already rejects `other` without a reference.

## 2. Goals

1. Inspect a CSV, XLSX, or XLS file, show its columns and sample rows, and map columns explicitly to canonical fields.
2. Support **Method A** opening balances and **Method B** known history, including multiple historical payments per debt.
3. Validate every row: required fields, malformed names/phones/amounts/dates, unknown dates, future dates, payment-before-debt dates, over-allocation, missing payment methods, and duplicates.
4. **Any invalid row blocks the entire file.** Nothing is written. The user can save a CSV error report that names every bad row and field.
5. Block re-importing the same file by SHA-256 and the same normalized row by a global row hash, including after a rename or copy.
6. Show likely-duplicate customers and require an explicit per-row decision when a match is ambiguous. Never merge customers by name alone; same-name rows remain separate when the user says so.
7. Commit the batch, customers, guarantors, debts, payments, allocations, financial events, and audit entry in **one transaction**.
8. Record an import batch and row records with source fingerprints and a summary.
9. Imported payments generate no receipt number or receipt snapshot, and a reusable "collected on date" query excludes them.
10. Keep the canonical sample at exactly **$4,227** across 3 debts, with blanks stored as `NULL` and the two "Test Customer B" rows kept as separate customers.

## 3. Non-Goals

- Editing source rows inside the wizard. The file is the source of truth; the user fixes it and previews again.
- Fuzzy name matching, automatic customer merging, or "merge all same names" shortcuts.
- Multiple guarantors per row, guarantor phone/address columns, or guarantor deduplication across files beyond the exact-name rule in §7.7.
- ODS workbooks, encrypted workbooks, multi-file imports, or importing from a pasted table.
- Scheduled or background imports.
- Undoing a completed batch as a unit. Individual imported payments can later be reversed through the existing payment reversal flow; the batch and row records remain.
- Storing failed-import reports in the database. Failed imports write nothing; the report is regenerated on demand.
- Backup/restore changes (M10).
- Receipts for imported payments (explicitly forbidden).

## 4. Anti-Goals

M8 fails if any of these are true:

- A file with one bad row imports its good rows.
- A malformed amount is rounded, coerced, or silently dropped.
- A missing date is replaced by the import date or any other date.
- Two "Test Customer B" rows are merged because their names match.
- A blank cell becomes `""`, `"Missing"`, or `"(blank)"` in the database.
- The same file or row can be imported twice, including after a rename.
- A receipt number is generated for an imported payment.
- A failed commit leaves a batch, customer, debt, payment, allocation, event, or audit row behind.
- The commit writes rows the preview did not show, because the frontend sent an arbitrary row payload.
- The import reads the file once and commits something different after the file changes on disk.

## 5. Constraints

- Offline Windows desktop app: Tauri v2, Rust services, SQLite/SQLx, React 19, TanStack Query.
- CSV parsing uses the `csv` crate. Excel parsing uses `calamine` in Rust, matching `ARCHITECTURE.md` §2 and §5.1.
- File selection and report saving use `tauri-plugin-dialog` (new dependency). The existing `tauri-plugin-opener` can open the saved report.
- All commands require an unlocked session (`auth::require_session`).
- Writes go through `Database::write_session`, which uses `BEGIN IMMEDIATE`, the single write gate, and the balance invariant check before commit.
- Business dates are canonical `YYYY-MM-DD`; timestamps are ISO-8601 UTC strings. Money is integer cents. Currency is dollars, as in the canonical sample.
- Limits: 10 MiB file, 20,000 data rows, 100 columns, 2,000-character notes, 200-character names, `MAX_DEBT_CENTS` (10,000,000,000 cents) amounts.
- This milestone must not put real customer data in source, tests, fixtures, or Git.

## 6. Approaches Considered

### 6.1 Preview → commit protocol

1. **Stateless re-validation (chosen).** Preview parses and validates the file and returns a full report. Commit receives the same mapping and decisions, re-reads the file, verifies the SHA-256 is unchanged, re-runs the full validation, and only then writes in one transaction. The file is the only source of truth. There is no staging state to expire, no second copy of customer data, and nothing the frontend can alter between preview and write.
2. **Staged preview table.** Preview writes normalized rows to a staging table; commit consumes the token. Faster second pass and editable rows, but adds schema, cleanup, stale-preview handling, and a duplicate store of sensitive data. The commit would still have to revalidate against customers and duplicates. Rejected.
3. **Frontend-held rows.** Rust returns normalized rows; React sends confirmed rows to commit. Enables editing, but the commit would still need full revalidation to be safe, the IPC payload grows with the file, and the perceived authority shifts to the webview. Rejected.

### 6.2 Method B file shape

1. **Single sheet with an optional debt key (chosen).** One row can describe a debt, a payment, or a debt with an inline payment. Rows sharing a debt key form one debt with multiple payments. CSV and Excel use the same model, one mapping UI covers both, and the simple case (one debt per row, no payments) needs no key.
2. **Two sheets (Debts, Payments).** Clear for Excel, but CSV would need two files or a row-type column, two mappings, and cross-file staging. Rejected for M8.
3. **One debt per row with at most one inline payment.** Simplest, but the requirement says "payments, payment dates and references" and a paper ledger can have several payments per debt. It would force users to split or omit history. Rejected.

### 6.3 Customer matching

1. **Exact phone suggestion + explicit decision (chosen).** An exact normalized phone may auto-suggest one active customer. Name-only matches are warnings, not links. Ambiguous matches require a per-row choice. Same-name rows can stay separate. This satisfies D6 and D13 without ever merging by name.
2. **Automatic name merge.** Rejected: forbidden by the specifications and dangerous for common names.
3. **Manual choice for every row.** Safe but unusable for a 200-row ledger. Rejected; rows with no candidate default to "create new".

### 6.4 Error report

1. **Regenerate a CSV on demand (chosen).** The preview request is enough to rebuild the report deterministically. No report storage, no cleanup, and it matches exactly what was validated.
2. **Store the report as a blob/file per failure.** Adds lifecycle rules for a file that wrote nothing. Rejected.

### 6.5 Parsing location

Rust (`csv` + `calamine`) is chosen because the architecture already assigns XLSX parsing to Rust and because commit must re-read the file inside the backend. Parsing in React would require shipping file bytes over IPC and duplicating the parser in two languages.

## 7. Decided Design

### 7.1 File inspection

`import_inspect(path, sheet?)`:

1. Require a session.
2. Validate the extension: `.csv`, `.xlsx`, or `.xls` (case-insensitive).
3. Read the file once, enforce the 10 MiB limit, compute SHA-256 and size.
4. Detect the format from the extension. For CSV:
   - Decode UTF-8; strip one leading BOM. Invalid UTF-8 is a clear validation error.
   - Detect the delimiter from the header line among `,`, `;`, and tab, choosing the one with the most occurrences; fall back to comma.
   - Parse into headers and rows with the `csv` crate. Reject inconsistent field counts with the physical row number.
5. For Excel:
   - Open with `calamine`. List all worksheets with their row counts.
   - If `sheet` is absent, use the first non-empty worksheet.
   - If `sheet` is present, it must exist.
   - Read cell values as text for headers/samples and typed values for validation. Excel error cells are row errors.
6. Require a non-empty header row. Trim headers. Reject empty headers and duplicate headers (case-insensitive), because mapping would be ambiguous.
7. Data starts at physical row 2. Row numbers in errors and `imported_rows.row_number` are the **physical worksheet/CSV row numbers**, so an error saying "Row 7" matches what the user sees in Excel.
8. Return:
   - `file`: name, SHA-256, size, format.
   - `sheets`: names and row counts (CSV: one unnamed sheet).
   - `sheet`: the selected sheet.
   - `headers`: trimmed strings.
   - `sampleRows`: up to five data rows rendered as strings.
   - `rowCount`: data rows in the selected sheet.
   - `fileAlreadyImported`: the matching `import_batches` summary if the SHA exists, so the UI can block before mapping.

Empty files, header-only files, and files whose selected sheet has no data rows are validation errors.

### 7.2 Canonical fields and mapping

The frontend maps each canonical field to at most one header index; each header index feeds at most one field.

| Key | Methods | Required | Meaning |
|---|---|---|---|
| `name` | A, B | yes | Customer name. Trimmed; blanks invalid. |
| `phone` | A, B | no | Customer phone. Blank → `NULL`. Must satisfy the existing 7–15 digit rule. |
| `guarantor` | A, B | no | Guarantor name. Blank → none. At most one per row. |
| `description` | A, B | no | Debt description. Blank → `NULL`. |
| `notes` | A, B | no | Debt notes. Blank → `NULL`. |
| `openingAmount` | A | yes | Outstanding amount at the opening date. |
| `openingDate` | A | no | Per-row opening date; otherwise the batch `openingBalanceDate` is used. |
| `originalAmount` | B | yes on debt rows | Original debt amount. |
| `debtDate` | B | yes on debt rows | Original debt date. |
| `debtKey` | B | no | Groups rows that belong to one debt. |
| `paymentAmount` | B | no | Payment amount. |
| `paymentDate` | B | no | Payment date. |
| `paymentMethod` | B | no | Payment method code or label. |
| `paymentReference` | B | no | Payment reference. |
| `paymentDate`/`paymentAmount`/`paymentMethod` | B | all-or-none per payment | Partial payment details are row errors. |

Request options:

- `method`: `opening_balance` or `known_history`.
- `dateFormat`: `iso`, `dmy`, or `mdy`. It applies to text dates in CSV and text cells in Excel. Excel date cells are read as dates directly.
- `openingBalanceDate`: required for Method A when `openingDate` is not mapped. If both exist, a non-blank row value overrides the batch date.
- `defaultPaymentMethod`: optional Method B fallback for blank method cells. It is an explicit administrator choice, not an invented value. Accepted values: `cash`, `evc_plus`, `sahal`, `premier_wallet`, `bank_transfer`, `other`.

Fields that do not apply to the chosen method are rejected at mapping time rather than ignored, so a user cannot think a column was used when it was not.

### 7.3 Method A — Opening balances

- Each data row is one customer and one debt.
- Required: `name`, `openingAmount`; a date from the row or the batch.
- `original_amount_cents = current_balance_cents = openingAmount`.
- `debt_date` = the opening balance date.
- `source_type = 'opening_balance'`, `import_batch_id` = the batch, `due_date = NULL`.
- `status = 'active'` (the amount is positive).
- A debt description is optional. Notes are optional. No payments, adjustments, or receipt rows are created.
- The debt is labeled as an opening balance by `source_type` and the UI badge; the service does not inject the word "imported" into user notes.

### 7.4 Method B — Known history

**With `debtKey` mapped:**

- Rows are grouped by trimmed, case-insensitive key. A blank key is an error.
- The first row of a group is the anchor. It must contain `name`, `originalAmount`, and `debtDate`.
- Later rows may repeat `name`/`phone`/`guarantor`; if present they must normalize to the anchor's values. They may repeat `originalAmount`/`debtDate`; if present they must equal the anchor's values exactly. `description` and `notes` may repeat the anchor's value or fill a blank anchor; two different non-blank values are an error, never a silent overwrite. This tolerates exports that repeat debt fields on every row.
- A later row must contain at least one payment field and must satisfy the all-or-none payment rule.
- Payments are ordered by `paymentDate`, then physical row number.
- The sum of payments must not exceed the original amount. Equal is allowed and marks the debt `paid`; otherwise the final balance is original minus payments and the status is `active`.
- Each payment allocates to exactly this one debt. `payment_allocations.previous_balance_cents`/`new_balance_cents` follow the running order.

**Without `debtKey`:**

- Each row is one complete debt record with `name`, `originalAmount`, and `debtDate`, plus an optional single inline payment.
- The same payment all-or-none rule applies.

**Payments:**

- `payment_date` must be on or after `debt_date` and not in the future.
- `payment_amount` must be positive, at most `MAX_DEBT_CENTS`, and within the remaining balance at its position in the running order.
- `payment_method` is required per payment unless `defaultPaymentMethod` is set. It normalizes case-insensitively from the codes or their spaced/underscored labels (`EVC Plus`, `evc_plus`, `Sahal`, `Premier Wallet`, `Bank Transfer`, `Cash`, `Other`). `other` requires a non-blank reference, matching the schema check.
- `payments.source_type = 'imported'`, `receipt_number = NULL`, `request_id = "import:{batch_id}:{row_number}"`, `status = 'valid'`.
- No receipt snapshot is written. No receipt sequence is touched.

### 7.5 Normalization and validation

- All text is trimmed. Internal whitespace is collapsed for comparison and hashing, but the stored customer name keeps the trimmed text as entered.
- Blank optional text becomes `None`; it is never stored as an empty string.
- Customer/guarantor names must be 1–200 characters. Phones must satisfy the existing contact validation. Notes/description must be within their existing limits.
- Amounts:
  - CSV/text: optional leading `$`, optional comma thousands separators, an integer part, and an optional `.` with one or two digits. No sign, exponent, or empty integer part.
  - Excel numeric cells convert to cents with a two-decimal check; more than two decimals is an error.
  - Zero, negative, overflow, or more than `MAX_DEBT_CENTS` is an error.
- Dates:
  - Text uses the selected format. ISO accepts `YYYY-MM-DD`; DMY accepts `DD/MM/YYYY` and `DD-MM-YYYY`; MDY accepts `MM/DD/YYYY` and `MM-DD-YYYY`.
  - Calendar validity is checked with `chrono`; impossible dates are errors.
  - Dates must be on or after 1900-01-01 and on or before today. No timestamps in text cells.
  - Excel date cells use calamine's date value; a date-time cell contributes its date part.
- Fully blank rows before the last non-blank data row are errors ("Row N is empty"). Trailing blank rows are ignored. No populated row is discarded.
- Every row issue carries: physical row number, canonical field (if known), a stable code, a human message, and the raw row for the report.
- A structural problem (bad file, bad mapping, duplicate file) is an `AppError`; row problems are returned in the preview with `canCommit = false` so the report is still available.
- Commit failures use the existing `AppError` contract: `Validation` for row/option problems, `Conflict` for drift/duplicates. The error message names the first problem. The frontend keeps and refreshes the preview, which remains the authoritative report; commit does not return a second copy of the report.

### 7.6 Duplicate detection and hashing

**File fingerprint:**

- SHA-256 of the exact bytes. `import_batches.file_sha256` is unique.
- Inspection and preview report an existing matching batch. Commit returns `Conflict` with the existing batch's date and ID.
- A renamed or copied file with identical bytes is still blocked.

**Normalized row hash (SHA-256 hex):**

- Text identity fields are lowercased, trimmed, and whitespace-collapsed.
- Phone is digits only; a blank phone is the empty string.
- Amounts are canonical cents strings; dates are ISO.
- Debt identity fields are customer name, phone, amount, debt/opening date, and debt key (empty when absent). Descriptive fields (guarantor, description, notes) are excluded so a note correction cannot bypass the block.
- Payment identity is the debt identity plus payment date, amount, method, and reference.
- Prefixes distinguish row shapes: `v1-debt|`, `v1-debt-payment|`, `v1-payment|`.
- The hard block is on the **exact normalized row**, as the specification says. A debt imported without a payment and later re-imported with a payment has a different row shape and therefore a different hash; that is allowed by the row-hash rule.
- To catch that cross-shape risk, preview also flags an **existing-debt warning** when an existing imported or opening-balance debt for the resolved customer has the same `original_amount_cents` and `debt_date`. The warning key is `row:{n}:existing-debt:{debt_id}` and must be acknowledged before commit. It is a warning, not a hard block, because a customer can legitimately owe two identical debts on the same date.
- Within a file, two identical row hashes are an error ("duplicate row in this file"). Across files, the global `imported_rows.row_hash` unique index is the final guard.
- Preview checks existing hashes in chunks. Commit re-checks; a race is surfaced as a row-level duplicate and writes nothing.

### 7.7 Customer and guarantor matching

Preview loads active and archived customers into memory and builds:
- a map from normalized phone to customers;
- a map from lowercased/collapsed name to customers.

For each record (anchor row):

- **Exact phone:** if exactly one active customer has the phone, return a suggested customer. If several do, the match is ambiguous. Archived customers appear as candidates with `archived: true` but cannot be linked or suggested.
- **Same name:** every customer with the same normalized name is a candidate, whether or not the phone matches.
- **No candidate:** the default is "create new".
- **In-file:** an earlier record with the same normalized name **and** phone is a suggested link (same person evidence). Same name with a different or missing phone is a warning, and the default is "create separate".

The commit request carries `customerChoices`:

```
{ rowNumber, customerId? | linkToRow? }
```

- `customerId`: link to an existing active customer.
- `linkToRow`: reuse the customer created/resolved by an earlier record in this file (the target must be an earlier anchor).
- Neither: create a new customer.
- If a choice is omitted, the suggestion is used: a unique active exact-phone match first, then an earlier in-file record with the same normalized name **and** phone. If neither exists, a new customer is created. An ambiguous match (multiple exact-phone customers, or a shared phone with a different name) with no choice is a `Conflict`, so the user cannot accidentally create a duplicate.
- Choices are keyed by anchor row; duplicate choices and missing/archived customer IDs are errors.

Warnings:

- One warning per record with same-name candidates when the resolution is "create new".
- One warning per in-file same-name group whose records remain separate.
- Warning keys are deterministic (`same-name:{normalized}` / `row:{n}:likely-duplicate`) and the preview returns them.
- Commit recomputes which warnings still apply after choices and requires every applicable key in `acknowledgedWarnings`. New warnings caused by a concurrent customer create fail the commit with the updated list; nothing is written.

Guarantors:

- A blank guarantor creates nothing.
- The name is validated as a contact name.
- If exactly one active guarantor has the exact normalized name, link it. Otherwise create one.
- Within one file, records with the same normalized guarantor name reuse the same guarantor.
- Guarantor phone/address stay `NULL`; no details are invented.
- Only one guarantor per imported debt in M8.

### 7.8 Preview → commit protocol

**Commands**

| Command | Purpose |
|---|---|
| `import_inspect(path, sheet?)` | File metadata, sheets, headers, sample rows, duplicate-file check. |
| `import_preview(request)` | Full validation, records, matches, warnings, totals, existing row/file duplicates. |
| `import_commit(request)` | Re-read, re-hash, re-validate, verify acknowledgements, write one transaction, return the batch. |
| `import_list()` | Completed batches, newest first. |
| `import_get(batch_id)` | Batch summary and imported rows. |
| `import_save_error_report(path, request)` | Re-run validation and write the CSV error report to a user-chosen path. |

**Preview request:** `path`, `sheet`, `method`, `mapping`, `dateFormat`, `openingBalanceDate?`, `defaultPaymentMethod?`.

**Preview fingerprint.** The preview response includes `previewFingerprint`, the SHA-256 of a canonical JSON object containing the file SHA-256 and every interpretation option (`sheet`, `method`, `mapping`, `dateFormat`, `openingBalanceDate`, `defaultPaymentMethod`). It binds the *meaning* of the preview, not just the bytes, so a client bug cannot preview one interpretation and commit another. The backend recomputes the fingerprint from the commit request and the freshly read file SHA; a mismatch fails with `Conflict` before validation.

**Preview response:**

- `file` (name, SHA-256, size, format, sheet).
- `method`, `mapping`.
- `records`: anchor row, all source rows, customer identity, original amount, debt date, payments, customer match/candidates, required warning keys.
- `rows`: every source row with its computed status and issues, for the report table.
- `errors`: row/field/code/message/raw row.
- `warnings`: key, kind, message, row numbers, candidate customer IDs.
- `totals`: original/opening amount cents, payment cents, outstanding cents.
- `counts`: records, customers to create/link, debts, payments.
- `fileAlreadyImported`: batch summary if the SHA exists.
- `canCommit`: true only when there are no errors, no existing file/row duplicates, and no unresolved ambiguous match.

**Commit request:** the preview request plus `previewSha256`, `previewFingerprint`, `customerChoices`, and `acknowledgedWarnings`.

Commit steps:

1. Require a session.
2. Read the file again and verify the SHA-256 equals `previewSha256`, recompute the fingerprint, and verify it equals `previewFingerprint`; also verify no batch already has the SHA. Mismatches are `Conflict` messages that tell the user to preview again.
3. Re-run inspection and full validation with the same mapping/options.
4. If any error exists, return `Validation` naming the error count and first row (no writes); the UI refreshes the preview.
5. Recompute customer candidates and required warnings. Verify choices and acknowledgements. Any drift from the preview is a `Conflict` naming the changed row/warning; no writes.
6. Open one `write_session` and re-check the session, file SHA, row hashes, chosen customers (exist and active), and row/choice invariants inside the transaction.
7. Write everything (see §7.9).
8. Return the batch detail.

If the file changed between preview and commit, the SHA check fails before any write. If the file is unreadable at commit, the commit fails with no write.

### 7.9 Commit transaction

Order inside the single transaction:

1. Insert `import_batches` with `status = 'completed'`, `rows_total` = data rows, `rows_imported` = data rows, `rows_failed = 0`, `method`, `import_date` = today's business date, `summary_json` = the computed summary, `created_at` = now.
2. Insert one `activity_logs` row: action `import_completed`, entity type `import_batch`, entity ID = batch ID, administrator = session display name, details = file name/hash/method/counts/totals, business date = import date. All financial events in this batch reference this log ID.
3. For each record, in file order:
   - Resolve or create the customer. New customers get new UUIDs, trimmed name, optional phone/normalized phone, `status = 'active'`, `created_at`/`updated_at` = now.
   - Resolve or create guarantors and link them with `debt_guarantors`.
   - Precompute the payment running balances.
   - Insert the debt with the final balance/status, `source_type` (`opening_balance` or `imported`), `recorded_business_date` = import date, `import_batch_id` = batch ID, `due_date = NULL`, `created_at`/`updated_at` = now.
   - Insert the `imported_debt` financial event: effect `+original`, before `0`, after `original`, business date = debt date, reference `import_batch`/batch ID, activity log = batch log.
   - For each Method B payment: insert the payment (`source_type='imported'`, `receipt_number=NULL`, request ID `import:{batch_id}:{row_number}`, method, reference, notes), insert the allocation with the precomputed before/after balances, and insert the `imported_payment` financial event (effect `-amount`) with the payment date as its business date.
   - Insert one `imported_rows` row per source row: physical row number, normalized row hash, customer ID, debt ID, payment ID when the row carries a payment. For a row with an inline payment, the row hash is `v1-debt-payment|...` and `payment_id` is set.
4. Update the batch summary if any final counts differ from the precomputed values (defensive; they should not).
5. Return the batch detail.

No receipt number is allocated and no `receipt_snapshots` row is inserted. The existing `payments` check independently rejects an imported payment with a receipt number.

`summary_json` carries at least: method, row count, customers created/linked, guarantors created/linked, debts created, payments created, original/opening cents, payment cents, outstanding cents, and acknowledged warning keys.

If any insert or invariant check fails, `write_session` rolls back the whole transaction. A failed import leaves no batch, no financial rows, and no audit row.

### 7.10 Receipts and collected totals

- Imported payments are invisible to receipt generation by construction (`receipt_number = NULL`, no snapshot).
- Add `payments::collected_cents_on(db, state, business_date) -> i64`:
  `SUM(amount_cents)` of `payments` where `status = 'valid'`, `source_type = 'new'`, and `payment_date = business_date`.
- M9's dashboard will call this helper. M8 tests prove an imported payment dated today contributes zero while a new payment dated today contributes its amount.
- The payments list and payment profile hide the receipt link when `source_type = 'imported'`, closing the M7 deferred minor.

### 7.11 Error report

- Generated from the same request and validation as the preview, so it cannot disagree with the screen.
- UTF-8 with a BOM so Excel opens it cleanly.
- Columns: `Row, Field, Code, Message, Raw row`.
- One line per error; warnings are not errors and are shown only in the preview.
- `import_save_error_report(path, request)` requires a session, validates the path has a `.csv` extension, verifies the request options still produce the previewed fingerprint and file SHA, re-runs validation, and writes the file. It writes no financial data. A mismatch fails with `Conflict` rather than producing a report that disagrees with the screen.
- The UI uses a save dialog with a default name `import-errors-{YYYY-MM-DD}.csv` and reports the saved path. An optional "Open" button uses the existing opener plugin.

### 7.12 Import history

- `import_list` returns completed batches newest first: ID, file name, SHA-256, size, method, rows total/imported, import date, created at, and the parsed summary.
- `import_get` returns the summary plus one entry per imported row: physical row number, customer ID/name, debt ID, payment ID, row hash, created at.
- Failed imports do not appear because they write nothing. The error report is the record of a failed attempt.
- The Import screen shows a history table; selecting a batch shows its summary and rows.

### 7.13 Frontend

- Replace the `/import` placeholder with `ImportPage`.
- New feature folder `src/features/imports/`:
  - `api.ts`: types, command wrappers, query keys, method labels.
  - `ImportPage.tsx`: wizard plus history.
  - `MappingStep.tsx`, `PreviewStep.tsx`, `ImportHistory.tsx` (split as needed).
- Wizard:
  1. **Choose file.** `open()` from `@tauri-apps/plugin-dialog` with CSV/XLSX/XLS filters. Show file name, size, SHA-256, sheet select for Excel, and a blocking panel if `fileAlreadyImported`.
  2. **Map columns.** Method selector, required/optional mapping selects, date-format select, Method A batch opening date, optional per-row opening date, optional default payment method. Required mappings must be complete before preview. A short format hint explains the debt-key grouping.
  3. **Preview.** Summary cards (records, customers, debts, payments, totals), a records table with customer resolution selects, warnings with checkboxes, and an error table. If errors: explain that the whole file is blocked and offer "Save error report"; commit stays disabled. If clean: "Import N rows" button.
  4. **Result.** Batch summary (file, hash, counts, totals, date) and a reset button.
- History: table of batches with details; empty state before the first import.
- After a successful commit, invalidate `imports`, `customers`, `debts`, and `payments` queries.
- Use existing UI primitives (`Button`, `Input`, `Select` if present) and Tailwind conventions. Ensure labels, focus states, disabled states, and error text are accessible.
- Hide the receipt action on imported payments in both payments screens and adjust their tests.
- No color-only status cues; pair badges with text.

### 7.14 Backend modules, commands, and dependencies

- `src-tauri/src/services/imports/`:
  - `mod.rs`: public service API, request/response types, auth, orchestration.
  - `file.rs`: CSV/Excel reading, sheet handling, SHA-256, cell rendering, limits.
  - `validate.rs`: normalization, amount/date/phone parsing, row/record building, hashing, customer/guarantor matching, warnings.
  - `commit.rs`: transaction writes and summary.
- `src-tauri/src/commands/imports.rs`: thin Tauri commands.
- Register commands in `src-tauri/src/lib.rs`; initialize `tauri_plugin_dialog`.
- `Cargo.toml`: add `calamine`, `csv`, `tauri-plugin-dialog`. Dev-dependency `rust_xlsxwriter` to generate a synthetic XLSX in tests.
- `package.json`: add `@tauri-apps/plugin-dialog`.
- `src-tauri/capabilities/default.json`: add `dialog:default`.
- `ARCHITECTURE.md`: add `inspect` and `import_save_error_report` to the imports command family, document the Method B key format, matching, and report behavior.
- `DATABASE_SCHEMA.md` / `DATABASE_MIGRATIONS.md`: note that M8 adds no migration and how the existing import tables are used.
- `CHANGELOG.md`, `README.md`, `IMPLEMENTATION_PLAN.md`, `TESTING.md`: update milestone status and evidence.

### 7.15 Security and performance

- Every command requires an unlocked session. The administrator comes from the session, not the request.
- File paths come from the dialog, but the backend still validates extension, size, and format.
- Parsing/validation runs on `spawn_blocking` so the UI thread and async runtime are not blocked.
- Customer/guarantor candidate maps are loaded once per preview, not per row.
- Existing row hashes are queried in chunks below SQLite's parameter limit.
- File SHA and the global unique indexes are the last line of defense against races.
- No customer data is logged in tracing; audit details carry counts, IDs, and the file fingerprint, not row payloads.
- The error report contains the customer data the user already has in the source file; it is written only to the path the user chooses.

### 7.16 Testing

Rust integration tests (`src-tauri/tests/imports.rs`) plus unit tests in the import modules:

- **Test 14:** canonical Method A CSV → preview/commit → exactly $4,227 across 3 debts; 3 customers; the two Test Customer B rows are separate; blanks are `NULL`; source types/batch links/imported rows/events/audit are correct.
- **Test 15:** re-import the same file → blocked by SHA-256; also copy/rename it → still blocked; counts unchanged.
- **Test 16:** Method B import with a payment dated today plus a new payment recorded today → imported payment contributes 0 to `collected_cents_on(today)`; new payment contributes its amount; imported payment has no receipt number, no snapshot, and consumes no receipt sequence.
- **Malformed file:** one invalid row → preview has errors and `canCommit = false`; commit returns validation and writes zero rows; the error report contains the row/field/message.
- **Validation matrix:** missing name/amount/date; malformed and >2-decimal amounts; zero/negative/oversized; impossible/future dates; payment before debt; over-allocation; partial payment fields; missing payment method with no default; `other` without reference; blank debt key; conflicting repeated debt fields; duplicate row within the file.
- **Mapping:** missing required field, out-of-range/duplicate header indexes, inapplicable Method A/B fields.
- **Matching:** exact phone suggestion; ambiguous phone; same-name/create-separate with acknowledgement; link to existing; link to an earlier row; archived customer rejected; concurrent warning drift fails with no writes.
- **Parsing:** CSV comma/semicolon/tab, BOM, quotes, blank-row rules; generated XLSX with text and real date cells, multiple sheets, and an empty sheet.
- **Atomicity:** force a duplicate row-hash race between preview and commit (insert a conflicting `imported_rows` row) → entire commit rolls back.
- **Hashing:** normalization is stable across case/whitespace/phone formatting; notes changes do not bypass the debt block; a changed amount/date does produce a different hash.

Frontend tests (`src/features/imports/imports.test.tsx` plus payments test updates):

- File choice → inspect → sheet select.
- Required mapping gates the preview button.
- Invalid preview shows the error table, enables the report action, and disables commit.
- Clean preview shows warnings; committing sends choices and acknowledgements and renders the batch summary.
- Duplicate-file inspection blocks the wizard.
- History renders batches and details.
- Imported payment rows have no receipt link.

All eight gates must pass: `npm run lint`, `npm run format:check`, `npm run build`, `npm test`, `cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo check`, `cargo test`.

### 7.17 What is left to the builder

- Exact component split and visual composition inside the wizard.
- Choice of iconography and table density, within the existing design language.
- Precise calamine API calls for date cells and worksheet dimensions after checking the pinned crate version.
- Whether to expose the saved error report's "Open" action immediately or after the user asks.
- Test fixture names and the synthetic values used in generated workbooks, provided they remain fictional and never resemble real customers.
- Whether to add a header-only downloadable template (nice-to-have, not required by M8).

## 8. Risks and Mitigations

| Risk | Mitigation |
|---|---|
| Source files are inconsistent or hand-edited. | Inspect headers/samples, require explicit mapping, reject duplicate/empty headers, and report every bad row with its physical row number. |
| Users expect silent corrections. | Never coerce or default dates/amounts/methods; the error message names the field and the fix. |
| Excel dates arrive as serials, text, or timestamps. | Typed calamine handling, date-format choice for text, calendar validation, and generated-workbook tests. |
| Large files freeze the UI. | 10 MiB/20k-row limits, `spawn_blocking`, and one-pass candidate maps. |
| A customer is mis-linked or duplicated. | Exact-phone suggestion only, explicit ambiguous choices, same-name warnings with acknowledgements, and archived customers excluded from linking. |
| The file changes between preview and commit. | SHA-256 comparison before validation; fail with no writes. |
| Two imports race. | Unique file SHA and row hash indexes plus in-transaction rechecks; the single write gate serializes commits. |
| Partial writes. | One `write_session`; every insert, event, and audit row shares the transaction; the invariant check runs before commit. |
| Imported payments leak into receipts or daily collections. | Schema check for `receipt_number`, no snapshot code path, `collected_cents_on` filters `source_type='new'`, and explicit tests. |

## 9. Acceptance

M8 is complete when:

1. Tests 14–16 pass against the real import pipeline and fixtures.
2. A malformed file produces a downloadable CSV error report and writes nothing.
3. Renamed/copied files and duplicate normalized rows are blocked.
4. The canonical sample totals exactly $4,227, stores blanks as `NULL`, and keeps the two same-name customers separate.
5. Imported payments create no receipt number/snapshot and are excluded from `collected_cents_on`.
6. All eight project gates pass.
7. The import screen, history, and documentation are complete, and no real customer data appears in the repository.
