-- M6 is the first payment-writing milestone. No released database contains
-- payment_allocations or payment_reversals rows, so standalone payment rows
-- (if any) can be copied safely. A hand-edited database with child rows
-- aborts on the foreign-key check when payments is dropped instead of
-- silently losing history.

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
