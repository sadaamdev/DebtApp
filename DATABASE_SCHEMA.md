# Database Schema

The application uses one local SQLite database. This document defines the tables, constraints, indexes, triggers, and invariants. The authoritative DDL lives in `src-tauri/migrations/0001_initial.sql`; this document explains and constrains it.

Related documents: [ARCHITECTURE.md](ARCHITECTURE.md), [DATABASE_MIGRATIONS.md](DATABASE_MIGRATIONS.md), [FINANCIAL_LOGIC.md](FINANCIAL_LOGIC.md), [BUSINESS_RULES.md](BUSINESS_RULES.md).

## 1. Conventions

| Concern | Rule |
| --- | --- |
| Engine | SQLite, one file in application data (`debt-manager.db`) |
| Journal | WAL |
| Foreign keys | Enforced (`PRAGMA foreign_keys = ON`) |
| Primary keys | UUID v4 stored as `TEXT` |
| Money | `INTEGER` cents. Never `REAL`. |
| Business dates | `TEXT` in `YYYY-MM-DD` (validated with `date(x) = x`) |
| Timestamps | `TEXT` ISO-8601 UTC |
| Booleans | Not stored; status enums are used instead |
| Naming | `snake_case`, plural table names |
| Deletion | Financial and audit rows are never deleted. Application actions use archive, cancel, or reverse. |

## 2. Relationships

```mermaid
erDiagram
  customers ||--o{ debts : owns
  customers ||--o{ payments : makes
  customers ||--o{ financial_events : produces
  debts ||--o{ debt_guarantors : secured_by
  guarantors ||--o{ debt_guarantors : guarantees
  debts ||--o{ payment_allocations : receives
  payments ||--o{ payment_allocations : allocates
  payments ||--o| payment_reversals : reversed_by
  payments ||--o| receipt_snapshots : freezes
  receipt_snapshots ||--o{ receipt_snapshot_allocations : freezes
  payments ||--o{ receipt_prints : printed_as
  company_logos ||--o{ receipt_snapshots : brands
  debts ||--o{ financial_adjustments : adjusted_by
  debts ||--o{ financial_events : produces
  import_batches ||--o{ imported_rows : contains
  import_batches ||--o{ debts : creates
  activity_logs ||--o{ financial_events : logs
```

## 3. Tables

### 3.1 `customers`

Customer master data. Names are not unique; duplicates are allowed and surfaced as warnings.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `name` | TEXT | NOT NULL, non-empty after trim |
| `phone` | TEXT | NULL |
| `phone_normalized` | TEXT | NULL; digits only, used for matching |
| `address` | TEXT | NULL |
| `notes` | TEXT | NULL |
| `status` | TEXT | NOT NULL, `CHECK (status IN ('active','archived'))`, default `active` |
| `archived_at` | TEXT | NULL; ISO-8601 UTC |
| `created_at` | TEXT | NOT NULL, ISO-8601 UTC |
| `updated_at` | TEXT | NOT NULL, ISO-8601 UTC |

Indexes: `idx_customers_name (name)`, `idx_customers_phone_normalized (phone_normalized)`, `idx_customers_status (status)`.

Rules: archiving is blocked when the customer has outstanding balance (D8). Customers are never hard-deleted when financial history exists.

### 3.2 `guarantors`

Guarantor master data. A guarantor is a reference contact, not a liable party.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `name` | TEXT | NOT NULL, non-empty after trim |
| `phone` | TEXT | NULL |
| `phone_normalized` | TEXT | NULL |
| `address` | TEXT | NULL |
| `notes` | TEXT | NULL |
| `status` | TEXT | NOT NULL, `CHECK (status IN ('active','archived'))`, default `active` |
| `archived_at` | TEXT | NULL |
| `created_at` | TEXT | NOT NULL |
| `updated_at` | TEXT | NOT NULL |

Indexes: `idx_guarantors_name (name)`, `idx_guarantors_phone_normalized (phone_normalized)`.

Rules: may be archived at any time (D8). Guarantors are never liable for balances.

### 3.3 `debts`

One debt owed by one customer. `current_balance_cents` is the authoritative outstanding balance and is maintained only by Rust services inside transactions.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `customer_id` | TEXT | NOT NULL, FK `customers(id)` ON DELETE RESTRICT |
| `description` | TEXT | NULL |
| `original_amount_cents` | INTEGER | NOT NULL, `CHECK (original_amount_cents > 0)` |
| `current_balance_cents` | INTEGER | NOT NULL, `CHECK (current_balance_cents >= 0)` |
| `debt_date` | TEXT | NOT NULL, canonical `YYYY-MM-DD` |
| `due_date` | TEXT | NULL; canonical `YYYY-MM-DD`; `CHECK (due_date IS NULL OR due_date >= debt_date)` |
| `status` | TEXT | NOT NULL, `CHECK (status IN ('active','paid','cancelled'))`, default `active` |
| `source_type` | TEXT | NOT NULL, `CHECK (source_type IN ('new','opening_balance','imported'))` |
| `recorded_business_date` | TEXT | NOT NULL, canonical `YYYY-MM-DD`; date the record entered the app |
| `import_batch_id` | TEXT | NULL, FK `import_batches(id)` ON DELETE RESTRICT |
| `notes` | TEXT | NULL |
| `created_at` | TEXT | NOT NULL |
| `updated_at` | TEXT | NOT NULL |

Indexes: `idx_debts_customer (customer_id)`, `idx_debts_status (status)`, `idx_debts_due_date (due_date)`, `idx_debts_customer_status (customer_id, status)`, `idx_debts_date (debt_date)`.

Rules:

- `current_balance_cents` always equals the invariant in §5.
- `original_amount_cents` may be corrected only while no payment allocation has ever existed for the debt (reversed allocations count as existing).
- A debt with active allocations cannot be cancelled.
- No due date means the debt is never overdue.
- Debt rows are never hard-deleted; mistaken records are corrected or cancelled with recorded adjustments.

### 3.4 `debt_guarantors`

Many-to-many link between debts and guarantors (zero or more guarantors per debt).

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `debt_id` | TEXT | NOT NULL, FK `debts(id)` ON DELETE RESTRICT |
| `guarantor_id` | TEXT | NOT NULL, FK `guarantors(id)` ON DELETE RESTRICT |
| `created_at` | TEXT | NOT NULL |
| PK | — | `(debt_id, guarantor_id)` |

Index: `idx_debt_guarantors_guarantor (guarantor_id)`.

### 3.5 `payments`

One payment received from one customer. A payment may cover multiple debts through allocations.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `request_id` | TEXT | NOT NULL, UNIQUE; idempotency key |
| `customer_id` | TEXT | NOT NULL, FK `customers(id)` ON DELETE RESTRICT |
| `payment_date` | TEXT | NOT NULL, canonical `YYYY-MM-DD` |
| `amount_cents` | INTEGER | NOT NULL, `CHECK (amount_cents > 0)` |
| `method` | TEXT | NOT NULL, `CHECK (method IN ('cash','evc_plus','sahal','premier_wallet','bank_transfer','other'))`; `other` requires a reference (D7) |
| `reference` | TEXT | NULL; required when `method = 'other'` (D7) |
| `notes` | TEXT | NULL |
| `receipt_number` | TEXT | NULL, UNIQUE |
| `source_type` | TEXT | NOT NULL, `CHECK (source_type IN ('new','imported'))` |
| `status` | TEXT | NOT NULL, `CHECK (status IN ('valid','reversed'))`, default `valid` |
| `reversed_at` | TEXT | NULL |
| `created_at` | TEXT | NOT NULL |
| `updated_at` | TEXT | NOT NULL |

Table check:

```sql
CHECK (method <> 'other' OR (reference IS NOT NULL AND length(trim(reference)) > 0))
CHECK (
  (source_type = 'new'      AND receipt_number IS NOT NULL) OR
  (source_type = 'imported' AND receipt_number IS NULL)
)
```

This enforces: every new payment has a receipt number; imported payments never consume receipt numbers.

Indexes: `idx_payments_customer (customer_id)`, `idx_payments_date (payment_date)`, `idx_payments_status (status)`, unique `idx_payments_receipt (receipt_number)`, unique `idx_payments_request (request_id)`.

Rules:

- Payments are never deleted.
- A payment is corrected only by reversing the whole payment once, with a reason.
- Amount, date, method, reference, customer, receipt number, and source type are immutable after insert.
- Only `status`, `reversed_at`, and `updated_at` may change.

### 3.6 `payment_allocations`

How a payment is applied to debts. One row per covered debt.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `payment_id` | TEXT | NOT NULL, FK `payments(id)` ON DELETE RESTRICT |
| `debt_id` | TEXT | NOT NULL, FK `debts(id)` ON DELETE RESTRICT |
| `amount_cents` | INTEGER | NOT NULL, `CHECK (amount_cents > 0)` |
| `previous_balance_cents` | INTEGER | NOT NULL, `CHECK (previous_balance_cents >= 0)` |
| `new_balance_cents` | INTEGER | NOT NULL, `CHECK (new_balance_cents >= 0)` |
| `created_at` | TEXT | NOT NULL |
| Unique | — | `(payment_id, debt_id)` |
| Check | — | `CHECK (new_balance_cents = previous_balance_cents - amount_cents)` |

Index: `idx_allocations_debt (debt_id)`.

Allocations are immutable. Reversal restores balances through recorded reversal events; it does not edit or delete allocation rows.

### 3.7 `payment_reversals`

One reversal per payment.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `payment_id` | TEXT | NOT NULL, UNIQUE, FK `payments(id)` ON DELETE RESTRICT |
| `reason` | TEXT | NOT NULL, non-empty after trim |
| `reversed_business_date` | TEXT | NOT NULL, canonical `YYYY-MM-DD` |
| `administrator` | TEXT | NOT NULL; snapshotted display name |
| `created_at` | TEXT | NOT NULL |

Reversal rows are immutable. A second reversal for the same payment is rejected by the unique constraint and by service validation.

### 3.8 `financial_adjustments`

Recorded increases, decreases, or original-amount corrections to a debt, with before/after balances.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `debt_id` | TEXT | NOT NULL, FK `debts(id)` ON DELETE RESTRICT |
| `type` | TEXT | NOT NULL, `CHECK (type IN ('increase','decrease','original_amount_correction'))` |
| `amount_cents` | INTEGER | NOT NULL, `CHECK (amount_cents <> 0)`; positive for increase/decrease, signed for original_amount_correction |
| `reason` | TEXT | NOT NULL, non-empty after trim |
| `previous_balance_cents` | INTEGER | NOT NULL, `CHECK (previous_balance_cents >= 0)` |
| `new_balance_cents` | INTEGER | NOT NULL, `CHECK (new_balance_cents >= 0)` |
| `administrator` | TEXT | NOT NULL |
| `business_date` | TEXT | NOT NULL, canonical `YYYY-MM-DD` |
| `created_at` | TEXT | NOT NULL |
| Check | — | `CHECK ((type = 'increase' AND amount_cents > 0 AND new_balance_cents = previous_balance_cents + amount_cents) OR (type = 'decrease' AND amount_cents > 0 AND new_balance_cents = previous_balance_cents - amount_cents) OR (type = 'original_amount_correction' AND new_balance_cents = previous_balance_cents + amount_cents))` |

Indexes: `idx_adjustments_debt (debt_id)`, `idx_adjustments_date (business_date)`.

Rules:

- Every adjustment records reason, administrator, business date, and both balances.
- A decrease may not take the balance below the amount already paid.
- An original-amount correction is allowed only while the debt has never had any allocation, including reversed allocations. It updates `debts.original_amount_cents` in place and stores a signed delta here; the correction row is history and is excluded from the charged-amount sum to avoid double counting.
- Adjustments are immutable.

### 3.9 `financial_events`

Append-only balance history per debt. One row per balance-changing effect.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `customer_id` | TEXT | NOT NULL, FK `customers(id)` ON DELETE RESTRICT |
| `debt_id` | TEXT | NOT NULL, FK `debts(id)` ON DELETE RESTRICT |
| `payment_id` | TEXT | NULL, FK `payments(id)` ON DELETE RESTRICT |
| `event_type` | TEXT | NOT NULL, `CHECK (event_type IN ('debt_created','adjustment_increase','adjustment_decrease','payment_allocated','payment_reversed','debt_cancelled','imported_debt','imported_payment'))` |
| `balance_effect_cents` | INTEGER | NOT NULL; signed (negative reduces the debt) |
| `balance_before_cents` | INTEGER | NOT NULL, `CHECK (balance_before_cents >= 0)` |
| `balance_after_cents` | INTEGER | NOT NULL, `CHECK (balance_after_cents >= 0)` |
| `business_date` | TEXT | NOT NULL, canonical `YYYY-MM-DD` |
| `occurred_at` | TEXT | NOT NULL, ISO-8601 UTC |
| `reference_type` | TEXT | NULL (`payment`, `adjustment`, `import_batch`) |
| `reference_id` | TEXT | NULL |
| `activity_log_id` | TEXT | NOT NULL, FK `activity_logs(id)` ON DELETE RESTRICT |
| Check | — | `CHECK (balance_after_cents = balance_before_cents + balance_effect_cents)` |

Indexes: `idx_events_debt (debt_id)`, `idx_events_customer (customer_id)`, `idx_events_date (business_date)`.

### 3.10 `activity_logs`

Append-only audit trail. Every financial operation and every security-relevant action writes one row.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `action` | TEXT | NOT NULL; for example `payment.recorded`, `payment.reversed`, `debt.adjusted` |
| `entity_type` | TEXT | NOT NULL; for example `customer`, `debt`, `payment` |
| `entity_id` | TEXT | NULL |
| `administrator` | TEXT | NOT NULL; snapshotted display name |
| `details_json` | TEXT | NOT NULL, default `'{}'`; no secrets |
| `business_date` | TEXT | NOT NULL, canonical `YYYY-MM-DD` |
| `created_at` | TEXT | NOT NULL, ISO-8601 UTC |

Indexes: `idx_audit_created (created_at)`, `idx_audit_entity (entity_type, entity_id)`.

### 3.11 `import_batches`

One row per committed import file.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `file_name` | TEXT | NOT NULL |
| `file_sha256` | TEXT | NOT NULL, UNIQUE (D6) |
| `file_size_bytes` | INTEGER | NOT NULL, `CHECK (file_size_bytes >= 0)` |
| `method` | TEXT | NOT NULL, `CHECK (method IN ('opening_balance','known_history'))` |
| `status` | TEXT | NOT NULL, `CHECK (status IN ('completed','failed'))` |
| `rows_total` | INTEGER | NOT NULL, `CHECK (rows_total >= 0)` |
| `rows_imported` | INTEGER | NOT NULL, `CHECK (rows_imported >= 0)` |
| `rows_failed` | INTEGER | NOT NULL, `CHECK (rows_failed >= 0)` |
| `summary_json` | TEXT | NOT NULL |
| `import_date` | TEXT | NOT NULL, canonical `YYYY-MM-DD` |
| `created_at` | TEXT | NOT NULL |

Indexes: unique `idx_import_batches_sha (file_sha256)`, `idx_import_batches_date (import_date)`.

Invalid files never reach this table because validation blocks commit. A failed transaction leaves no batch row.

Milestone 8 populates this table from `import_commit`; it requires no schema change. The batch row is inserted inside the same transaction as its customers, debts, payments, events, and audit entry, and `summary_json` carries the counts and cent totals shown in import history.

### 3.12 `imported_rows`

Row-level traceability and duplicate protection.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `import_batch_id` | TEXT | NOT NULL, FK `import_batches(id)` ON DELETE RESTRICT |
| `row_number` | INTEGER | NOT NULL, `CHECK (row_number > 0)` |
| `row_hash` | TEXT | NOT NULL, UNIQUE (global; D6) |
| `customer_id` | TEXT | NULL, FK `customers(id)` ON DELETE RESTRICT |
| `debt_id` | TEXT | NULL, FK `debts(id)` ON DELETE RESTRICT |
| `payment_id` | TEXT | NULL, FK `payments(id)` ON DELETE RESTRICT |
| `created_at` | TEXT | NOT NULL |
| Unique | — | `(import_batch_id, row_number)` |

Milestone 8 writes one row per source data row during the same commit, resolving `customer_id`, `debt_id`, and `payment_id` to the inserted records. The global unique `row_hash` blocks re-import of a normalized row even when the file bytes change or the file is renamed. No schema change was needed for M8.

### 3.13 `receipt_sequences`

Yearly receipt counters for `RCPT-{YYYY}-{NNNNNN}` (D1).

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `year` | INTEGER | PK |
| `last_value` | INTEGER | NOT NULL, `CHECK (last_value >= 0)`, default 0 |
| `updated_at` | TEXT | NOT NULL |

Advance rule (inside the payment transaction):

```sql
INSERT INTO receipt_sequences (year, last_value, updated_at)
VALUES (?1, 1, ?2)
ON CONFLICT (year) DO UPDATE
SET last_value = last_value + 1, updated_at = excluded.updated_at
RETURNING last_value;
```

### 3.14 `admin_credentials`

Single-row table (`id = 1`). Created during first-run setup.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | INTEGER | PK, `CHECK (id = 1)` |
| `password_hash` | TEXT | NOT NULL; Argon2id PHC string |
| `recovery_code_hash` | TEXT | NOT NULL; Argon2id PHC string |
| `recovery_code_created_at` | TEXT | NOT NULL |
| `display_name` | TEXT | NOT NULL, default `Administrator` (D14) |
| `failed_attempts` | INTEGER | NOT NULL, default 0, `CHECK (failed_attempts >= 0)` |
| `locked_until` | TEXT | NULL; ISO-8601 UTC |
| `password_changed_at` | TEXT | NOT NULL |
| `created_at` | TEXT | NOT NULL |
| `updated_at` | TEXT | NOT NULL |

### 3.15 `app_settings`

Key-value settings, including company details, logo path, backup folder, and preferences.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `key` | TEXT | PK |
| `value` | TEXT | NOT NULL |
| `updated_at` | TEXT | NOT NULL |

Known keys (extended only by migration or documented code change): `company.name`, `company.address`, `company.phone`, `company.logo_id`, `backup.folder`, `backup.auto_enabled`, `backup.last_verified_at`, `session.inactivity_minutes`.

No financial data is stored in `app_settings`.

### 3.16 `company_logos`

Append-only logo versions. A logo row is never updated or deleted, so receipts frozen against an older version remain renderable.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `sha256` | TEXT | NOT NULL, UNIQUE; lowercase hex SHA-256 of `bytes` |
| `mime_type` | TEXT | NOT NULL, `CHECK (mime_type IN ('image/png','image/jpeg'))` |
| `bytes` | BLOB | NOT NULL, `CHECK (length(bytes) BETWEEN 1 AND 2097152)` |
| `created_at` | TEXT | NOT NULL |

Logo type is sniffed from magic bytes; the file extension is ignored. Identical bytes are stored once.

### 3.17 `receipt_snapshots`

Frozen receipt header values, one row per receipt-generating (`source_type = 'new'`) payment.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `payment_id` | TEXT | PK, FK `payments(id)` ON DELETE RESTRICT |
| `company_name` | TEXT | NOT NULL; trimmed company name at payment time |
| `company_address` | TEXT | NULL |
| `company_phone` | TEXT | NULL |
| `company_logo_id` | TEXT | NULL, FK `company_logos(id)` ON DELETE RESTRICT |
| `customer_name` | TEXT | NOT NULL |
| `customer_phone` | TEXT | NULL |
| `administrator` | TEXT | NOT NULL; display name at payment time |
| `total_balance_after_cents` | INTEGER | NULL, `CHECK (total_balance_after_cents IS NULL OR total_balance_after_cents >= 0)` |
| `backfilled` | INTEGER | NOT NULL DEFAULT 0, `CHECK (backfilled IN (0,1))` |
| `created_at` | TEXT | NOT NULL |

Table check: `(backfilled = 1 OR (length(trim(company_name)) > 0 AND total_balance_after_cents IS NOT NULL))`. New snapshots always have a company name and total; pre-M7 backfills may not.

Insert-only trigger `trg_receipt_snapshots_new_only` rejects rows unless the payment has `source_type = 'new'`. Editing company, customer, or administrator details never edits an existing snapshot.

### 3.18 `receipt_snapshot_allocations`

Frozen per-debt allocation detail copied from `payment_allocations` at payment time.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK; same id as the payment allocation |
| `payment_id` | TEXT | NOT NULL, FK `receipt_snapshots(payment_id)` ON DELETE RESTRICT |
| `debt_id` | TEXT | NOT NULL, FK `debts(id)` ON DELETE RESTRICT |
| `description` | TEXT | NULL; frozen debt description |
| `debt_date` | TEXT | NOT NULL, canonical `YYYY-MM-DD` |
| `amount_cents` | INTEGER | NOT NULL, `CHECK (amount_cents > 0)` |
| `previous_balance_cents` | INTEGER | NOT NULL, `CHECK (previous_balance_cents >= 0)` |
| `new_balance_cents` | INTEGER | NOT NULL, `CHECK (new_balance_cents >= 0)` |
| `sequence` | INTEGER | NOT NULL, `CHECK (sequence >= 0)`; 0-based display order |
| `created_at` | TEXT | NOT NULL |
| Unique | — | `(payment_id, debt_id)`, `(payment_id, sequence)` |
| Check | — | `CHECK (new_balance_cents = previous_balance_cents - amount_cents)` |

### 3.19 `receipt_prints`

Append-only record of generated receipt PDFs. The first print is the original; every later print is a copy.

| Column | Type | Constraints / Notes |
| --- | --- | --- |
| `id` | TEXT | PK, UUID |
| `payment_id` | TEXT | NOT NULL, FK `payments(id)` ON DELETE RESTRICT |
| `format` | TEXT | NOT NULL, `CHECK (format IN ('a4','thermal_80mm'))` |
| `is_copy` | INTEGER | NOT NULL, `CHECK (is_copy IN (0,1))` |
| `file_name` | TEXT | NOT NULL; file name under the receipts directory |
| `printed_at` | TEXT | NOT NULL |

Indexes: `idx_receipt_prints_payment (payment_id, printed_at)`, unique partial `idx_receipt_prints_original (payment_id) WHERE is_copy = 0`. The partial index guarantees at most one original per payment. A row is written only after the PDF file is on disk; failed writes are cleaned up and leave no row.

## 4. Triggers and Immutability

The initial migration creates the following triggers. All raise `ABORT` and therefore roll back the transaction.

| Trigger | Table | Effect |
| --- | --- | --- |
| `trg_activity_logs_no_update` / `_no_delete` | `activity_logs` | Reject any update or delete |
| `trg_financial_events_no_update` / `_no_delete` | `financial_events` | Reject any update or delete |
| `trg_adjustments_no_update` / `_no_delete` | `financial_adjustments` | Reject any update or delete |
| `trg_reversals_no_update` / `_no_delete` | `payment_reversals` | Reject any update or delete |
| `trg_allocations_no_update` / `_no_delete` | `payment_allocations` | Reject any update or delete |
| `trg_payments_no_delete` | `payments` | Reject delete |
| `trg_payments_guard_update` | `payments` | Allow only `status` (`valid` to `reversed`, once), `reversed_at`, `updated_at`. Reject changes to amount, date, method, reference, notes, receipt number, customer, request id, source type. Reject un-reversing. |
| `trg_debts_no_delete` | `debts` | Reject delete; debts are cancelled, never deleted |
| `trg_debts_guard_original_amount` | `debts` | Reject `original_amount_cents` change when any allocation exists (including reversed) |
| `trg_debts_cancel_guard` | `debts` | Reject transition to `cancelled` while a valid allocation exists |
| `trg_customers_no_delete_guard` | `customers` | Reject delete when debts or payments exist |
| `trg_guarantors_no_delete_guard` | `guarantors` | Reject delete when attached to a debt |
| `trg_import_batches_no_delete` | `import_batches` | Reject delete |
| `trg_imported_rows_no_update` / `_no_delete` | `imported_rows` | Reject any update or delete |
| `trg_receipt_sequences_no_decrease` | `receipt_sequences` | Reject `last_value` decrease |
| `trg_company_logos_no_update` / `_no_delete` | `company_logos` | Reject any update or delete |
| `trg_receipt_snapshots_no_update` / `_no_delete` | `receipt_snapshots` | Reject any update or delete |
| `trg_receipt_snapshot_allocations_no_update` / `_no_delete` | `receipt_snapshot_allocations` | Reject any update or delete |
| `trg_receipt_prints_no_update` / `_no_delete` | `receipt_prints` | Reject any update or delete |
| `trg_receipt_snapshots_new_only` | `receipt_snapshots` | Reject insert unless the payment has `source_type = 'new'` |

The service layer enforces the remaining rules (for example, a decrease adjustment may not drop the balance below paid, and a customer with outstanding balance cannot be archived). Triggers are defense in depth.

## 5. Balance Invariant

For every debt, the stored balance must equal:

```text
original_amount
+ sum(increase adjustments) - sum(decrease adjustments)
- sum(allocations of valid, non-reversed payments)
```

`original_amount_correction` rows contribute zero to the adjustment sum because `original_amount_cents` already contains the corrected value. Including them would double count the correction.

Verification query (must return zero rows):

```sql
SELECT d.id
FROM debts AS d
WHERE d.current_balance_cents <> (
  d.original_amount_cents
  + COALESCE((
      SELECT SUM(CASE fa.type
                   WHEN 'increase' THEN fa.amount_cents
                   WHEN 'decrease' THEN -fa.amount_cents
                   ELSE 0
                 END)
      FROM financial_adjustments AS fa
      WHERE fa.debt_id = d.id
    ), 0)
  - COALESCE((
      SELECT SUM(pa.amount_cents)
      FROM payment_allocations AS pa
      JOIN payments AS p ON p.id = pa.payment_id
      WHERE pa.debt_id = d.id
        AND p.status = 'valid'
    ), 0)
);
```

Status consistency (must return zero rows):

```sql
SELECT id FROM debts
WHERE status <> 'cancelled'
  AND ((status = 'paid' AND current_balance_cents <> 0)
    OR (status = 'active' AND current_balance_cents = 0));
```

Both checks run inside every financial transaction before commit, and in database diagnostics.

## 6. Seed Data

The initial migration creates schema only. It inserts no customers, debts, payments, credentials, or settings values. The first-run setup writes the single `admin_credentials` row. Defaults for optional settings are applied by code when a key is absent.
