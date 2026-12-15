# Database Migrations

This document defines how the SQLite schema evolves. Migrations protect existing financial history; they are never rewritten after release.

Related documents: [DATABASE_SCHEMA.md](DATABASE_SCHEMA.md), [ARCHITECTURE.md](ARCHITECTURE.md), [BACKUP_AND_RESTORE.md](BACKUP_AND_RESTORE.md).

## 1. Location and Tooling

- Migrations live in `src-tauri/migrations/`.
- Files are embedded in the binary with `sqlx::migrate!("./migrations")`.
- SQLx records applied migrations and checksums in `_sqlx_migrations`.
- Migrations run at application startup, before any command is accepted.
- A migration failure blocks normal use and shows a clear error. The app never continues on a partially migrated database.

## 2. Naming and Order

```text
0001_initial.sql
0002_<short_description>.sql
0003_<short_description>.sql
```

- Four-digit zero-padded sequence, then a short snake_case description.
- Order is determined by the numeric prefix, not by filename sorting alone.
- The schema version is the highest successfully applied migration number.

## 3. Rules

1. Forward-only. There are no down migrations.
2. Applied migration files are immutable. Never edit a released migration; add a new one.
3. Each migration is transactional. If any statement fails, the database stays at the previous version.
4. Migrations must be safe on existing data. Backfill and transformation logic is explicit.
5. Financial history is never silently destroyed. Dropping or rewriting columns that hold financial data requires explicit approval and a verified backup first.
6. No seed data for customers, debts, payments, or credentials.
7. Every schema change updates `DATABASE_SCHEMA.md` and its relevant triggers/invariants in the same change.
8. Schema changes that affect backups are reflected in the backup compatibility rules.
9. Tests must cover both a fresh database and an upgrade path from the previous released schema.

## 4. Initial Migration (`0001_initial.sql`)

The initial migration creates the complete version 1 schema in one transaction:

- Tables: `customers`, `guarantors`, `debts`, `debt_guarantors`, `payments`, `payment_allocations`, `payment_reversals`, `financial_adjustments`, `financial_events`, `activity_logs`, `import_batches`, `imported_rows`, `receipt_sequences`, `admin_credentials`, `app_settings`.
- All primary keys, foreign keys, CHECK constraints, and unique constraints.
- All indexes listed in [DATABASE_SCHEMA.md](DATABASE_SCHEMA.md).
- All immutability and guard triggers.
- No data rows.

The migration uses `STRICT` tables unless a documented exception is required. Date-format checks use `date(value) = value` to enforce canonical `YYYY-MM-DD`.

### Migration 0002 (`0002_original_amount_correction.sql`)

Adds `original_amount_correction` to `financial_adjustments.type`, allows signed non-zero correction amounts, and rebuilds the table while preserving existing rows, indexes, and immutability triggers. Correction rows are history only: `debts.original_amount_cents` stores the corrected value, so the balance invariant excludes correction rows. Covered by `src-tauri/tests/migrations.rs` with a v1 schema containing an existing adjustment row.

### Migration 0003 (`0003_company_payment_methods.sql`)

Expands `payments.method` to the company methods (`cash`, `evc_plus`, `sahal`, `premier_wallet`, `bank_transfer`, `other`) and rebuilds `payments` while preserving standalone payment rows, indexes, and triggers. SQLite cannot disable foreign keys inside the SQLx migration transaction, so the migration first drops the four triggers that reference `payments`, copies the rows, drops and renames the table, then recreates the five indexes and four triggers. No released database has payment allocations or reversals because Milestone 6 is the first payment-writing milestone; a hand-edited database with child rows aborts on the foreign-key check instead of losing history. Covered by `src-tauri/tests/migrations.rs` with a v1 schema containing a standalone imported payment.

### Migration 0004 (`0004_receipt_snapshots.sql`)

Adds `company_logos`, `receipt_snapshots`, `receipt_snapshot_allocations`, and `receipt_prints`, including their checks, foreign keys, indexes, append-only triggers, and the `trg_receipt_snapshots_new_only` guard.

Best-effort backfill: one snapshot per existing `source_type = 'new'` payment using the current company settings, customer name/phone, and administrator display name. Backfilled snapshots have `total_balance_after_cents = NULL` and `backfilled = 1`; allocations copy each payment allocation with the current debt description/date and a 0-based sequence. Pre-M7 values were never frozen, so backfilled receipts show a legacy warning and refuse printing until the company name is set. No `company_logos` rows can exist before this migration, so `company_logo_id` is `NULL` for all backfilled rows. Covered by `src-tauri/tests/migrations.rs` with a v3 schema containing a new payment, its allocation, and company settings.

### Milestone 8 (no migration)

Import uses the `import_batches` and `imported_rows` tables created by `0001_initial.sql`, together with the existing customer, guarantor, debt, payment, event, and audit tables. No migration is added, so the next migration number remains `0005`. M8 batch and row population is transactional and covered by `src-tauri/tests/imports.rs`.

## 5. Startup Sequence

1. Open the SQLite pool with the configured pragmas (`WAL`, `foreign_keys = ON`, `busy_timeout`, `synchronous = FULL`).
2. Run embedded migrations.
3. If migrations fail: close the pool, show an error with the failing version, and do not accept commands.
4. If migrations succeed: continue to the lock screen or first-run setup.
5. Record the current schema version for backup headers and diagnostics.

## 6. Compatibility With Backups

- The backup header records the schema version of the database at backup time.
- Restore rejects a backup whose schema version is newer than the running application.
- A backup with an older schema version may be restored; after restore, the normal migration runner upgrades it to the current version. A safety backup of the current database is created before any replacement.
- Restore never downgrades a database and never runs unknown migrations.

See [BACKUP_AND_RESTORE.md](BACKUP_AND_RESTORE.md) for the full restore flow.

## 7. Destructive or Breaking Changes

A change is destructive when it drops or rewrites a table/column containing business data, changes a financial meaning, or invalidates existing receipts.

Requirements before merging such a change:

1. Explicit approval recorded in the change description.
2. A verified backup of representative data.
3. A documented forward transformation with tests on real-shaped data.
4. Confirmation that reports and balances remain correct after migration.
5. Release notes call out the change.

## 8. Testing Migrations

Automated tests:

- Create an empty temporary database and run all migrations; expect success and the expected schema version.
- Run the full backend test suite against the migrated schema.
- Apply the previous released schema, insert representative rows, run the new migration, and verify data, constraints, and the balance invariant.
- Re-run migrations on an already current database; expect no changes and no errors.
- Verify the embedded checksums match the released files.

Manual checks for schema changes that affect financial data:

- Record a payment before upgrade, upgrade, verify balance and receipt data.
- Reverse a payment before upgrade, upgrade, verify reversal and balances.
- Restore a pre-upgrade backup in a current build and verify the automatic upgrade.

## 9. Rollback Policy

- There is no down migration.
- To undo a bad release, restore the verified pre-upgrade backup taken before the upgrade, or ship a new forward migration that fixes the issue.
- Never edit `_sqlx_migrations` by hand.

## 10. Template for a New Migration

```sql
-- 000N_short_description.sql
-- Purpose: <one paragraph>
-- Data impact: <none | backfill | transformation>
-- Requires backup: <yes | no>

BEGIN;

-- schema changes here

COMMIT;
```

SQLx already wraps each migration in a transaction; the explicit `BEGIN`/`COMMIT` is optional but documents intent. Do not mix DDL and long-running data operations without a size assessment; if a data backfill is large, split it into a separate, tested migration step.

## 11. Current Version History

| Version | File | Summary |
| --- | --- | --- |
| 1 | `0001_initial.sql` | Initial schema, constraints, indexes, triggers, invariant support |
| 2 | `0002_original_amount_correction.sql` | Original-amount correction adjustments |
| 3 | `0003_company_payment_methods.sql` | Company payment methods and conditional references |
| 4 | `0004_receipt_snapshots.sql` | Receipt snapshots, company logo versions, print history, backfill |
