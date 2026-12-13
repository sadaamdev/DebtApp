# Milestone 5 — Debts Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver the full debt lifecycle without payments: validated debt creation, metadata edits, original-amount correction, increase/decrease adjustments, cancellation rules, guarantor links, list/filter/search, and complete per-debt history.

**Architecture:** Rust services own every validation, balance change, status transition, financial event, and audit entry inside one `write_session` transaction. Tauri commands stay thin and session-protected. React renders backend results only; amount inputs are converted to integer cents as input formatting, never as authoritative balances. Payments arrive in Milestone 6, but M5 must already enforce the rules that depend on allocation history (tests 10 and 11).

**Tech Stack:** Rust, SQLx/SQLite, Tauri v2, React 19, TanStack Query, React Router, Vitest + React Testing Library.

**Spec:** `IMPLEMENTATION_PLAN.md` (Milestone 5), `REQUIREMENTS.md` FR-5/FR-7, `BUSINESS_RULES.md` §§3, 7, 9, `DATABASE_SCHEMA.md` §§3.3–3.4, 3.8–3.9, 4–5, `FINANCIAL_LOGIC.md` §§Core Definitions, Authoritative Balance SQL, Status Transitions, Adjustments, Debt Cancellation, `TESTING.md` tests 10–11, `Debt.md` §§4–6, 9, 15.

## Decided Design: Original-Amount Correction

The source documents conflict: `Debt.md` and `DATABASE_SCHEMA.md` imply `debts.original_amount_cents` is updated in place with a correction record, while `FINANCIAL_LOGIC.md` includes `original_amount_correction` rows in the balance sum. Both cannot be true without double counting.

**Decision:** `debts.original_amount_cents` stores the current corrected original amount. A correction:

1. Requires no payment allocation ever (including reversed allocations).
2. Updates `original_amount_cents` and `current_balance_cents` by the same signed delta.
3. Inserts a `financial_adjustments` row with `type = 'original_amount_correction'` and a **signed** `amount_cents` (positive increases the original, negative decreases it).
4. Is excluded from the charged-amount sum because the original column already contains it.
5. Records a `financial_events` row (`adjustment_increase` or `adjustment_decrease`) and a `debt_original_corrected` audit entry.

Consequently the authoritative invariant is:

```text
current_balance = original_amount_cents
                + sum(increase adjustments)
                - sum(decrease adjustments)
                - sum(valid allocations)
```

This requires migration `0002_original_amount_correction.sql` and coordinated updates to `DATABASE_SCHEMA.md` and `FINANCIAL_LOGIC.md`. It changes no existing data; corrections cannot exist before this milestone.

## Global Constraints

- Money is integer cents (USD). Floating point is never used on financial paths; only display/input formatting may divide by 100.
- Every mutation requires an unlocked session and runs in one `db.write_session` transaction with its audit entry and financial event.
- Debt rows are never deleted. Cancellation sets `status = 'cancelled'`.
- Status transitions: `active ↔ paid` through adjustments/reversals; `active|paid → cancelled`; cancelled is terminal.
- `debt_date` is required, canonical `YYYY-MM-DD`, and cannot be in the future.
- `due_date` is optional, canonical, and cannot be before `debt_date`; no due date means never overdue.
- Original amount must be `> 0` and at most `MAX_DEBT_CENTS = 10_000_000_000` ($100,000,000).
- Original-amount correction requires zero allocations ever and a non-empty reason.
- A debt with any valid allocation cannot be cancelled. A decrease cannot reduce the balance below zero.
- Guarantors are informational, never liable. Removing a link never deletes the guarantor.
- Archived customers cannot receive new debts. Archived guarantors cannot be newly linked; existing links remain visible.
- Validation limits: description 500, notes 2000, reason 500 characters. Blank optional fields become `NULL`.
- `npm run lint`, `npm run format:check`, `npm run build`, `npm test`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo check`, and `cargo test` must pass.

## File Structure

- `src-tauri/migrations/0002_original_amount_correction.sql` — rebuild `financial_adjustments` for signed correction rows; recreate indexes/triggers.
- `src-tauri/src/db.rs` — exclude correction rows from the charged-amount invariant.
- `src-tauri/src/services/debts.rs` — debt validation, queries, lifecycle mutations, guarantor links, adjustments, cancellation, history.
- `src-tauri/src/services/audit.rs` — audit helper that returns the inserted activity-log ID for `financial_events`.
- `src-tauri/src/services/mod.rs` — export `debts`.
- `src-tauri/src/commands/debts.rs` — eight thin Tauri commands.
- `src-tauri/src/commands/mod.rs`, `src-tauri/src/lib.rs` — register commands.
- `src-tauri/tests/migrations.rs` — v1 schema → v2 migration test.
- `src-tauri/tests/debts.rs` — debt lifecycle integration tests.
- `src/lib/money.ts`, `src/lib/money.test.ts` — cent parsing/formatting for input and display.
- `src/features/debts/api.ts` — types, query keys, command wrappers.
- `src/features/debts/DebtsPage.tsx` — list, search, status/due filters.
- `src/features/debts/DebtFormPage.tsx` — create/edit metadata and guarantor links.
- `src/features/debts/DebtProfilePage.tsx` — balances, actions, guarantors, adjustments/events history.
- `src/features/debts/debts.test.tsx` — frontend workflows.
- `src/features/customers/CustomerProfilePage.tsx` — replace the debt placeholder with real debt history.
- `src/app/router.tsx` — replace the debts placeholder with real routes.

---

### Task 1: Correction-capable adjustment schema and invariant

**Files:**
- Create: `src-tauri/migrations/0002_original_amount_correction.sql`
- Modify: `src-tauri/src/db.rs`
- Modify: `src-tauri/tests/database.rs`
- Create: `src-tauri/tests/migrations.rs`
- Modify: `DATABASE_SCHEMA.md`, `FINANCIAL_LOGIC.md`, `DATABASE_MIGRATIONS.md`

**Interfaces:**
- `financial_adjustments.type` accepts `'increase' | 'decrease' | 'original_amount_correction'`.
- `financial_adjustments.amount_cents` accepts non-zero signed values (positive for increase/decrease and either sign for correction).
- Table check: increase `new = previous + amount`; decrease `new = previous - amount`; correction `new = previous + amount`.
- Existing triggers/indexes are recreated on the rebuilt table.

- [x] **Step 1: Write the failing migration and invariant tests**

Add to `src-tauri/tests/database.rs`:

```rust
#[tokio::test]
async fn correction_rows_are_excluded_from_the_balance_invariant() {
    // Seed a debt corrected from 1000 to 900: original=900, balance=900,
    // correction amount=-100, previous=1000, new=900.
    // write_session must commit; the old invariant would reject it.
}

#[tokio::test]
async fn correction_amounts_must_be_non_zero_and_match_the_balance_change() {
    // amount=0 rejected; correction amount=-100 with new=800 rejected.
}
```

Create `src-tauri/tests/migrations.rs`:

```rust
#[tokio::test]
async fn migration_0002_upgrades_a_v1_adjustment_table_without_losing_rows() {
    // Apply include_str!("../migrations/0001_initial.sql") to a temp connection,
    // insert one increase adjustment, apply 0002, then assert the row survives,
    // an original_amount_correction row is accepted, and a zero correction is rejected.
}
```

- [x] **Step 2: Run the new tests and confirm they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test database correction_rows_are_excluded_from_the_balance_invariant`
Expected: fail because the current `ELSE -amount` invariant treats correction as a decrease.

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test migrations`
Expected: compile failure because `migrations.rs` references migration 0002 that does not exist.

- [x] **Step 3: Create migration 0002**

Rebuild `financial_adjustments` in one transaction:

```sql
DROP TRIGGER IF EXISTS trg_adjustments_no_update;
DROP TRIGGER IF EXISTS trg_adjustments_no_delete;
DROP INDEX IF EXISTS idx_adjustments_debt;
DROP INDEX IF EXISTS idx_adjustments_date;

CREATE TABLE financial_adjustments_v2 (
    id TEXT NOT NULL PRIMARY KEY,
    debt_id TEXT NOT NULL REFERENCES debts(id) ON DELETE RESTRICT,
    type TEXT NOT NULL CHECK (type IN ('increase', 'decrease', 'original_amount_correction')),
    amount_cents INTEGER NOT NULL CHECK (amount_cents <> 0),
    reason TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    previous_balance_cents INTEGER NOT NULL CHECK (previous_balance_cents >= 0),
    new_balance_cents INTEGER NOT NULL CHECK (new_balance_cents >= 0),
    administrator TEXT NOT NULL CHECK (length(trim(administrator)) > 0),
    business_date TEXT NOT NULL CHECK (date(business_date) = business_date),
    created_at TEXT NOT NULL,
    CHECK (
        (type = 'increase' AND amount_cents > 0 AND new_balance_cents = previous_balance_cents + amount_cents)
        OR (type = 'decrease' AND amount_cents > 0 AND new_balance_cents = previous_balance_cents - amount_cents)
        OR (type = 'original_amount_correction' AND new_balance_cents = previous_balance_cents + amount_cents)
    )
) STRICT;

INSERT INTO financial_adjustments_v2 SELECT * FROM financial_adjustments;
DROP TABLE financial_adjustments;
ALTER TABLE financial_adjustments_v2 RENAME TO financial_adjustments;
CREATE INDEX idx_adjustments_debt ON financial_adjustments (debt_id);
CREATE INDEX idx_adjustments_date ON financial_adjustments (business_date);
CREATE TRIGGER trg_adjustments_no_update BEFORE UPDATE ON financial_adjustments
BEGIN SELECT RAISE(ABORT, 'financial adjustments are append-only'); END;
CREATE TRIGGER trg_adjustments_no_delete BEFORE DELETE ON financial_adjustments
BEGIN SELECT RAISE(ABORT, 'financial adjustments are append-only'); END;
```

- [x] **Step 4: Update the invariant**

In `verify_invariant_on`, change the adjustment sum to:

```sql
SELECT SUM(CASE fa.type
           WHEN 'increase' THEN fa.amount_cents
           WHEN 'decrease' THEN -fa.amount_cents
           ELSE 0
         END)
```

Add a comment: correction rows are history because `original_amount_cents` already carries the corrected value.

- [x] **Step 5: Reconcile the authoritative docs**

- `DATABASE_SCHEMA.md` §3.8: document the three types, signed correction amount, and the check formula.
- `DATABASE_SCHEMA.md` §5: state that corrections are excluded because the original column is updated; show the revised formula.
- `FINANCIAL_LOGIC.md` adjustment table and authoritative SQL: same exclusion rule.
- `DATABASE_MIGRATIONS.md`: add migration 0002 with its purpose and safety note.

- [x] **Step 6: Run the migration/invariant tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test database --test migrations`
Expected: all pass.

- [x] **Step 7: Commit**

```bash
git add src-tauri/migrations/0002_original_amount_correction.sql src-tauri/src/db.rs src-tauri/tests/database.rs src-tauri/tests/migrations.rs DATABASE_SCHEMA.md FINANCIAL_LOGIC.md DATABASE_MIGRATIONS.md
git commit -m "feat: support original amount correction records"
```

### Task 2: Debt creation, queries, and guarantor links

**Files:**
- Create: `src-tauri/src/services/debts.rs`
- Modify: `src-tauri/src/services/mod.rs`
- Modify: `src-tauri/src/services/audit.rs`
- Test: `src-tauri/tests/debts.rs`

**Interfaces:**
- `audit::insert_for_entity_returning_id(connection, action, entity_type, entity_id, administrator, details) -> AppResult<String>`; keep `insert_for_entity` as a wrapper returning `()`.
- `debts::DebtInput { customer_id, description, original_amount_cents, debt_date, due_date, notes, guarantor_ids: Vec<String> }`
- `debts::Debt { id, customer_id, customer_name, customer_phone, description, original_amount_cents, current_balance_cents, paid_cents, debt_date, due_date, status, source_type, recorded_business_date, notes, created_at, updated_at, overdue: bool, guarantor_count: i64, allocation_count: i64 }`
- `debts::DebtGuarantor { id, name, phone, status }`
- `debts::DebtAdjustment { id, adjustment_type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at }`
- `debts::DebtEvent { id, event_type, balance_effect_cents, balance_before_cents, balance_after_cents, business_date, occurred_at, reference_type, reference_id }`
- `debts::DebtProfile { debt, guarantors, adjustments, events }`
- `debts::list(db, state, search: Option<String>, status: Option<String>, due: Option<String>, customer_id: Option<String>) -> AppResult<Vec<Debt>>`
- `debts::get(db, state, debt_id: &str) -> AppResult<DebtProfile>`
- `debts::create(db, state, input: DebtInput) -> AppResult<Debt>`

**Behavior:**
- Status filter accepts `active`, `paid`, `cancelled`, `all`; default `active`.
- Due filter accepts `any`, `overdue`, `has_due_date`, `no_due_date`; default `any`.
- Search matches customer name or description case-insensitively.
- Creation verifies the customer exists and is not archived; validates amount/date/description/notes; links zero or more active guarantors; inserts the debt, `debt_created` event (effect `+original`, before 0, after original, business date = debt date), and `debt_created` audit.
- New archived-guarantor links are rejected; duplicate IDs are de-duplicated.

- [x] **Step 1: Write failing tests in `src-tauri/tests/debts.rs`**

Use the M4 temp-database helper and setup one administrator. Cover:

```rust
#[tokio::test]
async fn create_validates_amounts_dates_customer_and_guarantors()

#[tokio::test]
async fn create_records_debt_event_audit_and_guarantor_links()

#[tokio::test]
async fn list_filters_status_due_search_and_customer()
```

Exact assertions: amount `0`, `-1`, and `10_000_000_001` rejected; debt date tomorrow rejected; due date before debt date rejected; archived customer rejected; archived guarantor rejected; valid debt has `status == "active"`, `paid_cents == 0`, `overdue == false`; one `debt_created` audit and one `debt_created` event; overdue filter finds only an active past-due debt; `no_due_date` excludes it; search finds by customer name and description.

- [x] **Step 2: Run and confirm failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test debts`
Expected: compile failure because `services::debts` does not exist.

- [x] **Step 3: Implement the service foundation**

Add the audit helper that returns the generated ID, export `pub mod debts`, and implement sanitization/date helpers, `list`, `get`, `create`, `load_debt`, `load_guarantors`, and link insertion. Use `auth::require_session`, `db.write_session`, `crypto::new_uuid`, `crypto::now_iso`, and `crypto::business_date`.

- [x] **Step 4: Run the debt tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test debts`
Expected: all pass.

- [x] **Step 5: Commit**

```bash
git add src-tauri/src/services/debts.rs src-tauri/src/services/mod.rs src-tauri/src/services/audit.rs src-tauri/tests/debts.rs
git commit -m "feat: add debt creation, queries, and guarantor links"
```

### Task 3: Metadata edits, correction, adjustments, and cancellation

**Files:**
- Modify: `src-tauri/src/services/debts.rs`
- Modify: `src-tauri/tests/debts.rs`

**Interfaces:**
- `debts::DebtUpdateInput { description, due_date, notes, guarantor_ids: Vec<String> }`
- `debts::update(db, state, debt_id: &str, input: DebtUpdateInput) -> AppResult<Debt>`
- `debts::correct_original(db, state, debt_id: &str, new_original_amount_cents: i64, reason: &str) -> AppResult<Debt>`
- `debts::increase(db, state, debt_id: &str, amount_cents: i64, reason: &str) -> AppResult<Debt>`
- `debts::decrease(db, state, debt_id: &str, amount_cents: i64, reason: &str) -> AppResult<Debt>`
- `debts::cancel(db, state, debt_id: &str, reason: &str) -> AppResult<Debt>`

**Behavior:**
- `update` may change description, due date, notes, and guarantor links; it cannot change customer, debt date, or original amount. Cancelled debts reject edits.
- Guarantor diff inserts new links and deletes removed links; removals never touch `guarantors`. Audit `debt_updated` with added/removed IDs.
- Correction rejects: cancelled debt, any allocation ever, non-positive result, unchanged amount, blank reason.
- Correction writes a signed `original_amount_correction` row, updates original/balance, updates status (`paid` at zero, else `active`), writes an adjustment event and `debt_original_corrected` audit.
- Increase/decrease reject cancelled debts, non-positive amounts, blank reasons, and decreases above the current balance. New zero balance sets `paid`; otherwise `active`.
- Increase/decrease write `financial_adjustments`, update the debt, write `adjustment_increase`/`adjustment_decrease` events, and audit `debt_increased`/`debt_decreased`.
- `cancel` rejects already-cancelled debts, blank reasons, and any valid allocation. If balance is positive it inserts a full-balance decrease adjustment; then sets balance 0, status `cancelled`, writes a `debt_cancelled` event and audit. No rows are deleted.

- [x] **Step 1: Add failing lifecycle tests**

Add:

```rust
#[tokio::test]
async fn update_changes_metadata_and_guarantor_links_with_audit()

#[tokio::test]
async fn original_amount_corrections_require_no_allocations_ever()
// Success up and down; then seed a valid allocation, reverse it, and assert the
// correction is still rejected because reversed allocations count.

#[tokio::test]
async fn increase_and_decrease_adjustments_follow_status_transitions()

#[tokio::test]
async fn test_11_decrease_below_paid_amount_is_rejected()

#[tokio::test]
async fn test_10_cancel_with_valid_allocations_is_rejected()

#[tokio::test]
async fn cancel_clears_the_balance_and_preserves_history()

#[tokio::test]
async fn profile_lists_adjustments_events_and_guarantors()
```

Test 11 seed: original 500, valid payment allocation 200, balance 300. `decrease(301)` returns `Conflict` and writes nothing; `decrease(300)` sets balance 0 and status `paid`.

Test 10 seed: same allocation. `cancel` returns `Conflict`; status stays `active`, no `debt_cancelled` event or audit, and no cancellation adjustment exists.

- [x] **Step 2: Run and confirm failure**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test debts`
Expected: compile failure for the missing mutation functions.

- [x] **Step 3: Implement the lifecycle**

Share a helper that loads and locks the debt inside the transaction. Use `SELECT COUNT(*) FROM payment_allocations WHERE debt_id = ?` for "allocations ever" and a join with valid payments for cancellation. Recompute every balance from the stored value; never accept a client balance.

- [x] **Step 4: Run all debt tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test debts`
Expected: all pass, including tests 10 and 11.

- [x] **Step 5: Commit**

```bash
git add src-tauri/src/services/debts.rs src-tauri/tests/debts.rs
git commit -m "feat: add debt corrections, adjustments, and cancellation"
```

### Task 4: Tauri commands

**Files:**
- Create: `src-tauri/src/commands/debts.rs`
- Modify: `src-tauri/src/commands/mod.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces (command names and arguments):**
- `debts_list(search?, status?, due?, customerId?)`
- `debt_get(debtId)`
- `debt_create(customerId, description?, originalAmountCents, debtDate, dueDate?, notes?, guarantorIds)`
- `debt_update(debtId, description?, dueDate?, notes?, guarantorIds)`
- `debt_correct_original(debtId, newOriginalAmountCents, reason)`
- `debt_increase(debtId, amountCents, reason)`
- `debt_decrease(debtId, amountCents, reason)`
- `debt_cancel(debtId, reason)`

- [x] **Step 1: Add thin handlers**

Each command accepts `State<'_, Database>` and `State<'_, SecurityState>`, builds the service input, and delegates. No validation or SQL in the command layer.

- [x] **Step 2: Register the module and eight handlers**

Add `pub mod debts;` and the handlers to `tauri::generate_handler!`.

- [x] **Step 3: Verify**

Run: `cargo check --manifest-path src-tauri/Cargo.toml`
Expected: success.

Run: `cargo test --manifest-path src-tauri/Cargo.toml`
Expected: all Rust tests pass.

- [x] **Step 4: Commit**

```bash
git add src-tauri/src/commands/debts.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs
git commit -m "feat: expose debt commands to Tauri"
```

### Task 5: Frontend money input and debt list

**Files:**
- Modify: `src/lib/money.ts`, `src/lib/money.test.ts`
- Create: `src/features/debts/api.ts`
- Create: `src/features/debts/DebtsPage.tsx`
- Modify: `src/app/router.tsx`

**Interfaces:**
- `parseDollarsToCents(value: string): number | null` — accepts optional `$`, commas, 0–2 decimals; rejects negatives, >2 decimals, and unsafe values.
- `centsToDollarInput(cents: number): string` — display-only conversion for edit fields.
- `Debt`, `DebtProfile`, `DebtGuarantor`, `DebtAdjustment`, `DebtEvent` mirror backend camelCase exactly.
- `debtsApi.list(search, status, due, customerId?)`, `get(id)`, `create(input)`, `update(id, input)`, `correctOriginal(id, newOriginalAmountCents, reason)`, `increase(id, amountCents, reason)`, `decrease(id, amountCents, reason)`, `cancel(id, reason)`.
- `debtKeys.all`, `debtKeys.list(filters)`, `debtKeys.profile(id)`.

**Behavior:**
- `/debts` shows search, status filter (`active` default), due filter (`any` default), and a table with customer name, description, debt date, due date, original, balance, status, and actions.
- Overdue rows are marked from the backend `overdue` flag.
- Customer links point to `/customers/:id`; row links point to `/debts/:id`.
- No frontend balance calculation.

- [x] **Step 1: Write failing money tests**

```ts
expect(parseDollarsToCents("1,234.56")).toBe(123456);
expect(parseDollarsToCents("1.2")).toBe(120);
expect(parseDollarsToCents("1.234")).toBeNull();
expect(parseDollarsToCents("-1")).toBeNull();
expect(parseDollarsToCents("abc")).toBeNull();
expect(centsToDollarInput(123456)).toBe("1234.56");
```

- [x] **Step 2: Run and confirm failure**

Run: `npm test -- src/lib/money.test.ts`
Expected: failure because the functions do not exist.

- [x] **Step 3: Implement money parsing**

Use string splitting, not floating point, then `Number` on the integer parts. Reject values above `Number.MAX_SAFE_INTEGER`.

- [x] **Step 4: Implement the API and list page**

Add the debt API and the list page, wire `/debts`, and remove `/debts` from `placeholderRoutes`.

- [x] **Step 5: Verify build**

Run: `npm run build`
Expected: success.

- [x] **Step 6: Commit**

```bash
git add src/lib/money.ts src/lib/money.test.ts src/features/debts/api.ts src/features/debts/DebtsPage.tsx src/app/router.tsx
git commit -m "feat: add debt list and money input parsing"
```

### Task 6: Debt form, profile actions, and customer history

**Files:**
- Create: `src/features/debts/DebtFormPage.tsx`
- Create: `src/features/debts/DebtProfilePage.tsx`
- Modify: `src/features/customers/CustomerProfilePage.tsx`
- Modify: `src/app/router.tsx`

**Interfaces:**
- Create form reads optional `?customerId=` from the URL and preselects that customer.
- Edit form uses `debt_get`; original amount and debt date are read-only.
- Customer select uses `customersApi.list("", "active")`; guarantor checkboxes use `guarantorsApi.list("", "active")`.
- Profile actions call the corresponding debt mutations and invalidate `debtKeys.all` plus `customerKeys.all`.

**Behavior:**
- `/debts/new` collects customer, amount in dollars, debt date (max today), optional due date (`min = debtDate`), description, notes, and guarantors.
- `/debts/:debtId/edit` edits description, due date, notes, and guarantors only.
- `/debts/:debtId` shows customer, status, dates, original, paid, balance, guarantors, adjustments, and events.
- Action forms: increase, decrease, correct original, cancel, each with a required reason and backend error display.
- Correct-original action is disabled with an explanation when `allocationCount > 0`.
- Cancel is disabled for cancelled debts; cancellation explains that it clears any remaining balance.
- Customer profile replaces the placeholder with the customer's debt table and a `New debt` link pre-filled with the customer ID.

- [x] **Step 1: Implement the form**

Use existing `Input`, `Textarea`, `Button`, `StatusBadge`, and `formatCents`. Convert the amount with `parseDollarsToCents`; show a validation error when parsing fails.

- [x] **Step 2: Implement the profile and actions**

Render balances and history from `debt_get` only. Mutations receive amounts in cents from `parseDollarsToCents`.

- [x] **Step 3: Integrate customer debt history and routes**

Add `/debts/new`, `/debts/:debtId`, `/debts/:debtId/edit`; replace the customer profile placeholder; keep customer and guarantor links working.

- [x] **Step 4: Verify build**

Run: `npm run build`
Expected: success.

- [x] **Step 5: Commit**

```bash
git add src/features/debts/DebtFormPage.tsx src/features/debts/DebtProfilePage.tsx src/features/customers/CustomerProfilePage.tsx src/app/router.tsx
git commit -m "feat: add debt forms, actions, and customer history"
```

### Task 7: Frontend tests

**Files:**
- Create: `src/features/debts/debts.test.tsx`
- Modify: `src/features/customers/customers.test.tsx`
- Modify: `src/lib/money.test.ts`

**Behavior to pin:**
- List renders backend customer, amount, balance, overdue marker, and sends selected filters.
- Create form loads active customers/guarantors, converts `12.34` to `1234`, and sends `debt_create`.
- Edit form sends only metadata fields and does not send an amount.
- Profile renders backend figures and history; increase calls `debt_increase` with parsed cents.
- Correction is disabled when `allocationCount > 0`.
- Cancel requires a reason and calls `debt_cancel`.
- Customer profile renders its debt rows and links to debt profiles.

- [x] **Step 1: Write the debt workflow tests**

Mock `@tauri-apps/api/core`; return unlocked auth status by default; handle only the commands each test needs.

- [x] **Step 2: Run and confirm failures**

Run: `npm test -- src/features/debts/debts.test.tsx`
Expected: failures for missing selectors/commands if implementation differs.

- [x] **Step 3: Fix implementation or test selectors until green**

Run: `npm test`
Expected: all test files pass.

- [x] **Step 4: Commit**

```bash
git add src/features/debts/debts.test.tsx src/features/customers/customers.test.tsx src/lib/money.test.ts
git commit -m "test: cover debt workflows"
```

### Task 8: Full gate and documentation

**Files:**
- Modify: `README.md`, `CHANGELOG.md`
- Modify: `docs/superpowers/plans/2026-12-12-milestone-5-debts.md`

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

Set README status to Milestone 5 complete with Milestone 6 next. Add a Milestone 5 changelog section covering debt creation, corrections, adjustments, cancellation, guarantor links, list filters, history, migration 0002, and test counts.

- [x] **Step 4: Check off this plan and record evidence**

Record the passing commands, test counts, migration version, and commit hashes.

## Review Focus

- Correcting an original amount after a reversed allocation must be rejected; reversed allocations still count as allocation history.
- Decreasing below the paid amount must be rejected with no adjustment, balance, event, or audit row left behind.
- Cancelling a debt with a valid allocation must be rejected with no status, balance, event, or audit change.
- Date boundaries: debt date today is allowed, tomorrow is rejected; due date equal to debt date is allowed; no due date is never overdue.
- Archived records: an archived customer cannot receive a new debt, and an archived guarantor cannot be newly linked, but existing links and archived profiles must remain readable.
- Repeated actions: a second cancellation must be rejected and must not write a second balance-clearing adjustment.

## Execution Evidence

- Branch: `milestone-5-debts` (base `461aedd`, plan commit `91f8ec3`)
- Commits: Task 1 `61bdaa6`, Task 2 `9a745f2`, Task 3 `dbc39fa`, Task 4 `14caf82`, Task 5 `1b659c4`, Task 6 `9631087`, Task 7 `97f00c6`, Task 8 (this commit)
- Migration version: `0002_original_amount_correction.sql` applied automatically by `Database::connect`
- Full gate (2026-12-13): `npm run lint` exit 0; `npm run format:check` exit 0; `npm run build` exit 0; `npm test` exit 0 — 35 passed across 7 files; `cargo fmt -- --check` exit 0; `cargo clippy --all-targets -- -D warnings` exit 0; `cargo check` exit 0; `cargo test` exit 0 — 51 passed (7 unit, 9 auth, 8 customers, 10 database, 12 debts, 4 guarantors, 1 migrations)
- Review fix pass (this commit): metadata edits keep existing archived guarantor links (only newly added links are rejected), cancel refreshes the debt profile, and a correction that would make the balance negative returns a conflict instead of an internal error; +2 debt integration tests and +1 frontend test.
