# Milestone 4 — Customers and Guarantors Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Deliver complete customer and guarantor management: validated CRUD, search and status filters, duplicate-name warnings, archive/restore rules, customer balance summaries from the backend, and profile shells with guarantor links.

**Architecture:** Rust services own validation, persistence, archive guards, summaries, and audit writes. Tauri commands are thin session-protected wrappers. React pages render backend results only; money is formatted for display but never calculated as an authority. Guarantor-to-debt links are read through `debt_guarantors`; link mutation belongs to Milestone 5.

**Tech Stack:** Rust, SQLx/SQLite, Tauri v2, React 19, TanStack Query, React Router, Vitest + React Testing Library.

**Spec:** `IMPLEMENTATION_PLAN.md` (Milestone 4), `REQUIREMENTS.md` FR-3/FR-4, `BUSINESS_RULES.md` §§2-3, `DATABASE_SCHEMA.md` §§3.1-3.4, `ARCHITECTURE.md` D8/D13, `Debt.md` §§3.2-3.3 and §12.

## Global Constraints

- Money is integer cents (USD); all balances and summaries come from Rust/SQL, never frontend arithmetic.
- Names are not unique. Duplicate names produce a warning, never an automatic merge.
- Phone numbers are optional contact data, never identity. Store the entered value and a digits-only normalized value.
- Customers may be archived only at zero outstanding balance. Guarantors may be archived at any time. No hard deletes.
- Archived records remain visible through the `archived` and `all` filters and can be restored.
- Every mutation requires an unlocked session, runs in one `write_session` transaction, and writes its audit entry in that transaction.
- Audit actions: `customer_created`, `customer_updated`, `customer_archived`, `customer_restored`, `guarantor_created`, `guarantor_updated`, `guarantor_archived`, `guarantor_restored`.
- Validation limits are implementation choices: name 200 characters, phone 32 characters and 7-15 digits when present, address 500 characters, notes 2000 characters. Blank optional fields become `NULL`.
- `npm run lint`, `npm run format:check`, `npm run build`, `npm test`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo check`, and `cargo test` must pass.

---

### Task 1: Customer service and shared contact validation

**Files:**
- Create: `src-tauri/src/services/contacts.rs`
- Create: `src-tauri/src/services/customers.rs`
- Modify: `src-tauri/src/services/mod.rs`
- Modify: `src-tauri/src/services/audit.rs`
- Test: `src-tauri/tests/customers.rs`

**Interfaces:**
- `contacts::ContactInput { name: String, phone: Option<String>, address: Option<String>, notes: Option<String> }`
- `contacts::CleanContact { name: String, phone: Option<String>, phone_normalized: Option<String>, address: Option<String>, notes: Option<String> }`
- `contacts::clean_contact(input: ContactInput) -> AppResult<CleanContact>`
- `contacts::phone_digits(value: &str) -> String`
- `contacts::ContactRef { id, name, phone, status }` (Serialize, camelCase)
- `audit::insert_for_entity(connection, action, entity_type, entity_id, administrator, details) -> AppResult<()>`
- `customers::Customer`, `CustomerSummary`, `CustomerProfile`, and:
  - `list(db, state, search: Option<String>, status: Option<String>) -> AppResult<Vec<Customer>>`
  - `get(db, state, customer_id: &str) -> AppResult<CustomerProfile>`
  - `create(db, state, input: ContactInput) -> AppResult<Customer>`
  - `update(db, state, customer_id: &str, input: ContactInput) -> AppResult<Customer>`
  - `archive(db, state, customer_id: &str) -> AppResult<Customer>`
  - `restore(db, state, customer_id: &str) -> AppResult<Customer>`
  - `duplicates(db, state, name: &str, exclude_id: Option<&str>) -> AppResult<Vec<ContactRef>>`

**Behavior:**
- List filters default to `active`; accepted filters are `active`, `archived`, and `all`. Sort active before archived, then name case-insensitively.
- Search matches a case-insensitive name substring or a digits-only phone substring. An empty search returns all rows for the selected status.
- List rows include `outstanding_cents` (sum of non-cancelled debt balances), `active_debt_count`, and `overdue_debt_count` (active balance, due date before today).
- Profile summary: `total_debt_cents` = sum of all recorded original amounts; `total_paid_cents` = valid payment allocations; `outstanding_cents` = non-cancelled current balances; plus active, paid, and overdue counts.
- Profile guarantors are distinct guarantors reached through the customer's debts and `debt_guarantors`.
- Create/update trim and validate contact fields. Duplicate-name lookup compares trimmed names case-insensitively and excludes the edited customer.
- Archive checks outstanding balance inside the same transaction and returns `Conflict("A customer with an outstanding balance cannot be archived.")` without writing. Restore clears `archived_at`.
- Audit entity type is `customer`; details include at least the customer name.

- [x] **Step 1: Write failing customer integration tests**

Create `src-tauri/tests/customers.rs` with a temporary database helper, `SecurityState::new([9u8; 32].to_vec())`, and `auth::setup(...)` before each case. Cover:

```rust
#[tokio::test]
async fn create_normalizes_phone_and_audits() // +961 (70) 123-456 -> 96170123456; audit customer_created

#[tokio::test]
async fn duplicate_names_warn_but_are_allowed() // same trimmed name twice; duplicates() excludes self

#[tokio::test]
async fn invalid_names_and_phones_are_rejected() // blank, >200 name, letters in phone, 6 digits, 16 digits

#[tokio::test]
async fn customers_with_the_same_phone_remain_distinct() // names not unique; phone not identity

#[tokio::test]
async fn search_and_status_filters_return_expected_rows() // name, phone, active/archived/all

#[tokio::test]
async fn list_and_profile_summaries_come_from_debts_and_payments() // seed 500 debt, 200 allocation; total 500, paid 200, outstanding 300, overdue 1

#[tokio::test]
async fn archive_requires_zero_outstanding_balance() // blocked at 300; succeeds after paid; archived filters; restore

#[tokio::test]
async fn profile_includes_guarantors_linked_through_debts() // seed debt_guarantors link; profile.guarantors has it
```

- [x] **Step 2: Run the new tests and confirm they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test customers`
Expected: compile failure because `services::contacts` and `services::customers` do not exist.

- [x] **Step 3: Implement shared validation and customer service**

Add `contacts.rs`, `customers.rs`, extend the audit helper, and export both modules from `services/mod.rs`. Use `auth::require_session` at the start of every public service function. Use `db.write_session` for mutations and require the archive balance check inside that transaction.

- [x] **Step 4: Run the customer tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test customers`
Expected: all tests pass.

### Task 2: Guarantor service and link profiles

**Files:**
- Create: `src-tauri/src/services/guarantors.rs`
- Modify: `src-tauri/src/services/mod.rs`
- Test: `src-tauri/tests/guarantors.rs`

**Interfaces:**
- `guarantors::Guarantor { id, name, phone, address, notes, status, archived_at, created_at, updated_at, linked_debt_count, linked_customer_count }`
- `guarantors::GuarantorDebt { debt_id, customer_id, customer_name, description, original_amount_cents, current_balance_cents, debt_date, due_date, status }`
- `guarantors::GuarantorProfile { guarantor, debts: Vec<GuarantorDebt> }`
- `list(db, state, search, status)`, `get(db, state, guarantor_id)`, `create`, `update`, `archive`, `restore` with the same shapes as customers.

**Behavior:**
- List/profile include linked debt and distinct customer counts from `debt_guarantors`.
- Profile debts show customer name, dates, original/current balances, and status, newest business date first.
- Guarantors can be archived even while linked. No balance guard is applied.
- Guarantor is never treated as liable: no outstanding total is presented as the guarantor's debt.

- [x] **Step 1: Write failing guarantor integration tests**

Create `src-tauri/tests/guarantors.rs` covering:

```rust
#[tokio::test]
async fn create_update_and_audit_guarantors()

#[tokio::test]
async fn guarantors_can_be_archived_while_linked_and_restored()

#[tokio::test]
async fn list_search_and_status_filters_work()

#[tokio::test]
async fn profile_lists_linked_debts_and_distinct_customers()
```

- [x] **Step 2: Run the new tests and confirm they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test guarantors`
Expected: compile failure because `services::guarantors` does not exist.

- [x] **Step 3: Implement the guarantor service**

Reuse `contacts::clean_contact`, `auth::require_session`, `audit::insert_for_entity`, and `db.write_session`. Audit entity type is `guarantor`.

- [x] **Step 4: Run the guarantor tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test guarantors`
Expected: all tests pass.

### Task 3: Tauri commands

**Files:**
- Create: `src-tauri/src/commands/customers.rs`
- Create: `src-tauri/src/commands/guarantors.rs`
- Modify: `src-tauri/src/commands/mod.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces (command names):**
- `customers_list`, `customer_get`, `customer_create`, `customer_update`, `customer_duplicates`, `customer_archive`, `customer_restore`
- `guarantors_list`, `guarantor_get`, `guarantor_create`, `guarantor_update`, `guarantor_archive`, `guarantor_restore`

Commands accept `State<'_, Database>` and `State<'_, SecurityState>`, delegate to the services, and accept nullable optional strings. `customer_create`/`customer_update` arguments are `name`, `phone`, `address`, `notes`; `guarantor_*` mirror them.

- [x] **Step 1: Add thin command handlers**

Build `ContactInput` from command arguments and call the matching service function. Do not duplicate validation or SQL in commands.

- [x] **Step 2: Register the commands**

Add the modules to `commands/mod.rs` and all fourteen handlers to `tauri::generate_handler!` in `lib.rs`.

- [x] **Step 3: Verify the Rust boundary**

Run: `cargo check --manifest-path src-tauri/Cargo.toml`
Expected: success.

- [x] **Step 4: Run all Rust tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml`
Expected: all unit and integration tests pass.

### Task 4: Customer frontend

**Files:**
- Create: `src/lib/money.ts`
- Create: `src/features/contacts/StatusBadge.tsx`
- Create: `src/features/customers/api.ts`
- Create: `src/features/customers/CustomersPage.tsx`
- Create: `src/features/customers/CustomerFormPage.tsx`
- Create: `src/features/customers/CustomerProfilePage.tsx`
- Create: `src/components/ui/textarea.tsx`
- Modify: `src/components/layout/AppLayout.tsx`
- Modify: `src/app/router.tsx`

**Interfaces:**
- `formatCents(cents: number): string` uses `Intl.NumberFormat("en-US", { style: "currency", currency: "USD" })` and integer-cent division only for display.
- `customersApi.list(search: string, status: "active" | "archived" | "all")`, `get(id)`, `create(input)`, `update(id, input)`, `duplicates(name, excludeId?)`, `archive(id)`, `restore(id)`.
- `Customer`, `CustomerSummary`, `CustomerProfile`, and `ContactRef` mirror backend camelCase fields exactly.

**Behavior:**
- `/customers` shows a searchable, status-filtered table with name, phone, outstanding balance, active debt count, status, and view/edit/archive/restore actions.
- Archive is disabled with an explanatory title when `outstandingCents > 0`.
- `/customers/new` and `/customers/:customerId/edit` share a form. On submit, duplicate-name lookup runs first; matches show a warning and require an explicit confirmation checkbox before saving.
- `/customers/:customerId` shows contact details, status, archive/restore, four summary figures from the backend, and linked guarantors. Debts/history remain a clearly labeled M5 placeholder.
- Invalidations after mutations refresh list and profile queries.

- [x] **Step 1: Add money formatting and shared UI**

Implement `money.ts`, `StatusBadge.tsx`, and `textarea.tsx` using existing design tokens.

- [x] **Step 2: Implement the customer API and pages**

Implement the list, form, and profile with TanStack Query. Use backend errors via `IpcError`; never calculate a balance in React.

- [x] **Step 3: Wire routes and navigation**

Replace the customers placeholder with the real routes. Add a `Guarantors` navigation item with a suitable Lucide icon.

- [x] **Step 4: Verify TypeScript and production build**

Run: `npm run build`
Expected: success.

### Task 5: Guarantor frontend

**Files:**
- Create: `src/features/guarantors/api.ts`
- Create: `src/features/guarantors/GuarantorsPage.tsx`
- Create: `src/features/guarantors/GuarantorFormPage.tsx`
- Create: `src/features/guarantors/GuarantorProfilePage.tsx`
- Modify: `src/app/router.tsx`

**Interfaces:**
- `guarantorsApi.list/get/create/update/archive/restore` matching the command names.
- `Guarantor`, `GuarantorDebt`, `GuarantorProfile` mirror backend camelCase fields.

**Behavior:**
- `/guarantors` lists linked debt/customer counts, search, status filter, view/edit/archive/restore.
- Archive is always enabled for active guarantors, including linked records.
- `/guarantors/new` and `/guarantors/:guarantorId/edit` share a validated contact form.
- `/guarantors/:guarantorId` shows contact details and linked debts with customer links, dates, balances, and status.

- [x] **Step 1: Implement the guarantor API and pages**

Follow the customer page structure and reuse `StatusBadge`, money formatting, buttons, inputs, and textarea.

- [x] **Step 2: Wire routes**

Add list, create, profile, and edit routes. Keep customer and guarantor profile links working both ways.

- [x] **Step 3: Verify TypeScript and build**

Run: `npm run build`
Expected: success.

### Task 6: Frontend tests

**Files:**
- Create: `src/features/customers/customers.test.tsx`
- Create: `src/features/guarantors/guarantors.test.tsx`
- Create: `src/lib/money.test.ts`
- Modify: `src/app/router.test.tsx`

**Interfaces:** Mock `@tauri-apps/api/core` exactly as the auth tests do; return unlocked auth status by default.

- [x] **Step 1: Update the router test navigation list**

Add `Guarantors` to the expected sidebar links and keep the dashboard assertion.

- [x] **Step 2: Test customer workflows**

Cover:
- list renders backend names, formatted outstanding amounts, and overdue counts;
- search and status filter invoke `customers_list` with the selected values;
- archive is disabled at a non-zero balance and calls `customer_archive` at zero;
- duplicate-name warning appears, and `customer_create` is only called after confirmation;
- profile summary renders backend totals and linked guarantors.

- [x] **Step 3: Test guarantor workflows**

Cover list counts, create/update, archive while linked, and profile linked debts/customers.

- [x] **Step 4: Test money formatting and run the frontend suite**

Run: `npm test`
Expected: all tests pass.

### Task 7: Verification and documentation

**Files:**
- Modify: `README.md`
- Modify: `CHANGELOG.md`
- Modify: `docs/superpowers/plans/2026-12-12-milestone-4-customers-guarantors.md`

- [x] **Step 1: Run the full gate**

Run: `npm run lint`, `npm run format:check`, `npm run build`, `npm test`, `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`, `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`, `cargo check --manifest-path src-tauri/Cargo.toml`, and `cargo test --manifest-path src-tauri/Cargo.toml`.

- [x] **Step 2: Fix every failure**

Do not mark the milestone complete until every command exits successfully.

- [x] **Step 3: Update status evidence**

Set README status to Milestone 4 complete with Milestone 5 next. Add a Milestone 4 changelog section covering customer/guarantor CRUD, search, duplicate warnings, archive guards, profile summaries, read-only guarantor links, and test counts.

- [x] **Step 4: Check off this plan and record evidence**

Mark every completed checkbox and summarize the passing commands and test counts.

## Review Focus

- Archiving a customer after a payment reduces the balance to zero must succeed; archiving at any positive balance must fail with no status/audit change.
- Duplicate-name warnings must not block two genuinely different customers; two customers with the same phone must both save.
- Phone normalization must never treat phone as identity or required data; blanks must round-trip as `NULL`.
- Archived customers/guarantors must remain reachable through filters and profiles, and restoring must not alter financial history.
- Guarantor links must never imply liability; profiles show linked debts but no guarantor balance total, and archiving a linked guarantor must succeed.
- Summaries must match SQL after seeded debts and a valid payment; no frontend-computed balance is accepted as authoritative.

## Execution Evidence

Completed on 2026-12-12. Full gate:

| Command | Result |
| --- | --- |
| `npm run lint` | pass |
| `npm run format:check` | pass |
| `npm run build` | pass |
| `npm test` | 25 passed (6 files) |
| `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` | pass |
| `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` | pass |
| `cargo check --manifest-path src-tauri/Cargo.toml` | pass |
| `cargo test --manifest-path src-tauri/Cargo.toml` | 36 passed (7 unit, 9 auth, 8 customers, 8 database, 4 guarantors) |

Commits on branch `milestone-4-customers-guarantors`: customer service, guarantor service, Tauri commands, customer/guarantor screens, and frontend tests.
