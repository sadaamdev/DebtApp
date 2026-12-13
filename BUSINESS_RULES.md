# Business Rules

Source: `Debt.md` sections 3-6, 9, 15-16. These rules are enforced in Rust, not in the UI.

## Definitions

- **Charged amount**: original debt amount plus all signed adjustments.
- **Paid amount**: sum of allocations from valid (non-reversed) payments.
- **Outstanding balance**: charged amount minus paid amount. Never negative.
- **Active debt**: status `active` with balance above zero (or kept active until settled).
- **Overdue**: active, due date present, due date before today, balance above zero.
- **Business date**: local calendar date, stored `YYYY-MM-DD`, never converted to UTC.

## Customers

1. Customer names are not unique; warn on possible duplicates but allow the record.
2. Archive only when the outstanding balance is zero. Archived customers keep all history.
3. A customer with financial records is never hard-deleted.
4. Name, phone, address and notes are editable; edits are audited.

## Guarantors

1. A debt may have zero, one or more guarantors.
2. A guarantor is never automatically liable; the relationship is informational.
3. Guarantor links preserve history; removing a link does not delete the guarantor.
4. Guarantors may be archived at any time.

## Debts

1. Original amount must be greater than zero and cannot exceed a sane upper bound configured in validation.
2. Debt date is required and cannot be in the future.
3. Due date is optional and, when present, must not be before the debt date.
4. Original amount may be corrected only while the debt has no allocations ever, including reversed allocations; the correction is an adjustment record of type `original_amount_correction`, not a silent update.
5. A debt with active allocations cannot be cancelled.
6. Cancelling sets status `cancelled` and records an audit entry; rows are never deleted.
7. A debt without a due date is never overdue.
8. Imported debts keep their original debt date and are marked `source_type = 'imported'`.

## Payments

1. Payment date is required, cannot be in the future, and cannot be before the earliest debt date receiving allocation.
2. Amount must be greater than zero and is stored in cents.
3. Allocation order defaults oldest debt first (debt date, then id).
4. Allocation may not exceed a debt's outstanding balance; total allocation may not exceed the customer's total outstanding.
5. Payments are allocated, never edited. Mistakes are corrected by reversing the whole payment and recording a new payment.
6. A payment is reversed at most once, with a required reason; reversal restores balances and marks the receipt REVERSED.
7. Submitting the same request ID twice must not create a second payment.
8. Methods: Cash, EVC Plus, Sahal, Premier Wallet, Bank Transfer, Other. "Other" requires a reference.
9. A payment produces at most one receipt.
10. Imported historical payments are marked and create no receipt numbers.

## Receipts

1. Receipt numbers follow `RCPT-{YYYY}-{NNNNNN}` from a yearly sequence; gap-free and never reused.
2. Receipt content: company name/logo, receipt number, customer name/phone, payment date, amount, method, debts covered, allocation amounts, balance per covered debt and total customer balance after payment, administrator reference and notes.
3. Receipt values are snapshotted at payment time; reprints never change the original.
4. Reprint keeps the number, is marked COPY and creates no payment.
5. A reversed payment's receipt is marked REVERSED with reversal date and reference.

## Adjustments

1. Types: increase, decrease, original amount correction.
2. A reason is required.
3. Decreasing cannot take the balance below the amount already paid.
4. Every adjustment records: ID, customer, debt, type, amount, previous balance, new balance, reason, administrator, business date and UTC timestamp.
5. Adjustments are never edited or deleted; mistakes are corrected by another adjustment.

## Imports

1. Method A records opening outstanding balances: name, phone if known, guarantor if known, outstanding amount, opening balance date, notes. The administrator supplies the opening balance date per record or batch. Never invent debt dates, payments, original amounts or guarantor details; label records as opening balances.
2. Method B records known historical transactions: original amount, debt date, payments, payment dates and references. Imported records are marked, create no new receipts and count in reports on their original dates, never the import date. Rows with unknown dates are rejected or converted to Method A; never invent a date.
3. Workflow: file selection, validation, column mapping, preview, missing-field detection, duplicate detection, invalid amount detection, customer matching, error report, confirmation, execution in one transaction, summary.
4. Never silently discard rows. Any invalid row blocks the whole file; provide a downloadable error report.
5. Every import records a batch with file name, file SHA-256 and row references.
6. Block re-importing the same file or row, including after rename, using the file fingerprint and normalized row hashes.
7. Show possible duplicate customers; never merge customers by name alone.
8. Ambiguous customer matches require an explicit per-row decision; an exact normalized phone may be suggested automatically.

## Audit and deletion

1. Every financial operation and security event writes an immutable audit entry in the same transaction.
2. Financial history is append-only: no silent deletes or overwrites of financial records.
3. Only non-financial drafts or empty scaffolding data may be deleted.
4. If any audit insert fails, the whole transaction rolls back.
