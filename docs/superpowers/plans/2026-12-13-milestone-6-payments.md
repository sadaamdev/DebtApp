# Milestone 6 — Payments Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Deliver authoritative payment recording and whole-payment reversal: oldest-first allocation with editable targets, exact-cent accounting, unique receipt numbers, `request_id` idempotency, and atomic audit/event history.

**Architecture:** A Rust payments service owns every validation, receipt number, allocation, debt balance update, financial event, reversal, and audit entry inside one `db.write_session` transaction. Tauri commands stay thin and session-protected. React asks the backend for oldest-first allocation suggestions, lets the administrator edit amounts, and displays backend results; the backend recomputes every cap and rejects stale or hand-crafted input.

**Tech Stack:** Rust, SQLx/SQLite, Tauri v2, React 19, TanStack Query, React Router, Vitest + React Testing Library.

**Spec:** `IMPLEMENTATION_PLAN.md` (Milestone 6), `REQUIREMENTS.md` FR-6/FR-8, `BUSINESS_RULES.md` §§Payments, Receipts, `DATABASE_SCHEMA.md` §§3.5–3.7, 3.9–3.10, 3.13, 4–5, `FINANCIAL_LOGIC.md` §§Payment Allocation, Payment Reversal, Receipt Numbering, Business Dates, Idempotency, Mandatory Test Vectors, `TESTING.md` tests 1–7, 9, 12, 13 and §6, `Debt.md` §§3.5, 4.2, 11, 12, `ARCHITECTURE.md` §§8.1, 8.3, D1, D7.

## Decided Design

1. **Company payment methods.** The database currently allows only `cash`, `bank_transfer`, and `other`. The company uses Cash, EVC Plus, Sahal, Premier Wallet, Bank Transfer, and Other. Migration 0003 expands the `payments.method` check to `('cash','evc_plus','sahal','premier_wallet','bank_transfer','other')`. "Other" still requires a non-empty reference.
2. **Receipt numbers are reserved in M6.** The shipped schema requires every `source_type = 'new'` payment to carry a non-null `receipt_number`. M6 therefore allocates `RCPT-{YYYY}-{NNNNNN}` inside the payment transaction. M7 still owns receipt content, A4/80mm layouts, PDF generation, printing, COPY, and REVERSED rendering; it re-verifies numbering during its own gate.
3. **Receipt year comes from the payment date.** A payment dated 2025-12-31 takes the 2025 yearly sequence even when recorded later. This matches the receipt's displayed date and keeps each year's numbering gap-free.
4. **Explicit allocations, backend suggestions.** `payment_suggest_allocations` returns eligible debts ordered by `debt_date`, `created_at`, `id` with a greedy suggested amount. The form may edit those amounts; `payment_record` validates the submitted allocations exactly and never trusts a client balance.
5. **Idempotency is payload-aware.** A repeated `request_id` with the same canonical payment and allocations returns the recorded payment without writing or consuming another receipt number. Reusing a `request_id` with different payment details is a `Conflict`.
6. **Allocation events use the payment date.** `payment_allocated` financial events carry the payment's business date, not the recording date, so history and later reports agree. Reversal events carry the reversal business date.
7. **Migration 0003 rebuilds `payments` once.** SQLx runs SQLite migrations inside a transaction, so foreign keys cannot be disabled mid-migration. The migration drops the four triggers that reference `payments`, copies any standalone payment rows into the new table, and recreates the indexes and triggers. Referenced payment rows make the migration abort rather than lose history; this cannot occur in a released database because M6 is the first payment-writing milestone.

## Global Constraints

- Money is integer cents (USD). Floating point is never used on financial paths; only display/input formatting may divide by 100.
- Every mutation requires an unlocked session and runs in one `db.write_session` transaction with its audit entry and financial events. The balance/status invariant runs before commit.
- Payments are never deleted or edited. Only `status`, `reversed_at`, and `updated_at` may change, through the guarded reversal transition.
- `payment_date` is required, canonical `YYYY-MM-DD`, not in the future, and not before the debt date of any covered debt.
- Amount must be `> 0`. Every allocation must be `> 0`, target a non-cancelled debt owned by the same customer with balance `> 0`, not exceed that debt's current balance, and appear once per payment. Allocations must sum exactly to the payment amount.
- The payment amount must not exceed the customer's total outstanding balance across non-cancelled debts at recording time.
- Default allocation order is `debt_date`, then `created_at`, then `id`.
- Methods are `cash`, `evc_plus`, `sahal`, `premier_wallet`, `bank_transfer`, `other`. "Other" requires a non-empty reference.
- `payments.request_id` is unique. A duplicate with the same payload returns the existing result; a duplicate with different details is rejected.
- Receipt numbers are `RCPT-{YYYY}-{NNNNNN}`, yearly, gap-free, never reused, and reserved with `UPDATE ... RETURNING` inside the payment transaction. New payments require a number; imported payments never consume one.
- A payment is reversed as a whole, at most once, with a required reason. Reversal restores every allocated balance, recalculates status, writes one `payment_reversals` row, `payment_reversed` events, and one audit entry in the same transaction.
- A zero debt balance means status `paid`; a positive balance means `active`. Reversed payments no longer count as paid.
- `npm run lint`, `npm run format:check`, `npm run build`, `npm test`, `cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo check`, and `cargo test` must pass.
- No real customer data appears in source code, tests, or Git.

## File Structure

**Backend**
- Create `src-tauri/migrations/0003_company_payment_methods.sql` — expand the payment-method check and restore dependent triggers.
- Create `src-tauri/src/services/payments.rs` — payment read models, allocation suggestions, recording, receipt numbering, idempotency, reversal.
- Modify `src-tauri/src/services/mod.rs` — export the payments service.
- Create `src-tauri/src/commands/payments.rs` — thin Tauri handlers.
- Modify `src-tauri/src/commands/mod.rs` and `src-tauri/src/lib.rs` — register handlers.
- Create `src-tauri/tests/payments.rs` — integration tests 1–7, 9, 12, 13, rollback, concurrency, and read models.
- Modify `src-tauri/tests/migrations.rs` — migration 0003 upgrade test.

**Frontend**
- Create `src/features/payments/api.ts` — types, query keys, IPC methods, method labels, request-ID helper.
- Create `src/features/payments/PaymentsPage.tsx` — searchable/filterable payment history.
- Create `src/features/payments/PaymentFormPage.tsx` — record form with auto-allocation and editable amounts.
- Create `src/features/payments/PaymentProfilePage.tsx` — receipt metadata, allocations, and reversal.
- Create `src/features/payments/payments.test.tsx` — payment list, form, profile, and reversal tests.
- Modify `src/features/contacts/StatusBadge.tsx` — style `valid` and `reversed`.
- Modify `src/features/customers/CustomerProfilePage.tsx` and the existing customer profile test — "Record payment" link.
- Modify `src/app/router.tsx` — replace the `/payments` placeholder with the list, new, and profile routes.

**Documentation**
- Modify `DATABASE_SCHEMA.md`, `BUSINESS_RULES.md`, `DATABASE_MIGRATIONS.md`, `FINANCIAL_LOGIC.md`, `IMPLEMENTATION_PLAN.md`, `README.md`, `CHANGELOG.md`.
- Update this plan's checkboxes and execution evidence.

---

### Task 1: Migration 0003 — company payment methods

**Files:**
- Create: `src-tauri/migrations/0003_company_payment_methods.sql`
- Modify: `src-tauri/tests/migrations.rs`
- Modify: `DATABASE_SCHEMA.md`, `BUSINESS_RULES.md`, `DATABASE_MIGRATIONS.md`

**Interfaces:**
- Method slugs: `cash`, `evc_plus`, `sahal`, `premier_wallet`, `bank_transfer`, `other`.
- Recreated triggers: `trg_payments_no_delete`, `trg_payments_guard_update`, `trg_customers_no_delete_guard`, `trg_debts_cancel_guard`.
- Recreated indexes: `idx_payments_customer`, `idx_payments_date`, `idx_payments_status`, `idx_payments_receipt`, `idx_payments_request`.

- [x] **Step 1: Write the failing migration test**

Add to `src-tauri/tests/migrations.rs`:

```rust
#[tokio::test]
async fn migration_0003_expands_payment_methods_and_restores_guards()
```

Using `v1_pool()`, insert a customer and one standalone imported payment (`pay-old`, method `cash`, receipt `NULL`). Apply `0003_company_payment_methods.sql` inside `BEGIN IMMEDIATE` / `COMMIT` so the test exercises the same transactional conditions as the startup migrator.

Assert:
- `pay-old` still exists with its original amount and method.
- Inserting imported payments with methods `evc_plus`, `sahal`, and `premier_wallet` succeeds.
- Inserting method `card` fails.
- Inserting method `other` with a null reference fails.
- Inserting a `source_type = 'new'` payment with a null receipt fails.
- `DELETE FROM payments` and `UPDATE payments SET amount_cents = ...` are blocked.
- `DELETE FROM customers` is blocked while the customer has a payment.
- The five payment indexes and all four triggers exist in `sqlite_master`.

- [x] **Step 2: Run the test to confirm failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test migrations migration_0003`
Expected: compile failure because migration 0003 does not exist.

- [x] **Step 3: Create migration 0003**

The migration runs inside SQLx's transaction with foreign keys ON. Drop the dependent triggers first; SQLite cannot reparse a trigger that references a temporarily missing table.

```sql
DROP TRIGGER trg_payments_no_delete;
DROP TRIGGER trg_payments_guard_update;
DROP TRIGGER trg_customers_no_delete_guard;
DROP TRIGGER trg_debts_cancel_guard;

CREATE TABLE payments_new (
    id TEXT NOT NULL PRIMARY KEY,
    request_id TEXT NOT NULL,
    customer_id TEXT NOT NULL REFERENCES customers(id) ON DELETE RESTRICT,
    payment_date TEXT NOT NULL CHECK (date(payment_date) = payment_date),
    amount_cents INTEGER NOT NULL CHECK (amount_cents > 0),
    method TEXT NOT NULL CHECK (method IN ('cash', 'evc_plus', 'sahal', 'premier_wallet', 'bank_transfer', 'other')),
    reference TEXT,
    notes TEXT,
    receipt_number TEXT,
    source_type TEXT NOT NULL CHECK (source_type IN ('new', 'imported')),
    status TEXT NOT NULL DEFAULT 'valid' CHECK (status IN ('valid', 'reversed')),
    reversed_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    CHECK (method <> 'other' OR (reference IS NOT NULL AND length(trim(reference)) > 0)),
    CHECK (
        (source_type = 'new' AND receipt_number IS NOT NULL)
        OR (source_type = 'imported' AND receipt_number IS NULL)
    )
) STRICT;

INSERT INTO payments_new SELECT * FROM payments;
DROP TABLE payments;
ALTER TABLE payments_new RENAME TO payments;

CREATE INDEX idx_payments_customer ON payments (customer_id);
CREATE INDEX idx_payments_date ON payments (payment_date);
CREATE INDEX idx_payments_status ON payments (status);
CREATE UNIQUE INDEX idx_payments_receipt ON payments (receipt_number);
CREATE UNIQUE INDEX idx_payments_request ON payments (request_id);

CREATE TRIGGER trg_payments_no_delete
BEFORE DELETE ON payments
BEGIN
    SELECT RAISE(ABORT, 'payments cannot be deleted');
END;

CREATE TRIGGER trg_payments_guard_update
BEFORE UPDATE ON payments
WHEN NEW.id IS NOT OLD.id
    OR NEW.request_id IS NOT OLD.request_id
    OR NEW.customer_id IS NOT OLD.customer_id
    OR NEW.payment_date IS NOT OLD.payment_date
    OR NEW.amount_cents IS NOT OLD.amount_cents
    OR NEW.method IS NOT OLD.method
    OR NEW.reference IS NOT OLD.reference
    OR NEW.notes IS NOT OLD.notes
    OR NEW.receipt_number IS NOT OLD.receipt_number
    OR NEW.source_type IS NOT OLD.source_type
    OR NEW.created_at IS NOT OLD.created_at
    OR NOT (
        (OLD.status = 'valid' AND NEW.status = 'valid' AND NEW.reversed_at IS OLD.reversed_at)
        OR (OLD.status = 'valid' AND NEW.status = 'reversed' AND NEW.reversed_at IS NOT NULL)
        OR (OLD.status = 'reversed' AND NEW.status = 'reversed' AND NEW.reversed_at IS OLD.reversed_at)
    )
BEGIN
    SELECT RAISE(ABORT, 'payments are immutable except status, reversed_at, and updated_at');
END;

CREATE TRIGGER trg_customers_no_delete_guard
BEFORE DELETE ON customers
WHEN EXISTS (SELECT 1 FROM debts WHERE customer_id = OLD.id)
    OR EXISTS (SELECT 1 FROM payments WHERE customer_id = OLD.id)
BEGIN
    SELECT RAISE(ABORT, 'customers with financial records cannot be deleted');
END;

CREATE TRIGGER trg_debts_cancel_guard
BEFORE UPDATE OF status ON debts
WHEN NEW.status = 'cancelled'
    AND OLD.status <> 'cancelled'
    AND EXISTS (
        SELECT 1
        FROM payment_allocations
        JOIN payments ON payments.id = payment_allocations.payment_id
        WHERE payment_allocations.debt_id = NEW.id
            AND payments.status = 'valid'
    )
BEGIN
    SELECT RAISE(ABORT, 'debts with valid allocations cannot be cancelled');
END;
```

Add a comment above the copy: the table is empty in every released database because M6 is the first payment-writing milestone; a hand-edited database with allocations or reversals aborts here instead of losing history.

- [x] **Step 4: Reconcile the authoritative docs**

- `DATABASE_SCHEMA.md` §3.5: method check uses the six company slugs and states that `other` requires a reference.
- `BUSINESS_RULES.md` §Payments rule 8: "Methods: Cash, EVC Plus, Sahal, Premier Wallet, Bank Transfer, Other. 'Other' requires a reference."
- `DATABASE_MIGRATIONS.md` §4: add migration 0003, its purpose, the dependent-trigger rebuild, and the empty-payments precondition.

- [x] **Step 5: Run migration and database tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test migrations --test database`
Expected: all pass.

- [x] **Step 6: Commit**

```bash
git add src-tauri/migrations/0003_company_payment_methods.sql src-tauri/tests/migrations.rs DATABASE_SCHEMA.md BUSINESS_RULES.md DATABASE_MIGRATIONS.md
git commit -m "feat: add company payment methods migration"
```

### Task 2: Payment read models and allocation suggestions

**Files:**
- Create: `src-tauri/src/services/payments.rs`
- Modify: `src-tauri/src/services/mod.rs`
- Create: `src-tauri/tests/payments.rs`

**Interfaces:**
- `payments::Payment { id, customer_id, customer_name, customer_phone, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at, allocation_count: i64 }`
- `payments::PaymentAllocation { id, debt_id, debt_description, debt_date, amount_cents, previous_balance_cents, new_balance_cents, created_at }`
- `payments::PaymentReversal { id, reason, reversed_business_date, administrator, created_at }`
- `payments::PaymentProfile { payment: Payment, allocations: Vec<PaymentAllocation>, reversal: Option<PaymentReversal> }`
- `payments::AllocationSuggestion { debt_id, description, debt_date, current_balance_cents, suggested_amount_cents }`
- `payments::list(db, state, search: Option<String>, status: Option<String>, customer_id: Option<String>) -> AppResult<Vec<Payment>>`
- `payments::get(db, state, payment_id: &str) -> AppResult<PaymentProfile>`
- `payments::suggest_allocations(db, state, customer_id: &str, amount_cents: i64, payment_date: &str) -> AppResult<Vec<AllocationSuggestion>>`
- Derive `Serialize` with `#[serde(rename_all = "camelCase")]` on all response structs.

**Behavior:**
- `list` requires an unlocked session. Status accepts `valid`, `reversed`, `all`; default `all`. Search matches customer name, receipt number, or reference case-insensitively. Optional `customer_id` filters one customer. Order: `payment_date DESC`, `created_at DESC`, `id DESC`.
- `get` returns `NotFound` for an unknown payment and loads allocations ordered by the covered debt's `debt_date`, `created_at`, `id`, plus the optional reversal row.
- `suggest_allocations` requires an unlocked session, rejects archived/unknown customers, rejects amount `<= 0`, validates the payment date as canonical and not future, and returns debts with `status = 'active'`, `current_balance_cents > 0`, and `debt_date <= payment_date` ordered by `debt_date, created_at, id`. Greedy suggestion: `min(remaining, current_balance_cents)`, then continue; rows after the amount is exhausted suggest `0`.
- No writes occur in this task.

- [x] **Step 1: Write the failing tests**

Add to `src-tauri/tests/payments.rs`:

```rust
#[tokio::test]
async fn test_13_suggestions_follow_oldest_first_order()
```

Create four debts for one customer with controlled `created_at` values:

```text
C: debt_date = today-80, created_at = 2026-01-01T00:00:00Z, balance 10000
A: debt_date = today-60, created_at = 2026-01-02T00:00:00Z, balance 50000
B: debt_date = today-60, created_at = 2026-01-03T00:00:00Z, balance 30000
D: debt_date = today-60, created_at = 2026-01-03T00:00:00Z, balance 20000
```

Set `created_at` directly after creation. For a 70000 suggestion, assert order `C`, `A`, then `B`/`D` in ascending `id` order, and suggested amounts `10000, 50000, 10000, 0`. With `payment_date = today-70`, assert only `C` is returned and suggests `10000`.

```rust
#[tokio::test]
async fn suggestions_reject_invalid_input_without_writes()
```

Assert an unknown customer is `NotFound`, an archived customer is `Conflict`, amount `0` is `Validation`, date `2026-1-1` is `Validation`, and tomorrow is `Validation`. Suggesting is read-only, so no payment, allocation, or receipt sequence row may appear.

```rust
#[tokio::test]
async fn payment_list_filters_and_profile_include_allocations_and_reversal()
```

Seed two payments for the same customer:

- Reversed imported payment (`status = 'reversed'`, `reversed_at` set, `receipt_number = NULL`), date 2026-01-05, reference `INV-9`, with two allocations.
- Valid `source_type = 'new'` payment with receipt `RCPT-2026-000001`, date 2026-02-01, no allocations.

Insert both directly with their final status; do not exercise the reversal service here. Assert:
- `list` with status `all` returns the February payment first and the reversed January payment second (`payment_date DESC`), with `allocation_count == 2` on the reversed payment.
- `list` with status `valid` returns only the February payment; `reversed` returns only the January payment.
- Search with lowercase `rcpt-2026-000001`, `acme` (matches both), and `inv-9` each find the expected rows, proving case-insensitive matching.
- `customer_id` filters both rows in and another customer's payment out.
- `get` returns allocations in debt-date order with previous/new balances and `reversal == Some(...)`.
- Unknown payment id returns `NotFound`.

- [x] **Step 2: Run the tests to confirm failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test payments`
Expected: compile failure because `services::payments` does not exist.

- [x] **Step 3: Implement the read models and suggestions**

Add `pub mod payments;` to `services/mod.rs`. Implement the response structs, mappers, `PAYMENT_SELECT`, `load_payment`, `load_allocations`, `load_reversal`, `list`, `get`, and `suggest_allocations`. Use `auth::require_session`, `crypto::business_date`, and `chrono::NaiveDate` canonical/date checks mirroring `services/debts.rs`. Reuse one profile loader for `get` and later record/reverse paths.

- [x] **Step 4: Run the tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test payments`
Expected: both tests pass.

- [x] **Step 5: Commit**

```bash
git add src-tauri/src/services/payments.rs src-tauri/src/services/mod.rs src-tauri/tests/payments.rs
git commit -m "feat: add payment read models and allocation suggestions"
```

### Task 3: Record payments atomically

**Files:**
- Modify: `src-tauri/src/services/payments.rs`
- Modify: `src-tauri/tests/payments.rs`

**Interfaces:**
- `payments::PaymentInput { request_id, customer_id, payment_date, amount_cents, method, reference: Option<String>, notes: Option<String>, allocations: Vec<PaymentAllocationInput> }`
- `payments::PaymentAllocationInput { debt_id: String, amount_cents: i64 }`; derive `Deserialize` and `#[serde(rename_all = "camelCase")]`.
- `payments::record(db, state, input: PaymentInput) -> AppResult<PaymentProfile>`
- `payments::MAX_REFERENCE_LENGTH: usize = 255`, `MAX_NOTES_LENGTH: usize = 2000`, `MAX_REQUEST_ID_LENGTH: usize = 100`.

**Behavior — validation order:**
1. Clean and trim `request_id`, `customer_id`, payment date, method, reference, notes, and allocations. Reject a blank/oversized request id, blank customer, amount `<= 0`, non-canonical/future date, unknown method, `other` without a reference, blank/duplicate allocation debts, non-positive allocation amounts, and a sum that does not equal the payment amount.
2. Load the customer; `NotFound` if absent, `Conflict` if archived.
3. Compute `SUM(current_balance_cents)` over the customer's non-cancelled debts. If `amount_cents` exceeds it, return `Conflict` before inspecting individual debts.
4. Load every allocated debt and reject: missing (`NotFound`), wrong customer, cancelled status, zero/negative balance, payment date before the debt's `debt_date` (`Validation`), or allocation above the current balance (`Conflict`).
5. Process allocations in `debt_date, created_at, id` order regardless of input order.

**Behavior — writes in one transaction:**
- Reserve the receipt number from the payment date's year:

```sql
INSERT INTO receipt_sequences (year, last_value, updated_at)
VALUES (?1, 1, ?2)
ON CONFLICT (year) DO UPDATE
SET last_value = last_value + 1, updated_at = excluded.updated_at
RETURNING last_value;
```

Format `RCPT-{year}-{value:06}`. If the value would exceed `999999`, return `Conflict`; the rollback leaves no gap.
- Insert the payment with `source_type = 'new'`, `status = 'valid'`, `reversed_at = NULL`, and the reserved receipt number.
- For each allocation: insert `payment_allocations` with previous/new balances, update the debt's `current_balance_cents`, set status `paid` at zero else `active`, and use `updated_at`.
- Insert the `payment.recorded` audit entry (entity type `payment`) and keep its id.
- Insert one `payment_allocated` financial event per allocation: effect `-amount_cents`, payment date as `business_date`, payment id, `reference_type = 'payment'`, `reference_id = payment_id`, and the audit id.
- Reload and return the `PaymentProfile`. Any failure rolls back the receipt sequence, payment, allocations, balance changes, audit, and events together.

- [x] **Step 1: Write the failing record tests**

Add tests with these names and assertions:

```rust
#[tokio::test]
async fn test_01_partial_payment_reduces_balance_and_stays_active()
```

Debt 50000, payment 20000 cash today. Assert debt balance 30000 and status `active`; allocation previous 50000/new 30000; receipt `RCPT-{year}-000001`; one `payment_allocated` event with effect `-20000` and the payment date; one `payment.recorded` audit; returned profile has one allocation.

```rust
#[tokio::test]
async fn test_02_second_payment_clears_debt_and_marks_paid()
```

After the 20000 payment, record 30000. Assert balance 0, status `paid`, second receipt `...000002`, and two allocations.

```rust
#[tokio::test]
async fn test_03_one_payment_splits_across_two_debts()
```

Debts 50000 (older) and 30000. Payment 80000 allocated 50000 + 30000. Assert both debts paid with balance 0, allocations sum to 80000, each debt's status is `paid`, two `payment_allocated` events exist, and one `payment.recorded` audit exists. This matches mandatory vector 3: one payment clears both debts.

```rust
#[tokio::test]
async fn test_04_allocation_above_debt_balance_is_rejected_without_writes()
```

Two debts of 50000 each; payment 50001 allocated 50001 to one debt. Customer total passes, per-debt cap fails. Assert no payment, allocation, receipt sequence row, payment event, or payment audit exists; both balances unchanged.

```rust
#[tokio::test]
async fn test_05_payment_above_customer_total_is_rejected_without_writes()
```

Debts 30000 and 20000; payment 50001 allocated 30000 + 20001. Assert `Conflict` and no writes.

```rust
#[tokio::test]
async fn test_12_future_or_pre_debt_payment_date_is_rejected()
```

Tomorrow is rejected. A past payment dated before one covered debt's `debt_date` is rejected. Both leave no payment/allocations/receipt sequence/events/audit.

```rust
#[tokio::test]
async fn record_validates_methods_references_and_allocation_structure()
```

Cover: amount `0` and a negative amount, blank request id, malformed date `2026-1-1`, method `card`, `other` without a reference, empty allocations, a zero allocation, duplicate debt ids, a sum mismatch, an unknown debt, another customer's debt, a cancelled debt, an archived customer, and notes longer than 2000 characters. Each case leaves payment count 0.

```rust
#[tokio::test]
async fn receipt_numbers_are_yearly_and_roll_over()
```

Create a debt dated early in the previous year. Record 1000 dated December 31 of the previous year and 1000 dated January 1 of the current year. Assert `RCPT-{previous_year}-000001` and `RCPT-{current_year}-000001`, with one row per year in `receipt_sequences`.

```rust
#[tokio::test]
async fn failed_audit_insert_rolls_back_payment_receipt_and_allocations()
```

Install `CREATE TRIGGER test_fail_audit_insert BEFORE INSERT ON activity_logs BEGIN SELECT RAISE(ABORT, 'forced audit failure'); END;`, attempt a valid payment, assert an error, then drop the trigger. Assert payment/allocation counts 0, receipt sequence count 0, debt balance unchanged, no `payment_allocated` events, no `payment.recorded` audit, and `verify_invariant()` passes.

```rust
#[tokio::test]
async fn concurrent_payments_cannot_over_allocate_one_debt()
```

Debt 50000. Run two `payments::record` calls with distinct request ids, each allocating 30000 to the same debt, via `tokio::join!`. Assert exactly one succeeds, one payment/allocation exists, the balance is 20000, the receipt sequence is 1, and the invariant passes.

- [x] **Step 2: Run the tests to confirm failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test payments`
Expected: compile failure for missing `record` and input types.

- [x] **Step 3: Implement recording**

Implement the validation order, receipt helper, payment/allocation insert, debt updates, audit, and events exactly as specified above. Use `crypto::new_uuid`, `crypto::now_iso`, `crypto::business_date`, `audit::insert_for_entity_returning_id`, and `db.write_session`. Use `checked_add` for allocation sums and new balances.

- [x] **Step 4: Run the tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test payments`
Expected: all record tests pass, including tests 1–5, 12, rollback, and concurrency.

- [x] **Step 5: Commit**

```bash
git add src-tauri/src/services/payments.rs src-tauri/tests/payments.rs
git commit -m "feat: record payments with oldest-first allocations"
```

### Task 4: Request idempotency

**Files:**
- Modify: `src-tauri/src/services/payments.rs`
- Modify: `src-tauri/tests/payments.rs`
- Modify: `FINANCIAL_LOGIC.md`

**Interfaces:**
- No new public signature. `payments::record` gains a pre-check by `request_id` before customer/debt validation.

**Behavior:**
- Inside the write transaction, before writing or reserving a receipt, `SELECT id FROM payments WHERE request_id = ?`.
- If found, load its profile and compare the canonical payment fields (`customer_id`, `payment_date`, `amount_cents`, `method`, normalized `reference`, normalized `notes`) and the allocation map (`debt_id -> amount_cents`).
- Identical payload: return the recorded profile; write nothing and do not advance the receipt sequence.
- Different payload: `Conflict("This request ID was already used for a different payment.")`.
- Unknown request id: continue with normal recording.
- Update `FINANCIAL_LOGIC.md` §Idempotency: same canonical payload returns the existing result; reusing the id with different details is rejected.

- [x] **Step 1: Write the failing tests**

```rust
#[tokio::test]
async fn test_09_duplicate_request_id_returns_the_recorded_payment()
```

Record the same `PaymentInput` twice. Assert the same payment id and receipt number, payment count 1, allocation count 1, `receipt_sequences.last_value == 1`, one `payment.recorded` audit, and one allocation event. Then send the identical payload with the allocations in reverse order: assert it still returns the original payment with no additional writes, pinning map-based comparison rather than list-order comparison.

```rust
#[tokio::test]
async fn duplicate_request_id_with_different_payload_is_rejected()
```

Reuse the request id with a different amount/allocation. Assert `Conflict`, payment count 1, receipt sequence still 1, and no second allocation/audit/event.

- [x] **Step 2: Run the tests to confirm failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test payments duplicate_request`
Expected: the second call creates a second payment or hits the unique constraint instead of returning the recorded result.

- [x] **Step 3: Implement the pre-check and comparison**

Add a `find_by_request_id` helper and a payload comparison over the loaded profile. Keep the check inside `write_session` so the application write gate serializes concurrent duplicates.

- [x] **Step 4: Run the payment tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test payments`
Expected: all pass, including test 9.

- [x] **Step 5: Commit**

```bash
git add src-tauri/src/services/payments.rs src-tauri/tests/payments.rs FINANCIAL_LOGIC.md
git commit -m "feat: make payment recording idempotent"
```

### Task 5: Whole-payment reversal

**Files:**
- Modify: `src-tauri/src/services/payments.rs`
- Modify: `src-tauri/tests/payments.rs`

**Interfaces:**
- `payments::reverse(db, state, payment_id: &str, reason: &str) -> AppResult<PaymentProfile>`

**Behavior:**
- Require an unlocked session and a trimmed non-empty reason of at most 500 characters.
- In one `write_session`:
  1. Load the payment. `NotFound` if absent; `Conflict` unless `status = 'valid'`.
  2. Load every allocation ordered by `debt_date, created_at, id`.
  3. Update the payment to `reversed` with `reversed_at = crypto::now_iso()` and `updated_at`, requiring one affected row.
  4. Insert `payment_reversals` with the payment id, reason, `reversed_business_date = crypto::business_date()`, administrator snapshot, and timestamp.
  5. For each allocation, add its amount back to the debt balance, set status `active` (the restored balance is positive), and update `updated_at`.
  6. Insert the `payment.reversed` audit entry, then one `payment_reversed` event per allocation with effect `+amount_cents`, the reversal business date, payment id, reference type `payment`, and the audit id.
  7. Reload and return the profile. Any failure rolls back everything.
- Allocations, the payment row, and the receipt number are never edited or deleted. The receipt's REVERSED presentation belongs to M7; `status` and `reversed_at` are the source of truth.

- [x] **Step 1: Write the failing tests**

```rust
#[tokio::test]
async fn test_06_reversal_restores_balances_and_records_once()
```

Pay a 50000 debt in full (balance 0, status `paid`), then reverse with reason "Wrong allocation". Assert payment status `reversed`, `reversed_at` set, receipt number unchanged, debt balance 50000 and status `active`, allocation rows unchanged, one `payment_reversals` row with the reason/administrator/business date, one `payment_reversed` event with effect `+50000`, and one `payment.reversed` audit. `get` returns `reversal == Some(...)`.

```rust
#[tokio::test]
async fn test_07_second_reversal_is_rejected()
```

Reverse once, then reverse again. Assert `Conflict`, reversal count 1, `payment_reversed` event count 1, debt balance still 50000, and no second `payment.reversed` audit.

```rust
#[tokio::test]
async fn reverse_requires_a_reason_and_a_valid_payment()
```

Blank reason is rejected; an unknown payment id returns `NotFound`; a second attempt on a reversed payment returns `Conflict` and writes nothing.

- [x] **Step 2: Run the tests to confirm failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test payments test_06 test_07 reverse_requires`
Expected: compile failure because `reverse` does not exist.

- [x] **Step 3: Implement reversal**

Add the loader for allocations already used by `get`, the reversal row insert, balance restoration, audit, and events. Use the same `insert_payment_event` helper as recording.

- [x] **Step 4: Run the payment tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test payments`
Expected: all pass, including tests 6 and 7.

- [x] **Step 5: Commit**

```bash
git add src-tauri/src/services/payments.rs src-tauri/tests/payments.rs
git commit -m "feat: reverse payments atomically"
```

### Task 6: Tauri commands

**Files:**
- Create: `src-tauri/src/commands/payments.rs`
- Modify: `src-tauri/src/commands/mod.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces (command names and arguments):**
- `payments_list(search?, status?, customerId?)`
- `payment_get(paymentId)`
- `payment_suggest_allocations(customerId, amountCents, paymentDate)`
- `payment_record(requestId, customerId, paymentDate, amountCents, method, reference?, notes?, allocations)`
- `payment_reverse(paymentId, reason)`

- [x] **Step 1: Add thin handlers**

Each command accepts `State<'_, Database>` and `State<'_, SecurityState>`, builds the service input, and delegates. No validation or SQL in the command layer. `payment_record` takes `allocations: Vec<PaymentAllocationInput>`, which deserializes camelCase fields.

- [x] **Step 2: Register the module and five handlers**

Add `pub mod payments;` and the handlers to `tauri::generate_handler!`.

- [x] **Step 3: Verify**

Run: `cargo check --manifest-path src-tauri/Cargo.toml`
Expected: success.

Run: `cargo test --manifest-path src-tauri/Cargo.toml`
Expected: all Rust tests pass.

- [x] **Step 4: Commit**

```bash
git add src-tauri/src/commands/payments.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs
git commit -m "feat: expose payment commands"
```

### Task 7: Payment history UI and routing

**Files:**
- Create: `src/features/payments/api.ts`
- Create: `src/features/payments/PaymentsPage.tsx`
- Create: `src/features/payments/payments.test.tsx`
- Modify: `src/features/contacts/StatusBadge.tsx`
- Modify: `src/app/router.tsx`

**Interfaces:**
- `paymentsApi.list(search: string, status: PaymentStatusFilter, customerId?: string)`
- `paymentsApi.get(paymentId: string)`
- `paymentsApi.suggestAllocations(customerId: string, amountCents: number, paymentDate: string)`
- `paymentsApi.record(input: PaymentCreateInput)`
- `paymentsApi.reverse(paymentId: string, reason: string)`
- `paymentKeys.all`, `paymentKeys.list(filters)`, `paymentKeys.profile(paymentId)`, `paymentKeys.suggestions(customerId, amountCents, paymentDate)`
- `paymentMethods` label map and `paymentMethodLabel(method)`.
- `newPaymentRequestId()` returns `crypto.randomUUID()` when available, otherwise a timestamp/random fallback.

**Behavior:**
- Replace the `/payments` placeholder with `PaymentsPage`. Header "Payments", "Record payment" link to `/payments/new`, search label "Search payments", status select label "Status" with All/Valid/Reversed, default `all`.
- Table columns: date, customer, receipt, method label, amount, status, view. Empty/loading/error states follow `DebtsPage`.
- `StatusBadge` styles `valid` as success and `reversed` as danger.
- API payloads send `search: emptyToNull(search)`, the status slug, and `customerId: customerId ?? null`.

- [x] **Step 1: Write the failing list test**

In `src/features/payments/payments.test.tsx`, mock `@tauri-apps/api/core`, return the unlocked auth status, and handle `payments_list`. Use a payment fixture with receipt `RCPT-2026-000001`, method `evc_plus`, amount 20000, status `valid`, allocation count 1.

Assert:
- Heading "Payments" and the receipt, method label "EVC Plus", `$200.00`, and status render.
- Initial call is `payments_list` with `{ search: null, status: "all", customerId: null }`.
- Typing "acme" in "Search payments" and selecting "Valid" sends `{ search: "acme", status: "valid", customerId: null }`.

- [x] **Step 2: Run the test to confirm failure**

Run: `npm test -- src/features/payments/payments.test.tsx`
Expected: failure because the page and API do not exist.

- [x] **Step 3: Implement the API, list page, badge, and route**

Use the existing `invokeCommand`, `Input`, `StatusBadge`, `formatCents`, and table patterns. Keep the `/payments/new` and `/payments/:paymentId` routes for Tasks 8 and 9.

- [x] **Step 4: Run the test and build**

Run: `npm test -- src/features/payments/payments.test.tsx`
Expected: pass.

Run: `npm run build`
Expected: success.

- [x] **Step 5: Commit**

```bash
git add src/features/payments/api.ts src/features/payments/PaymentsPage.tsx src/features/payments/payments.test.tsx src/features/contacts/StatusBadge.tsx src/app/router.tsx
git commit -m "feat: add payment history screen"
```

### Task 8: Record payment form

**Files:**
- Create: `src/features/payments/PaymentFormPage.tsx`
- Modify: `src/features/payments/payments.test.tsx`
- Modify: `src/features/customers/CustomerProfilePage.tsx`
- Modify: `src/features/customers/customers.test.tsx`
- Modify: `src/app/router.tsx`

**Interfaces:**
- Route `/payments/new` accepts optional `?customerId=`.
- `PaymentCreateInput { requestId, customerId, paymentDate, amountCents, method, reference, notes, allocations: AllocationInput[] }`
- `AllocationInput { debtId, amountCents }`
- Allocation input label format: `Allocate to {debt description}` (fallback `Allocate to debt {id}`).
- Customer profile adds a "Record payment" link only when `summary.outstandingCents > 0`.

**Behavior:**
- Customer select uses `customersApi.list("", "active")`; the URL customer is preselected.
- Fields: payment date (default today, max today), amount in dollars, method (company labels), reference (required when Other), notes, allocation rows.
- When customer, amount, and date are valid, call `payment_suggest_allocations` and prefill each row with the suggested cents formatted as dollars. The backend order is preserved and shown; the administrator can edit any amount.
- Show allocated total, payment total, and unallocated remainder. A review summary lists customer, date, amount, method, allocations, and remaining balances before the confirm button.
- Client validation before submit: customer selected, amount parses `> 0`, date present, reference present for Other, every allocation parses, no allocation exceeds its row balance, and allocations sum exactly to the amount. Backend errors remain authoritative and render in `role="alert"`.
- Submit sends integer cents, sends blank optional reference/notes as `null`, and reuses the same `requestId` for retries; generate it once per form mount. On success invalidate `paymentKeys.all`, `debtKeys.all`, and `customerKeys.all`, then navigate to `/payments/{id}` with replace.
- Disable the confirm button while pending.

- [x] **Step 1: Write the failing form tests**

Add:

```tsx
it("auto-allocates oldest first and submits parsed cents", ...)
```

Mock `customers_list`, `payment_suggest_allocations` (two debts, suggested 50000 and 10000 for 60000), and `payment_record`. Type `600.00`, wait for both allocation inputs to show `500.00` and `100.00`, click "Record payment". Assert `payment_record` received `requestId: expect.any(String)`, customer id, today's date, `amountCents: 60000`, `method: "cash"`, `reference: null`, `notes: null`, and the two allocation rows in order.

```tsx
it("requires a reference for Other", ...)
```

Select method "Other", leave the reference blank, submit a valid amount, assert the reference error and no `payment_record` call.

```tsx
it("blocks allocations that do not sum to the payment amount", ...)
```

Wait for the suggestion, change the first allocation to `400.00`, submit, assert the sum error and no `payment_record` call.

Modify the existing customer profile test in `src/features/customers/customers.test.tsx` to assert:

```ts
const recordPaymentLink = screen.getByRole("link", { name: "Record payment" });
expect(recordPaymentLink).toHaveAttribute("href", "#/payments/new?customerId=cust-1");
```

- [x] **Step 2: Run the tests to confirm failure**

Run: `npm test -- src/features/payments/payments.test.tsx src/features/customers/customers.test.tsx`
Expected: failures because the form, route, and customer link do not exist.

- [x] **Step 3: Implement the form, link, and route**

Use the existing `Input`, `Textarea`, `Button`, `Link`, `parseDollarsToCents`, and `formatCents` patterns. Use a `useEffect` to map suggestion data to editable dollar-input rows. Do not perform financial arithmetic on floats; convert each row with `parseDollarsToCents` and sum integer cents.

- [x] **Step 4: Run the tests and build**

Run: `npm test -- src/features/payments/payments.test.tsx src/features/customers/customers.test.tsx`
Expected: pass.

Run: `npm run build`
Expected: success.

- [x] **Step 5: Commit**

```bash
git add src/features/payments/PaymentFormPage.tsx src/features/payments/payments.test.tsx src/features/customers/CustomerProfilePage.tsx src/features/customers/customers.test.tsx src/app/router.tsx
git commit -m "feat: add payment recording form"
```

### Task 9: Payment profile and reversal UI

**Files:**
- Create: `src/features/payments/PaymentProfilePage.tsx`
- Modify: `src/features/payments/payments.test.tsx`
- Modify: `src/app/router.tsx`

**Interfaces:**
- Route `/payments/:paymentId` renders `payment_get`.
- Reversal label "Reversal reason"; button "Reverse payment".

**Behavior:**
- Header: back link, receipt number, status badge, amount, payment date, method label, customer link, reference, notes, and created timestamp.
- Allocations table: debt link, debt date, previous balance, allocated amount, new balance. Show the reversal reason/date/administrator when reversed.
- Valid payments show an inline reversal form with a required reason. Submit calls `payment_reverse`, then invalidates `paymentKeys.all`, `debtKeys.all`, and `customerKeys.all`. Reversed payments show the reversal details and no form/button.

- [x] **Step 1: Write the failing profile tests**

Add:

```rust
it("renders allocation history and receipt details", ...)
```

Return a valid payment with two allocations. Assert the receipt, customer link, method label, `$500.00` previous, `$300.00` new, and the allocation debt links render.

```rust
it("reverses a payment with a reason", ...)
```

Fill "Reversal reason" with "Wrong allocation" and click "Reverse payment". Assert `payment_reverse` is called with `{ paymentId: "pay-1", reason: "Wrong allocation" }`.

```rust
it("shows reversal details and hides the reversal form when reversed", ...)
```

Return a reversed payment with a reversal row. Assert the reason and date render and the "Reverse payment" button is absent.

- [x] **Step 2: Run the tests to confirm failure**

Run: `npm test -- src/features/payments/payments.test.tsx`
Expected: failures because the profile page and route do not exist.

- [x] **Step 3: Implement the profile and route**

Use the existing `DebtProfilePage` history/action patterns. Keep every displayed balance from the backend profile.

- [x] **Step 4: Run the tests and build**

Run: `npm test -- src/features/payments/payments.test.tsx`
Expected: pass.

Run: `npm run build`
Expected: success.

- [x] **Step 5: Commit**

```bash
git add src/features/payments/PaymentProfilePage.tsx src/features/payments/payments.test.tsx src/app/router.tsx
git commit -m "feat: add payment profile and reversal"
```

### Task 10: Full gate and documentation

**Files:**
- Modify: `README.md`, `CHANGELOG.md`, `IMPLEMENTATION_PLAN.md`
- Modify: `docs/superpowers/plans/2026-12-13-milestone-6-payments.md`

- [x] **Step 1: Run the full gate**

```text
npm run lint
npm run format:check
npm run build
npm test
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
```

- [x] **Step 2: Fix every failure before proceeding**

- [x] **Step 3: Update status evidence**

- README status: Milestone 6 (Payments) complete, Milestone 7 (Receipts) next.
- CHANGELOG: add a Milestone 6 section covering the company method migration, allocation suggestions, recording, receipt numbering, idempotency, reversal, UI screens, and test counts.
- `IMPLEMENTATION_PLAN.md` Milestone 6: add a note that receipt numbers are reserved in M6 because the schema requires them; M7 owns receipt rendering, layouts, printing, and reprint flows.

- [x] **Step 4: Check off this plan and record evidence**

Record the passing commands, Rust/frontend test counts, migration version, branch, and commit hashes under "Execution Evidence".

- [x] **Step 5: Commit**

```bash
git add README.md CHANGELOG.md IMPLEMENTATION_PLAN.md docs/superpowers/plans/2026-12-13-milestone-6-payments.md
git commit -m "docs: record milestone 6 completion"
```

## Review Focus

1. **Slow double-submit and retry.** A user clicks Record, the response is slow, and they click again. The same `request_id` must return the original payment without a second payment, allocation, audit, event, or receipt number. Pinned by `test_09_duplicate_request_id_returns_the_recorded_payment` (Task 4).
2. **Request-ID collision with different details.** A stale form reuses an id with a different amount or allocation. This must be rejected, not silently return an unrelated payment. Pinned by `duplicate_request_id_with_different_payload_is_rejected` (Task 4).
3. **Date boundaries.** Today is allowed; tomorrow is rejected. A payment date equal to a covered debt's debt date is allowed; one day earlier is rejected. Pinned by `test_12_future_or_pre_debt_payment_date_is_rejected` (Task 3).
4. **Manual allocation edges.** Editing amounts can produce a blank row, duplicate debt, one cent over a debt balance, one cent over the customer total, or a sum that misses by one cent. Every case must leave no payment, allocation, balance change, event, audit, or receipt sequence row. Pinned by tests 4, 5, and `record_validates_methods_references_and_allocation_structure` (Task 3).
5. **Reversal repeat and status restoration.** Reversing a fully paid payment must restore the balance and `active` status; a second reversal must add no reversal row, event, audit, or balance change. Pinned by tests 6 and 7 (Task 5).
6. **Receipt year and failure gaps.** A backdated payment uses its own year's sequence; a failed payment advances no sequence. Pinned by `receipt_numbers_are_yearly_and_roll_over` and `failed_audit_insert_rolls_back_payment_receipt_and_allocations` (Task 3).
7. **Money precision at the edges.** `0.01`, `1,250.50`, and exact-cent allocation totals must survive the form-to-IPC path without floats. Pinned by the form's parsed-cents test and the backend's integer-only tests (Tasks 3 and 8).

## Execution Evidence

- Branch: `milestone-6-payments` (base `88bc1d1`)
- Commits:
  - Task 1 migration: `fe7b558`
  - Task 2 read models and suggestions: `0682354`
  - Task 3 recording and allocations: `6cda20c`
  - Task 4 idempotency: `80a82eb`
  - Task 5 reversal: `622d039`
  - Task 6 Tauri commands: `5c6b389`
  - Task 7 payment history UI: `c7b0056`
  - Task 8 recording form UI: `680b519`
  - Task 9 profile and reversal UI: `db8c79b`
  - Task 10 docs and gate: this commit
- Migration version: `0003_company_payment_methods.sql`
- Full gate on 2026-12-14: `npm run lint`, `npm run format:check`, `npm run build`, `npm test` (8 files, 44 tests), `cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo check`, `cargo test` (70 tests: 7 unit, 9 auth, 8 customers, 10 database, 12 debts, 4 guarantors, 2 migrations, 18 payments) — all exit 0.
- Final review fixes: zero-suggested allocation rows are no longer submitted (partial payments work), and the reference field is available for every method while still required for Other; covered by 2 new form tests (frontend now 44).
- Gate fixes: Prettier `endOfLine: "auto"` for Windows CRLF checkouts; `cargo fmt` applied to payment files.
