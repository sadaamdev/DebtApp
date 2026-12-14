# Milestone 7 — Receipts Design

**Date:** 2026-12-14
**Status:** Approved 2026-12-14
**Spec sources:** `IMPLEMENTATION_PLAN.md` (Milestone 7), `REQUIREMENTS.md` FR-9/FR-14, `BUSINESS_RULES.md` §§Payments, Receipts, `FINANCIAL_LOGIC.md` §§Receipt Numbering, Payment Reversal, `DATABASE_SCHEMA.md` §§3.5–3.7, 3.13, `ARCHITECTURE.md` D9, D12, D14, `TESTING.md` §5 tests 1–7, 9, 12, 13, §6, §7 (M7), `Debt.md` §§3.5, 11.

## 1. Intent and Why

A receipt is the customer-facing record that a payment happened. It must be printable on the company's real A4 and 80mm printers, reprintable without changing, and unmistakeable when it is a copy or a reversed payment.

Milestone 6 already reserves `RCPT-{YYYY}-{NNNNNN}` inside the payment transaction and stores allocation amounts with before/after balances. What is missing:

- Customer name/phone, debt descriptions, company details, the administrator name, and the customer's total balance after payment are **not stored at payment time**. Reprinting today would show whatever those mutable records say now.
- There is no company profile or logo in Settings.
- There is no receipt screen, PDF generation, print flow, print tracking, COPY marking, or REVERSED rendering.

M7 freezes every receipt-visible value inside the payment transaction, adds the company profile, and renders A4 and 80mm PDFs from the frozen data.

## 2. Goals

1. Every new payment atomically writes a complete receipt snapshot in the same transaction as the payment, allocations, events, audit entry, and receipt number.
2. Reprints render only from frozen payment/snapshot values plus the append-only reversal record. Renaming a customer, editing a debt, changing company settings, changing the administrator name, or reversing the payment must not rewrite the original receipt body (reversal adds a REVERSED marker).
3. Company name, address, phone, and logo are editable in Settings. The logo accepts PNG/JPEG up to 2 MiB, is versioned, and historical receipts keep the logo version used at payment time.
4. A receipt screen shows an A4 or 80mm preview and prints through the system PDF handler.
5. The first print of a receipt is the original; every later print is marked COPY and creates no payment and no new receipt number.
6. A reversed payment's receipt is marked REVERSED with the reversal date, reason, and reversing administrator.
7. Receipt numbering is re-verified: year rollover, gap-free sequences, no reuse after reversal or failure.
8. Existing development databases migrate forward with snapshots backfilled on a best-effort basis.

## 3. Non-Goals

- 58mm layout (not offered until the installed driver is verified).
- Imported receipts (M8 imports create no receipts).
- Emailing, WhatsApp, or cloud sharing of receipts.
- Revoking PDFs already generated, or paper already handed to a customer, when a payment is later reversed. Reversal changes in-app rendering and future reprints; derived files and physical copies cannot be recalled.
- Reprinting a byte-identical historical PDF. Reprints regenerate from frozen data.
- Detecting whether the Windows print dialog actually produced paper. A print is recorded when the PDF is generated and handed to the system.
- Non-Latin fonts. jsPDF's built-in Helvetica covers Latin-1; Arabic/Somali-specific glyph shaping is out of scope for M7.
- Backup encryption changes (M10). Logos live in the database, so the existing database backup covers them.
- Changes to payment allocation or reversal rules.

## 4. Anti-Goals

M7 fails if any of these are true:

- A reprint changes after a customer, debt, company, logo, or administrator edit.
- A second print is labelled ORIGINAL, or an original print is counted twice.
- A COPY consumes a receipt number or creates a payment/event/audit financial write.
- A reversed receipt still prints as valid.
- A missing or malformed logo can block payment recording or corrupt receipt storage.
- Snapshot writes escape the payment transaction, leaving a payment without a receipt or vice versa.

## 5. Approaches Considered

### Receipt data

1. **Two snapshot tables (chosen).** `receipt_snapshots` holds company/customer/administrator/total-balance values; `receipt_snapshot_allocations` holds each covered debt's frozen description, date, amount, and before/after balances. Typed, constrained, append-only, queryable, and consistent with the schema style.
2. **One JSON snapshot row.** Fewer tables and easy layout evolution, but untyped, weakly constrained, and backfill/versioning logic moves into application code.
3. **Recompute from live tables.** Least work, but violates “reprints never change” on every customer rename, debt edit, settings change, or administrator rename. Rejected.

### Logo storage

- **Versioned logos in SQLite (chosen).** A `company_logos` table stores bytes once per distinct logo; settings point to the current version; receipts reference the version used. Backups and restores are already database-based, so logos travel with the data, and old receipts keep their logo.
- **Single file in app data.** Cheaper for the database but the current logo is overwritten on replacement and the database backup does not include it. Rejected.
- **Logo bytes copied into every receipt snapshot.** Self-contained but duplicates up to 2 MiB per payment. Rejected.

### Paper sizes

Approved: **A4 and 80mm only**; 58mm is documented as optional but not offered.

## 6. Decided Design

### 6.1 Migration 0004 — receipt snapshot schema

Append `src-tauri/migrations/0004_receipt_snapshots.sql`. All tables are `STRICT`, timestamps are canonical ISO-8601 UTC strings, and business dates are canonical `YYYY-MM-DD`.

**`company_logos`**

| Column | Type | Constraints |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `sha256` | TEXT | NOT NULL, UNIQUE |
| `mime_type` | TEXT | NOT NULL, `CHECK (mime_type IN ('image/png','image/jpeg'))` |
| `bytes` | BLOB | NOT NULL, `CHECK (length(bytes) BETWEEN 1 AND 2097152)` |
| `created_at` | TEXT | NOT NULL |

Append-only: update and delete triggers abort.

**`receipt_snapshots`**

| Column | Type | Constraints |
| --- | --- | --- |
| `payment_id` | TEXT | PK, FK `payments(id)` ON DELETE RESTRICT |
| `company_name` | TEXT | NOT NULL |
| `company_address` | TEXT | NULL |
| `company_phone` | TEXT | NULL |
| `company_logo_id` | TEXT | NULL, FK `company_logos(id)` ON DELETE RESTRICT |
| `customer_name` | TEXT | NOT NULL |
| `customer_phone` | TEXT | NULL |
| `administrator` | TEXT | NOT NULL; display name at payment time |
| `total_balance_after_cents` | INTEGER | NULL; `CHECK (total_balance_after_cents IS NULL OR total_balance_after_cents >= 0)` |
| `backfilled` | INTEGER | NOT NULL DEFAULT 0, `CHECK (backfilled IN (0,1))` |
| `created_at` | TEXT | NOT NULL |

Table check: `(backfilled = 1 OR (length(trim(company_name)) > 0 AND total_balance_after_cents IS NOT NULL))`. New snapshots always have a company name and total balance; migration backfills may not.

**`receipt_snapshot_allocations`**

| Column | Type | Constraints |
| --- | --- | --- |
| `id` | TEXT | PK; copied from the payment allocation id |
| `payment_id` | TEXT | NOT NULL, FK `receipt_snapshots(payment_id)` ON DELETE RESTRICT |
| `debt_id` | TEXT | NOT NULL, FK `debts(id)` ON DELETE RESTRICT |
| `description` | TEXT | NULL, frozen copy of `debts.description` |
| `debt_date` | TEXT | NOT NULL, canonical `YYYY-MM-DD` |
| `amount_cents` | INTEGER | NOT NULL, `CHECK (amount_cents > 0)` |
| `previous_balance_cents` | INTEGER | NOT NULL, `CHECK (previous_balance_cents >= 0)` |
| `new_balance_cents` | INTEGER | NOT NULL, `CHECK (new_balance_cents >= 0)` |
| `sequence` | INTEGER | NOT NULL, `CHECK (sequence >= 0)` |
| `created_at` | TEXT | NOT NULL |

`UNIQUE (payment_id, debt_id)`, `UNIQUE (payment_id, sequence)`, and `CHECK (new_balance_cents = previous_balance_cents - amount_cents)`.

**`receipt_prints`**

| Column | Type | Constraints |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `payment_id` | TEXT | NOT NULL, FK `payments(id)` ON DELETE RESTRICT |
| `format` | TEXT | NOT NULL, `CHECK (format IN ('a4','thermal_80mm'))` |
| `is_copy` | INTEGER | NOT NULL, `CHECK (is_copy IN (0,1))` |
| `file_name` | TEXT | NOT NULL |
| `printed_at` | TEXT | NOT NULL |

Index `idx_receipt_prints_payment (payment_id, printed_at)`. Partial unique index `idx_receipt_prints_original ON receipt_prints(payment_id) WHERE is_copy = 0` guarantees at most one original per payment. Append-only triggers on `company_logos`, `receipt_snapshots`, `receipt_snapshot_allocations`, and `receipt_prints`.

Trigger `trg_receipt_snapshots_new_only` rejects inserts unless the referenced payment has `source_type = 'new'`. This keeps imported payments (M8) receipt-free by construction.

**Backfill (same migration):**

- Insert one snapshot per existing `source_type = 'new'` payment. Company name/address/phone come from current `app_settings` values (or empty strings), `company_logo_id = NULL` (no logo versions can exist before M7), customer name/phone from `customers`, administrator from `admin_credentials.display_name` (fallback `Administrator`), `total_balance_after_cents = NULL`, `backfilled = 1`, `created_at = payments.created_at`.
- Insert snapshot allocations from `payment_allocations` joined to `debts`, using the debt description and date current at migration time.
- Backfill is best effort because pre-M7 values were never frozen. No real company data exists before M11, so this only affects development databases.

### 6.2 Snapshot creation during payment recording

Inside `payments::record`, after the allocations are inserted and before the audit/commit block returns:

1. Reject new payments when the current company name is empty with a `Validation` error naming Settings. Do this before any writes.
2. Build a `TargetAllocation` list that also carries each debt's `description`.
3. Insert `receipt_snapshots` with:
   - company name/address/phone and `company.logo_id` read from `app_settings` in the same transaction,
   - customer name/phone read from `customers`,
   - `administrator` = the actor returned by `auth::require_session`,
   - `total_balance_after_cents` = sum of `current_balance_cents` over all non-cancelled debts of the customer after allocation,
   - `backfilled = 0`, `created_at = now`.
4. Insert one `receipt_snapshot_allocations` row per allocation in allocation order (`debt_date`, `created_at`, `id`), with `sequence` 0..n-1, copying description, debt date, amount, previous balance, and new balance.

All of this is in the existing payment transaction. A failure anywhere rolls back the payment, allocations, sequence advance, events, audit, and snapshot together.

### 6.3 Company profile in Settings

Settings keys in `app_settings`:

- `company.name` — required for recording payments; trimmed, 1–120 characters.
- `company.address` — optional, trimmed, up to 300 characters.
- `company.phone` — optional, trimmed, up to 50 characters.
- `company.logo_id` — optional `company_logos.id`.

New service `src-tauri/src/services/company.rs`:

- `get(db)` returns name/address/phone plus the current logo as a `data:image/png;base64,...` or `data:image/jpeg;base64,...` URL (or null). Reuse the existing internal base64 helpers in `crypto.rs`.
- `update(db, state, name, address, phone)` requires an unlocked session, validates, writes the three keys in one `write_session`, and writes audit action `settings_company_updated` for entity type `settings`, entity id `company`, actor = current display name.
- `set_logo(db, state, bytes)` requires an unlocked session, enforces 1 byte–2 MiB, sniffs the PNG/JPEG magic bytes (file extension is ignored), deduplicates by SHA-256, inserts `company_logos` if new, points `company.logo_id` at it, and audits `settings_company_logo_updated` with the logo id and MIME type.
- `remove_logo(db, state)` clears `company.logo_id` and audits `settings_company_logo_removed`. Existing logo rows are never deleted so historical receipts stay valid.
- All settings mutations use `write_session` so the setting and its audit entry commit together.

Settings UI gains a Company card: name, address, phone, logo preview, file picker accepting `.png,.jpg,.jpeg`, remove-logo button, and a save action. The current administrator card stays.

### 6.4 Receipt read model

New service `src-tauri/src/services/receipts.rs` and command `receipt_get(payment_id)`. The read runs in one read transaction so snapshot, allocations, reversal, and print history are consistent.

```ts
type Receipt = {
  paymentId: string;
  receiptNumber: string;
  paymentDate: string;
  amountCents: number;
  method: string;
  reference: string | null;
  notes: string | null;
  status: "valid" | "reversed";
  company: {
    name: string;
    address: string | null;
    phone: string | null;
    logoDataUrl: string | null;
  };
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
  reversal: {
    reversedOn: string;       // reversed_business_date
    reason: string;
    administrator: string;
    recordedAt: string;
  } | null;
  prints: Array<{
    id: string;
    format: "a4" | "thermal_80mm";
    isCopy: boolean;
    printedAt: string;
  }>;
  nextPrintIsCopy: boolean;   // prints.length > 0
  legacy: boolean;            // snapshot.backfilled = 1
};
```

Unknown payment, imported payment, or missing snapshot → `NotFound` (“This payment has no receipt.”). Snapshot allocations are read in `sequence` order.

### 6.5 Printing flow

Command `receipt_print(payment_id, format, expected_copy, expected_reversed, pdf_base64)`:

1. Require an unlocked session.
2. Validate `format` and base64. Decode; require 8 bytes–10 MiB and the `%PDF-` magic.
3. Read the receipt status and snapshot. If `(status = 'reversed') != expected_reversed`, return `Conflict` (“The payment status changed. Reload and try again.”). Then reject when the snapshot’s company name is empty (legacy backfill) with a message that the company profile must be completed; do not print an official-looking receipt without a company.
4. Write the PDF to `data_dir/receipts/{receipt_number}-{format}-{print_id}.pdf` (new UUID print id) through a temporary file and atomic rename. `AppPaths` gains `receipts_dir`, created at startup.
5. Open a `write_session`; determine `actual_copy = EXISTS(original print for payment)`.
   - If `actual_copy != expected_copy`, return `Conflict` (“The receipt print state changed. Reload and try again.”).
   - Insert `receipt_prints` with the computed `is_copy` and file name.
   - On any error, delete the just-written PDF (an orphan file is harmless if deletion also fails).
6. After commit, open the PDF with the system handler through the opener plugin from Rust (`OpenerExt::open_path`), so no new frontend capability is needed.
7. Return `{ print: { id, format, isCopy, printedAt }, filePath, opened: boolean }`. If opening fails, the print stays recorded and `opened = false`; the UI tells the administrator the file was saved and where.

`expected_copy` makes the COPY decision race-safe: the frontend renders ORIGINAL/COPY from `nextPrintIsCopy`, and a concurrent first print turns the second attempt into a retry instead of two originals. The partial unique index is the database backstop. `expected_reversed` closes the equivalent status race: a receipt loaded while valid cannot be recorded as a valid PDF after the payment is reversed. The check re-runs inside the print command, before any file is written.

Printing is not a financial event and creates no audit entry; it is recorded only in `receipt_prints`. Reversal logs are already audited.

### 6.6 Layout model and PDF rendering

Frontend `src/features/receipts/document.ts` builds a pure, framework-free document model from `Receipt`:

```ts
type ReceiptDocument = {
  format: "a4" | "thermal_80mm";
  statusLabel: "ORIGINAL" | "COPY";
  reversed: boolean;
  header: { companyName, address?, phone?, logoDataUrl? };
  title: "PAYMENT RECEIPT";
  meta: Array<{ label, value }>;        // receipt number, payment date
  customer: Array<{ label, value }>;
  payment: Array<{ label, value }>;     // amount, method, reference, notes
  allocations: Array<{
    heading: string;                    // description or "Debt dated {date}"
    date: string;
    amount: string;
    balanceAfter: string;
  }>;
  totals: Array<{ label, value }>;      // amount paid, total balance after
  administrator: string;
  reversal: { date, reason, administrator } | null;
};
```

Pure money formatting is reused from the payments feature (integer cents, no floating-point math on financial values).

`src/features/receipts/pdf.ts` renders the model with jsPDF:

- **A4:** `unit: 'mm', format: 'a4'` (210×297), 15mm margins. Company header with logo max 40×20mm, title, meta block, customer block, allocation table, totals, administrator, notes, and reversal block.
- **80mm:** `unit: 'mm', format: [80, height]` with dynamically measured height (minimum 120mm), 4mm margins, single column, 8–9pt text, label-above-value blocks, no table.
- The status label is printed prominently at the top: `ORIGINAL` or `COPY`. Reversed receipts print `REVERSED` with the reversal date, reason, and administrator; a reversed copy prints both `REVERSED` and `COPY`.
- Logo is drawn from the data URL preserving aspect ratio inside the max box; if the image fails, the PDF renders without it rather than failing.
- PDF output is returned as base64 to the print command.

### 6.7 Screens and routes

- New route `/payments/:paymentId/receipt` → `ReceiptPage`.
- `PaymentProfilePage` and `PaymentsPage` gain a “Receipt” action.
- Receipt page layout:

```text
RCPT-2026-000001        [ORIGINAL]  (or [COPY])
REVERSED 2026-12-20 — reason — by Administrator   (when reversed)

[logo]  Company name
        Address · Phone

PAYMENT RECEIPT
Customer: Name · Phone
Payment date: 2026-12-14    Amount: $600.00
Method: Cash    Reference: —

Debts covered
  Debt description / date       $500.00   balance $0.00
  Debt description / date       $100.00   balance $200.00
Amount paid $600.00
Total customer balance after payment $400.00
Administrator: Owner
Notes: —

Print history
  2026-12-14 10:00  A4  ORIGINAL

[Print A4] [Print 80mm] [Back to payment]
```

- A4/80mm toggle changes the preview; both previews use the same document model as the PDF.
- Print buttons generate the PDF, call `receipt_print` with the expected COPY flag and expected reversal state, invalidate the receipt query, and show the print history. A `Conflict` means the receipt changed in another session: the page refetches and asks the administrator to retry. Errors are shown inline; a saved-but-not-opened PDF reports its path.
- Legacy receipts show a warning that the company profile was not captured at payment time; printing is disabled if the frozen company name is empty.

## 7. Constraints

- Money remains integer cents everywhere. Display formatting only divides by 100.
- Every mutation requires an unlocked session. Settings writes and their audits use `write_session`.
- One payment keeps exactly one receipt number. Reversal and reprints never consume or change a number.
- Receipt snapshots and print rows are append-only. No code path updates or deletes them.
- No real customer or company data in source, tests, or Git. Tests use clearly fictional names and a tiny generated PNG.
- Migrations are appended, never edited after release. Migration 0004 runs inside SQLx's transaction.
- Frontend additions: `jspdf` only. Rust additions: `sha2` for logo deduplication; reuse existing base64 helpers.
- No new Tauri plugins or filesystem capabilities. The backend opens the generated PDF through the existing opener plugin.
- All gate commands must pass: `npm run lint`, `npm run format:check`, `npm run build`, `npm test`, `cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo check`, `cargo test`.

## 8. Testing Strategy

### Rust (`src-tauri/tests/receipts.rs`, migration tests)

1. Recording a payment creates a snapshot with company, customer, administrator, total balance after, and ordered allocations.
2. Snapshot immutability: rename the customer, change phone, edit debt descriptions, change company settings/logo, rename the administrator, then re-read; values are unchanged.
3. Company name required: recording without it fails and leaves no payment, allocation, sequence advance, event, audit, or snapshot row.
4. Total balance after payment is correct for a multi-debt payment and excludes cancelled debts.
5. Receipt numbering: consecutive gap-free numbers within a year, a sequence reset for a different payment year, no reuse after reversal, and no advance after a failed payment.
6. Company update validation and audit; logo accepts PNG and JPEG, rejects other magic bytes and >2 MiB, deduplicates identical bytes, keeps old versions after replace/remove, and old receipts keep the old logo.
7. Printing: first record is original, second is COPY, formats are `a4`/`thermal_80mm`, invalid format rejected, expected/actual COPY mismatch is a `Conflict` with no row or file left behind, PDF magic/size validated, file written under `receipts_dir`, and a second original is impossible.
8. Print status race: load a receipt as valid, reverse the payment, then print with `expected_reversed = false`; the command is a `Conflict` and leaves no print row or PDF. The `expected_reversed = true` retry succeeds and produces a REVERSED-marked print state.
9. Reversal: receipt read returns REVERSED data with date, reason, and administrator; snapshot rows unchanged; previously written PDF files are not deleted (documented limitation).
10. Migration backfill: build a pre-M7 database with a payment, apply 0004, and verify snapshots/allocations exist with `backfilled = 1`; new payments still require complete snapshots.
11. Snapshot failure rolls back the payment (e.g. insert source-check violation in a test-only path).

### Frontend

1. `document.ts` tests assert every required A4 and 80mm content field, allocation order, money formatting, ORIGINAL/COPY label, and REVERSED block.
2. `pdf.ts` smoke tests produce non-empty `%PDF-` output and correct page dimensions (A4 210×297, 80mm width 80).
3. `receipts.test.tsx`: renders frozen customer/company values, COPY badge after a print, REVERSED banner, print buttons pass the expected COPY flag and format, disabled printing for legacy blank-company receipts, print history, and error display.
4. Settings tests: company fields load/save, logo upload passes bytes, remove logo, validation messages.
5. Existing payment/settings tests continue to pass; payment tests seed a company name.

### Manual evidence (user-performed)

Real-printer sign-off for A4 and 80mm is a manual step. M7 records the automated evidence and leaves the checklist entry in `TESTING.md` for the user to sign off on the company's printer. No claim of physical printer verification is made from automated tests.

## 9. Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| jsPDF measurement differences between screen preview and PDF | Preview and PDF share one document model; visual spacing is left to the builder; page-size smoke tests pin formats. |
| “Printed” recorded when the dialog is cancelled | Documented as the chosen proxy (generation + system hand-off); no financial effect. COPY marking remains correct and conservative. |
| Large logos bloat the database | 2 MiB hard cap, one row per distinct SHA-256, versions retained only when uploaded. |
| Concurrent first prints both labelled ORIGINAL | `expected_copy` conflict check plus partial unique index. |
| Payment reversed between receipt load and print | `expected_reversed` conflict check re-reads status before writing the PDF; the UI refetches on conflict. |
| Already-generated PDFs still look valid after reversal | Documented non-goal: files and paper cannot be recalled; in-app rendering and future reprints are REVERSED. |
| Legacy backfill lacks company/total values | `backfilled` flag, nullable total, UI warning, and print refusal when company name is empty. |
| Non-Latin company/customer names | Latin-1 font limitation documented as a non-goal; revisit only if the company needs it. |
| Printer driver variance | Manual real-printer sign-off on the company's installed drivers. |

## 10. Documentation and Milestone Bookkeeping

- Update `DATABASE_SCHEMA.md` with the four new tables and constraints.
- Update `DATABASE_MIGRATIONS.md` with migration 0004 and its backfill semantics.
- Update `ARCHITECTURE.md` receipt/settings module and PDF flow (jsPDF + Rust storage/open).
- Update `TESTING.md` with the M7 automated scenarios and the manual printer checklist.
- Update `IMPLEMENTATION_PLAN.md` M7 notes (58mm deferred; company profile delivered).
- Update `README.md` status and `CHANGELOG.md` with the milestone summary.
- Plan lives at `docs/superpowers/plans/2026-12-14-milestone-7-receipts.md` and records execution evidence.

## 11. Rulings Made in This Design (My Calls)

1. **Company name is required before recording a new payment.** A receipt without a company name is not an official document, and snapshots cannot be repaired later. Cost if wrong: every payment test/setup must seed a company name, and first-time users must set it.
2. **Logos are versioned rows in SQLite, not files.** This keeps backups database-only and preserves old receipt logos. Cost if wrong: database size grows by up to 2 MiB per distinct uploaded logo.
3. **A print is recorded when the PDF is generated and handed to the system**, not when paper is confirmed. Cost if wrong: a cancelled print dialog still counts as the original.
4. **Backfilled snapshots are marked `backfilled = 1` with a null total balance and may have an empty company name.** They are development-only; printing is refused if the company name is empty. Cost if wrong: pre-M7 development receipts may be unprintable.
5. **The first print is the only ORIGINAL; reprints are COPY and never create an audit/financial write.** Cost if wrong: print history (not audit history) is the only record of reprints.
6. **Snapshot allocations copy amounts and balances even though `payment_allocations` is immutable.** This keeps the receipt read model self-contained at the cost of duplicated values, protected by a consistency test.
7. **Reversal does not modify snapshot rows.** The REVERSED marker is derived from the append-only reversal record at read/render time. Cost if wrong: receipt rendering must join the reversal.
8. **No 58mm layout in M7.** Matches the approved approach; documented as optional.
9. **Only `jspdf` and `sha2` are added.** No dialog plugin, no filesystem plugin, no new capabilities; the backend opens generated PDFs.
10. **Receipt print history is shown on the receipt screen but is not audited.** The activity log requirements do not list printing, and a print is not a financial mutation.
11. **`receipt_print` takes `expected_reversed` and rejects a stale valid print after reversal.** The alternative was to trust frontend freshness, which would let a second app instance record a valid PDF for a reversed payment. Cost if wrong: the extra parameter and conflict path must be maintained.
12. **Previously generated PDFs are not deleted or invalidated on reversal.** The specification requires reversed receipts to be marked when rendered; it cannot recall saved files or paper. Cost if wrong: an old PDF can be reopened outside the app after a reversal.

## 12. Left to the Builder

- Exact typography, spacing, logo boxes, and line rules for each layout.
- Exact PDF file naming beyond the pattern in §6.5 and cleanup of stale temporary files.
- Query shape and struct names, consistent with existing services.
- Error message wording and inline UI copy.
- Test fixtures, including a tiny in-repo PNG for logo tests (fictional data only).
- Whether to show a “recorded at” timestamp on receipts (payment date is required; recording time is optional).
