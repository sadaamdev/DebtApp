-- 0002_original_amount_correction.sql
-- Purpose: allow signed original-amount correction history rows without
-- double-counting them in the balance invariant. The debt's
-- original_amount_cents column stores the corrected value; correction rows
-- are append-only history.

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

INSERT INTO financial_adjustments_v2
    (id, debt_id, type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at)
SELECT id, debt_id, type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at
FROM financial_adjustments;

DROP TABLE financial_adjustments;
ALTER TABLE financial_adjustments_v2 RENAME TO financial_adjustments;

CREATE INDEX idx_adjustments_debt ON financial_adjustments (debt_id);
CREATE INDEX idx_adjustments_date ON financial_adjustments (business_date);

CREATE TRIGGER trg_adjustments_no_update
BEFORE UPDATE ON financial_adjustments
BEGIN
    SELECT RAISE(ABORT, 'financial adjustments are append-only');
END;

CREATE TRIGGER trg_adjustments_no_delete
BEFORE DELETE ON financial_adjustments
BEGIN
    SELECT RAISE(ABORT, 'financial adjustments are append-only');
END;
