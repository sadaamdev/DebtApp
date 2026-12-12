CREATE TABLE customers (
    id TEXT NOT NULL PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    phone TEXT,
    phone_normalized TEXT,
    address TEXT,
    notes TEXT,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived')),
    archived_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

CREATE TABLE guarantors (
    id TEXT NOT NULL PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    phone TEXT,
    phone_normalized TEXT,
    address TEXT,
    notes TEXT,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived')),
    archived_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

CREATE TABLE import_batches (
    id TEXT NOT NULL PRIMARY KEY,
    file_name TEXT NOT NULL,
    file_sha256 TEXT NOT NULL,
    file_size_bytes INTEGER NOT NULL CHECK (file_size_bytes >= 0),
    method TEXT NOT NULL CHECK (method IN ('opening_balance', 'known_history')),
    status TEXT NOT NULL CHECK (status IN ('completed', 'failed')),
    rows_total INTEGER NOT NULL CHECK (rows_total >= 0),
    rows_imported INTEGER NOT NULL CHECK (rows_imported >= 0),
    rows_failed INTEGER NOT NULL CHECK (rows_failed >= 0),
    summary_json TEXT NOT NULL,
    import_date TEXT NOT NULL CHECK (date(import_date) = import_date),
    created_at TEXT NOT NULL
) STRICT;

CREATE TABLE activity_logs (
    id TEXT NOT NULL PRIMARY KEY,
    action TEXT NOT NULL CHECK (length(trim(action)) > 0),
    entity_type TEXT NOT NULL CHECK (length(trim(entity_type)) > 0),
    entity_id TEXT,
    administrator TEXT NOT NULL CHECK (length(trim(administrator)) > 0),
    details_json TEXT NOT NULL DEFAULT '{}',
    business_date TEXT NOT NULL CHECK (date(business_date) = business_date),
    created_at TEXT NOT NULL
) STRICT;

CREATE TABLE debts (
    id TEXT NOT NULL PRIMARY KEY,
    customer_id TEXT NOT NULL REFERENCES customers(id) ON DELETE RESTRICT,
    description TEXT,
    original_amount_cents INTEGER NOT NULL CHECK (original_amount_cents > 0),
    current_balance_cents INTEGER NOT NULL CHECK (current_balance_cents >= 0),
    debt_date TEXT NOT NULL CHECK (date(debt_date) = debt_date),
    due_date TEXT CHECK (due_date IS NULL OR (date(due_date) = due_date AND due_date >= debt_date)),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'paid', 'cancelled')),
    source_type TEXT NOT NULL CHECK (source_type IN ('new', 'opening_balance', 'imported')),
    recorded_business_date TEXT NOT NULL CHECK (date(recorded_business_date) = recorded_business_date),
    import_batch_id TEXT REFERENCES import_batches(id) ON DELETE RESTRICT,
    notes TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

CREATE TABLE debt_guarantors (
    debt_id TEXT NOT NULL REFERENCES debts(id) ON DELETE RESTRICT,
    guarantor_id TEXT NOT NULL REFERENCES guarantors(id) ON DELETE RESTRICT,
    created_at TEXT NOT NULL,
    PRIMARY KEY (debt_id, guarantor_id)
) STRICT;

CREATE TABLE payments (
    id TEXT NOT NULL PRIMARY KEY,
    request_id TEXT NOT NULL,
    customer_id TEXT NOT NULL REFERENCES customers(id) ON DELETE RESTRICT,
    payment_date TEXT NOT NULL CHECK (date(payment_date) = payment_date),
    amount_cents INTEGER NOT NULL CHECK (amount_cents > 0),
    method TEXT NOT NULL CHECK (method IN ('cash', 'bank_transfer', 'other')),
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

CREATE TABLE payment_allocations (
    id TEXT NOT NULL PRIMARY KEY,
    payment_id TEXT NOT NULL REFERENCES payments(id) ON DELETE RESTRICT,
    debt_id TEXT NOT NULL REFERENCES debts(id) ON DELETE RESTRICT,
    amount_cents INTEGER NOT NULL CHECK (amount_cents > 0),
    previous_balance_cents INTEGER NOT NULL CHECK (previous_balance_cents >= 0),
    new_balance_cents INTEGER NOT NULL CHECK (new_balance_cents >= 0),
    created_at TEXT NOT NULL,
    UNIQUE (payment_id, debt_id),
    CHECK (new_balance_cents = previous_balance_cents - amount_cents)
) STRICT;

CREATE TABLE payment_reversals (
    id TEXT NOT NULL PRIMARY KEY,
    payment_id TEXT NOT NULL UNIQUE REFERENCES payments(id) ON DELETE RESTRICT,
    reason TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    reversed_business_date TEXT NOT NULL CHECK (date(reversed_business_date) = reversed_business_date),
    administrator TEXT NOT NULL CHECK (length(trim(administrator)) > 0),
    created_at TEXT NOT NULL
) STRICT;

CREATE TABLE financial_adjustments (
    id TEXT NOT NULL PRIMARY KEY,
    debt_id TEXT NOT NULL REFERENCES debts(id) ON DELETE RESTRICT,
    type TEXT NOT NULL CHECK (type IN ('increase', 'decrease')),
    amount_cents INTEGER NOT NULL CHECK (amount_cents > 0),
    reason TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    previous_balance_cents INTEGER NOT NULL CHECK (previous_balance_cents >= 0),
    new_balance_cents INTEGER NOT NULL CHECK (new_balance_cents >= 0),
    administrator TEXT NOT NULL CHECK (length(trim(administrator)) > 0),
    business_date TEXT NOT NULL CHECK (date(business_date) = business_date),
    created_at TEXT NOT NULL,
    CHECK (
        (type = 'increase' AND new_balance_cents = previous_balance_cents + amount_cents)
        OR (type = 'decrease' AND new_balance_cents = previous_balance_cents - amount_cents)
    )
) STRICT;

CREATE TABLE financial_events (
    id TEXT NOT NULL PRIMARY KEY,
    customer_id TEXT NOT NULL REFERENCES customers(id) ON DELETE RESTRICT,
    debt_id TEXT NOT NULL REFERENCES debts(id) ON DELETE RESTRICT,
    payment_id TEXT REFERENCES payments(id) ON DELETE RESTRICT,
    event_type TEXT NOT NULL CHECK (event_type IN ('debt_created', 'adjustment_increase', 'adjustment_decrease', 'payment_allocated', 'payment_reversed', 'debt_cancelled', 'imported_debt', 'imported_payment')),
    balance_effect_cents INTEGER NOT NULL,
    balance_before_cents INTEGER NOT NULL CHECK (balance_before_cents >= 0),
    balance_after_cents INTEGER NOT NULL CHECK (balance_after_cents >= 0),
    business_date TEXT NOT NULL CHECK (date(business_date) = business_date),
    occurred_at TEXT NOT NULL,
    reference_type TEXT CHECK (reference_type IS NULL OR reference_type IN ('payment', 'adjustment', 'import_batch')),
    reference_id TEXT,
    activity_log_id TEXT NOT NULL REFERENCES activity_logs(id) ON DELETE RESTRICT,
    CHECK (balance_after_cents = balance_before_cents + balance_effect_cents)
) STRICT;

CREATE TABLE imported_rows (
    id TEXT NOT NULL PRIMARY KEY,
    import_batch_id TEXT NOT NULL REFERENCES import_batches(id) ON DELETE RESTRICT,
    row_number INTEGER NOT NULL CHECK (row_number > 0),
    row_hash TEXT NOT NULL UNIQUE,
    customer_id TEXT REFERENCES customers(id) ON DELETE RESTRICT,
    debt_id TEXT REFERENCES debts(id) ON DELETE RESTRICT,
    payment_id TEXT REFERENCES payments(id) ON DELETE RESTRICT,
    created_at TEXT NOT NULL,
    UNIQUE (import_batch_id, row_number)
) STRICT;

CREATE TABLE receipt_sequences (
    year INTEGER NOT NULL PRIMARY KEY,
    last_value INTEGER NOT NULL DEFAULT 0 CHECK (last_value >= 0),
    updated_at TEXT NOT NULL
) STRICT;

CREATE TABLE admin_credentials (
    id INTEGER NOT NULL PRIMARY KEY CHECK (id = 1),
    password_hash TEXT NOT NULL,
    recovery_code_hash TEXT NOT NULL,
    recovery_code_created_at TEXT NOT NULL,
    display_name TEXT NOT NULL DEFAULT 'Administrator',
    failed_attempts INTEGER NOT NULL DEFAULT 0 CHECK (failed_attempts >= 0),
    locked_until TEXT,
    password_changed_at TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

CREATE TABLE app_settings (
    key TEXT NOT NULL PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

CREATE INDEX idx_customers_name ON customers (name);
CREATE INDEX idx_customers_phone_normalized ON customers (phone_normalized);
CREATE INDEX idx_customers_status ON customers (status);
CREATE INDEX idx_guarantors_name ON guarantors (name);
CREATE INDEX idx_guarantors_phone_normalized ON guarantors (phone_normalized);
CREATE INDEX idx_debts_customer ON debts (customer_id);
CREATE INDEX idx_debts_status ON debts (status);
CREATE INDEX idx_debts_due_date ON debts (due_date);
CREATE INDEX idx_debts_customer_status ON debts (customer_id, status);
CREATE INDEX idx_debts_date ON debts (debt_date);
CREATE INDEX idx_debt_guarantors_guarantor ON debt_guarantors (guarantor_id);
CREATE INDEX idx_payments_customer ON payments (customer_id);
CREATE INDEX idx_payments_date ON payments (payment_date);
CREATE INDEX idx_payments_status ON payments (status);
CREATE UNIQUE INDEX idx_payments_receipt ON payments (receipt_number);
CREATE UNIQUE INDEX idx_payments_request ON payments (request_id);
CREATE INDEX idx_allocations_debt ON payment_allocations (debt_id);
CREATE INDEX idx_adjustments_debt ON financial_adjustments (debt_id);
CREATE INDEX idx_adjustments_date ON financial_adjustments (business_date);
CREATE INDEX idx_events_debt ON financial_events (debt_id);
CREATE INDEX idx_events_customer ON financial_events (customer_id);
CREATE INDEX idx_events_date ON financial_events (business_date);
CREATE INDEX idx_audit_created ON activity_logs (created_at);
CREATE INDEX idx_audit_entity ON activity_logs (entity_type, entity_id);
CREATE UNIQUE INDEX idx_import_batches_sha ON import_batches (file_sha256);
CREATE INDEX idx_import_batches_date ON import_batches (import_date);

CREATE TRIGGER trg_activity_logs_no_update
BEFORE UPDATE ON activity_logs
BEGIN
    SELECT RAISE(ABORT, 'activity logs are append-only');
END;

CREATE TRIGGER trg_activity_logs_no_delete
BEFORE DELETE ON activity_logs
BEGIN
    SELECT RAISE(ABORT, 'activity logs are append-only');
END;

CREATE TRIGGER trg_financial_events_no_update
BEFORE UPDATE ON financial_events
BEGIN
    SELECT RAISE(ABORT, 'financial events are append-only');
END;

CREATE TRIGGER trg_financial_events_no_delete
BEFORE DELETE ON financial_events
BEGIN
    SELECT RAISE(ABORT, 'financial events are append-only');
END;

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

CREATE TRIGGER trg_reversals_no_update
BEFORE UPDATE ON payment_reversals
BEGIN
    SELECT RAISE(ABORT, 'payment reversals are append-only');
END;

CREATE TRIGGER trg_reversals_no_delete
BEFORE DELETE ON payment_reversals
BEGIN
    SELECT RAISE(ABORT, 'payment reversals are append-only');
END;

CREATE TRIGGER trg_allocations_no_update
BEFORE UPDATE ON payment_allocations
BEGIN
    SELECT RAISE(ABORT, 'payment allocations are append-only');
END;

CREATE TRIGGER trg_allocations_no_delete
BEFORE DELETE ON payment_allocations
BEGIN
    SELECT RAISE(ABORT, 'payment allocations are append-only');
END;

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

CREATE TRIGGER trg_debts_no_delete
BEFORE DELETE ON debts
BEGIN
    SELECT RAISE(ABORT, 'debts cannot be deleted');
END;

CREATE TRIGGER trg_debts_guard_original_amount
BEFORE UPDATE OF original_amount_cents ON debts
WHEN NEW.original_amount_cents IS NOT OLD.original_amount_cents
    AND EXISTS (SELECT 1 FROM payment_allocations WHERE debt_id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'original amount cannot change after allocations exist');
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

CREATE TRIGGER trg_customers_no_delete_guard
BEFORE DELETE ON customers
WHEN EXISTS (SELECT 1 FROM debts WHERE customer_id = OLD.id)
    OR EXISTS (SELECT 1 FROM payments WHERE customer_id = OLD.id)
BEGIN
    SELECT RAISE(ABORT, 'customers with financial records cannot be deleted');
END;

CREATE TRIGGER trg_guarantors_no_delete_guard
BEFORE DELETE ON guarantors
WHEN EXISTS (SELECT 1 FROM debt_guarantors WHERE guarantor_id = OLD.id)
BEGIN
    SELECT RAISE(ABORT, 'guarantors linked to debts cannot be deleted');
END;

CREATE TRIGGER trg_import_batches_no_delete
BEFORE DELETE ON import_batches
BEGIN
    SELECT RAISE(ABORT, 'import batches cannot be deleted');
END;

CREATE TRIGGER trg_imported_rows_no_update
BEFORE UPDATE ON imported_rows
BEGIN
    SELECT RAISE(ABORT, 'imported rows are append-only');
END;

CREATE TRIGGER trg_imported_rows_no_delete
BEFORE DELETE ON imported_rows
BEGIN
    SELECT RAISE(ABORT, 'imported rows are append-only');
END;

CREATE TRIGGER trg_receipt_sequences_no_decrease
BEFORE UPDATE OF last_value ON receipt_sequences
WHEN NEW.last_value < OLD.last_value
BEGIN
    SELECT RAISE(ABORT, 'receipt sequence cannot decrease');
END;
