# Financial Logic

Authoritative specification for money math. Implementation must match `Debt.md` §§4-6, 9, 15-16, the rules in `BUSINESS_RULES.md`, the schema in `DATABASE_SCHEMA.md`, and decisions D1-D15 in `ARCHITECTURE.md`.

## Principles

1. Money is stored and computed as integer cents (USD). Floating point is never used on financial paths.
2. The Rust backend is the only authority for validation, allocation, adjustments, reversals, balances, and status.
3. The frontend displays backend results; it never computes authoritative balances.
4. Every financial mutation runs in one SQLite transaction opened with `BEGIN IMMEDIATE`: validate, write rows, update balances/status, verify invariants, write the audit entry, then commit. Any failure rolls back everything.
5. History is append-only. Payments are reversed, debts are cancelled, corrections are adjustments. Rows with financial history are never deleted or rewritten.

## Core Definitions

| Term | Definition |
|---|---|
| Charged amount | `original_amount_cents` plus increase adjustments minus decrease adjustments; `original_amount_correction` rows are excluded because they update the original column |
| Paid amount | Sum of allocations belonging to valid (non-reversed) payments |
| Outstanding balance | Charged amount minus paid amount; never negative |
| Active debt | Status `active` with outstanding balance greater than zero |
| Paid debt | Status `paid` with outstanding balance equal to zero |
| Cancelled debt | Status `cancelled`; excluded from receivables and from allocations |
| Overdue | Active debt with a due date before today and outstanding balance greater than zero |
| Business date | Local calendar date stored as `YYYY-MM-DD`; never UTC-converted |

## Authoritative Balance SQL

This query must return zero rows inside every financial transaction after the writes are applied:

```sql
SELECT d.id
FROM debts d
LEFT JOIN (
  SELECT debt_id,
         SUM(CASE type
               WHEN 'increase' THEN amount_cents
               WHEN 'decrease' THEN -amount_cents
               ELSE 0
             END) AS delta
  FROM financial_adjustments
  GROUP BY debt_id
) adj ON adj.debt_id = d.id
LEFT JOIN (
  SELECT pa.debt_id, SUM(pa.amount_cents) AS paid
  FROM payment_allocations pa
  JOIN payments p ON p.id = pa.payment_id
  WHERE p.status = 'valid'
  GROUP BY pa.debt_id
) paid ON paid.debt_id = d.id
WHERE d.current_balance_cents <>
      d.original_amount_cents + COALESCE(adj.delta, 0) - COALESCE(paid.paid, 0);
```

`original_amount_correction` rows contribute zero because `original_amount_cents` already stores the corrected value; they are signed history rows.

The status consistency queries in `DATABASE_SCHEMA.md` must also pass. A violation aborts the transaction.

## Status Transitions

| From | To | Trigger |
|---|---|---|
| active | paid | Balance reaches zero through allocation or a decrease/correction adjustment |
| paid | active | Payment reversal or an increase adjustment restores balance above zero |
| active | cancelled | Cancellation with no valid allocations (records a decrease adjustment for the remaining balance) |
| paid | cancelled | Cancellation with no valid allocations and zero balance |

Cancelled is terminal. Payments, allocations, adjustments, and original amount corrections cannot target a cancelled debt.

## Payment Allocation

A payment records money received from one customer and allocates it across that customer's outstanding debts.

Rules:

1. Payment amount must be greater than zero.
2. Payment date must not be in the future and must not precede the debt date of any debt it covers.
3. Every allocation targets a debt owned by the same customer, not cancelled, with balance greater than zero.
4. Each allocation amount must be greater than zero and must not exceed the debt's current balance.
5. The sum of allocations must equal the payment amount exactly.
6. The payment amount must not exceed the customer's total outstanding balance across non-cancelled debts at the time of recording.
7. Allocations are traceable: payment, debt, amount, previous balance, new balance.
8. The same debt may appear only once per payment (`UNIQUE(payment_id, debt_id)`).
9. All writes, balance updates, events, receipt number, and audit entry occur in one transaction.

Allocation order when the backend suggests or auto-selects debts: oldest debt date first, then `created_at`, then `id`.

Pseudocode:

```text
allocate(payment, targets):
  assert payment.amount_cents > 0
  assert payment.payment_date <= today
  assert sum(targets.amount_cents) == payment.amount_cents
  assert payment.amount_cents <= customer_total_outstanding(payment.customer_id)

  for target in targets ordered by (debt_date, created_at, id):
    debt = lock_debt(target.debt_id)
    assert debt.customer_id == payment.customer_id
    assert debt.status != 'cancelled'
    assert payment.payment_date >= debt.debt_date
    assert target.amount_cents > 0
    assert target.amount_cents <= debt.current_balance_cents

    insert allocation(payment_id, debt_id, amount_cents,
                      previous_balance_cents = debt.current_balance_cents,
                      new_balance_cents = debt.current_balance_cents - amount_cents)
    update debt.current_balance_cents -= amount
    update debt.status = (current_balance_cents == 0 ? 'paid' : 'active')
    insert financial_event(payment_allocated, balance_before, balance_after,
                           balance_effect = -amount)

  assert invariants()
```

Partial payments leave the debt `active`. A payment that clears a debt sets it to `paid` in the same transaction.

## Adjustments

Adjustments change what a customer is charged. Every adjustment stores: ID, customer, debt, type, signed effect, previous balance, new balance, reason (required), administrator, business date, UTC timestamp.

| Type | Rules |
|---|---|
| increase | Amount greater than zero; new balance = previous + amount; charged increases |
| decrease | Amount greater than zero; new balance = previous - amount; new balance must not be negative and the resulting charged amount must not fall below the paid amount |
| original_amount_correction | Signed non-zero delta, positive or negative; allowed only while the debt has never had any allocation, including reversed allocations; updates `original_amount_cents` and records the delta; excluded from the charged-amount sum; new balance must not be negative |

Debt decreases cannot reduce the charged amount below the amount already paid. A debt with valid allocations cannot be cancelled; cancellation uses a decrease adjustment for the full remaining balance plus the `debt_cancelled` event.

## Debt Cancellation

1. Lock the debt.
2. Reject if any valid (non-reversed) allocation exists.
3. If the balance is greater than zero, record a `decrease` adjustment equal to the full remaining balance with a required reason.
4. Insert a `debt_cancelled` financial event and set status `cancelled`.
5. Verify invariants and write the audit entry. The debt row is never deleted.

## Payment Reversal

A payment is reversed as a whole, exactly once, with a required reason.

1. Lock the payment. Reject unless status is `valid`.
2. Insert a `payment_reversals` row (payment, reason, administrator, timestamp).
3. For each allocation: increase the debt balance by the allocated amount, set `paid` back to `active` when the balance becomes positive, and insert a `payment_reversed` financial event with before/after balances.
4. Set the payment status to `reversed` and `reversed_at`. The guard trigger allows this transition only once.
5. Mark the receipt as reversed. The receipt number is never reused.
6. Verify invariants and write the audit entry.

Reversal does not delete the payment, its allocations, or the receipt.

## Receipt Numbering (D1)

- Format: `RCPT-{YYYY}-{NNNNNN}` per business year, for example `RCPT-2026-000001`.
- The sequence row is advanced with an `UPDATE ... RETURNING` inside the same transaction that inserts the payment. A rollback rolls back the sequence, so numbers are gap-free.
- Numbers are unique and never reused.
- A reprint keeps the original number and is labelled `COPY`; a reversal labels the receipt `REVERSED` with the reversal date and reference.

## Imports

- Imported debts keep their original debt date, use `source_type = 'imported'`, and never invent payments or guarantor details.
- Imported payments record real historical payments with `source_type = 'imported'` and `receipt_number = NULL`; they create normal allocations and financial events (`imported_payment`) and do not generate receipts.
- Imported payments are excluded from "collected today"; imported debts are excluded from "new debt today". Every other metric and report uses the plain definitions: outstanding, status counts, overdue, collections, payment-method totals, and statements include imported records on their original business dates. Overdue has no import toggle.
- One confirmed import file executes in a single transaction. Totals must reconcile with the validated preview (reference sample: 3 debts, total 422700 cents).
- Duplicate execution is blocked globally by file SHA-256 and row hash; likely duplicates require explicit confirmation before execution.

## Dashboard and Reports

- "Collected today" counts valid (not reversed) payments whose payment date is today and whose `source_type` is not `imported`. "New debt today" counts debts with today's debt date and excludes `source_type = 'imported'`.
- Total outstanding is the sum of outstanding balances across non-cancelled debts. Unpaid means active with zero paid; partial means active with paid greater than zero; paid means status `paid`; overdue uses the plain definition in the status table.
- Imported records count in outstanding, status, overdue, collections, payment-method, import-batch, and statement reports on their original dates. Only the two dashboard "today" metrics exclude them.
- Report money is computed in Rust from integer cents and returned as integer cents plus labels. The frontend formats and renders; it never recomputes a total.
- Report totals are sums of the displayed rows for the same requested filters. Exports re-run the same backend query, so CSV, Excel, and PDF totals match the screen.
- The customer statement replays `financial_events` chronologically by business date, occurrence time, and row order. Opening balance plus the sum of row effects equals the closing balance; an unbounded statement closes at the customer's current outstanding.

## Business Dates

- Debt date, payment date, adjustment date, reversal business date, import opening date, and reports use local business dates stored as `YYYY-MM-DD`.
- Business dates are compared as calendar dates, never converted through UTC.
- Timestamps (`created_at`, `updated_at`, `reversed_at`) are ISO-8601 UTC and are not used to decide overdue or "today" status.

## Idempotency

`payments.request_id` is unique. A repeated request returns the existing payment result without creating a second payment or second receipt. A repeated request whose canonical payload (customer, payment date, amount, method, reference, notes, and allocation set) matches the recorded payment returns that result and writes nothing, including no receipt number; the allocation set is compared as a map, so submission order does not matter. Reusing a request ID with different details is rejected as a conflict: nothing is written and no receipt number is consumed.

## Financially Invalid States (must never commit)

- Negative outstanding balance.
- Paid amount greater than charged amount.
- Status `paid` with a non-zero balance, or status `active` with a zero balance.
- Payment allocations not summing to the payment amount.
- A financial mutation without a matching audit entry.
- A balance that disagrees with the authoritative SQL above.

## Mandatory Test Vectors

| # | Scenario | Milestone |
|---|---|---|
| 1 | 500.00 debt, 200.00 payment leaves 300.00 outstanding | M6 |
| 2 | 500.00 debt, 200.00 + 300.00 payments mark the debt paid | M6 |
| 3 | One payment splits across two debts and clears both | M6 |
| 4 | Allocation greater than a debt balance is rejected | M6 |
| 5 | Payment greater than the customer's total outstanding is rejected | M6 |
| 6 | Reversal restores balances and status | M6 |
| 7 | Double reversal is rejected | M6 |
| 8 | Audit failure rolls the whole operation back | M2 |
| 9 | Duplicate request ID produces exactly one payment | M6 |
| 10 | Cancelling a debt with active allocations is rejected | M5 |
| 11 | A decrease that takes charged below paid is rejected | M5 |
| 12 | Future or before-debt payment dates are rejected | M6 |
| 13 | Suggested allocation follows oldest-first order | M6 |
| 14 | Reference import yields 3 debts totaling 4227.00, blank fields null, same-name customers separate | M8 |
| 15 | Re-importing the same file is blocked | M8 |
| 16 | Imported payments have no receipt and are excluded from collected today | M8 |
| 17 | Restored backup reproduces every balance, including on a second computer via the recovery passphrase | M10 |
| 18 | Dashboard and report fixtures reconcile: outstanding 1300.00, collected today 500.00, new debt today 3 debts / 1800.00; statement opening plus effects equals closing | M9 |

## Worked Example (Test 1 and 2)

```text
Debt: original 50000, no adjustments, no allocations.
Payment A: 20000 allocated -> previous 50000, new 30000, status active.
Payment B: 30000 allocated -> previous 30000, new 0, status paid.
Paid amount = 50000; charged = 50000; outstanding = 0.
```

## Cross-References

- Rules and terminology: `BUSINESS_RULES.md`
- Tables, constraints, triggers, invariant SQL: `DATABASE_SCHEMA.md`
- Transaction, IPC, and money decisions: `ARCHITECTURE.md` (D1-D15)
- Required tests and commands: `TESTING.md`
- Backup consequences and restore verification: `BACKUP_AND_RESTORE.md`
