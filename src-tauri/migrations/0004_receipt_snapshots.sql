-- Milestone 7: frozen receipt snapshots, versioned company logos, and print history.

CREATE TABLE company_logos (
    id TEXT NOT NULL PRIMARY KEY,
    sha256 TEXT NOT NULL UNIQUE,
    mime_type TEXT NOT NULL CHECK (mime_type IN ('image/png', 'image/jpeg')),
    bytes BLOB NOT NULL CHECK (length(bytes) BETWEEN 1 AND 2097152),
    created_at TEXT NOT NULL
) STRICT;

CREATE TABLE receipt_snapshots (
    payment_id TEXT NOT NULL PRIMARY KEY REFERENCES payments(id) ON DELETE RESTRICT,
    company_name TEXT NOT NULL,
    company_address TEXT,
    company_phone TEXT,
    company_logo_id TEXT REFERENCES company_logos(id) ON DELETE RESTRICT,
    customer_name TEXT NOT NULL,
    customer_phone TEXT,
    administrator TEXT NOT NULL,
    total_balance_after_cents INTEGER
        CHECK (total_balance_after_cents IS NULL OR total_balance_after_cents >= 0),
    backfilled INTEGER NOT NULL DEFAULT 0 CHECK (backfilled IN (0, 1)),
    created_at TEXT NOT NULL,
    CHECK (
        backfilled = 1
        OR (length(trim(company_name)) > 0 AND total_balance_after_cents IS NOT NULL)
    )
) STRICT;

CREATE TABLE receipt_snapshot_allocations (
    id TEXT NOT NULL PRIMARY KEY,
    payment_id TEXT NOT NULL REFERENCES receipt_snapshots(payment_id) ON DELETE RESTRICT,
    debt_id TEXT NOT NULL REFERENCES debts(id) ON DELETE RESTRICT,
    description TEXT,
    debt_date TEXT NOT NULL CHECK (date(debt_date) = debt_date),
    amount_cents INTEGER NOT NULL CHECK (amount_cents > 0),
    previous_balance_cents INTEGER NOT NULL CHECK (previous_balance_cents >= 0),
    new_balance_cents INTEGER NOT NULL CHECK (new_balance_cents >= 0),
    sequence INTEGER NOT NULL CHECK (sequence >= 0),
    created_at TEXT NOT NULL,
    UNIQUE (payment_id, debt_id),
    UNIQUE (payment_id, sequence),
    CHECK (new_balance_cents = previous_balance_cents - amount_cents)
) STRICT;

CREATE TABLE receipt_prints (
    id TEXT NOT NULL PRIMARY KEY,
    payment_id TEXT NOT NULL REFERENCES payments(id) ON DELETE RESTRICT,
    format TEXT NOT NULL CHECK (format IN ('a4', 'thermal_80mm')),
    is_copy INTEGER NOT NULL CHECK (is_copy IN (0, 1)),
    file_name TEXT NOT NULL,
    printed_at TEXT NOT NULL
) STRICT;

CREATE INDEX idx_receipt_prints_payment ON receipt_prints (payment_id, printed_at);
CREATE UNIQUE INDEX idx_receipt_prints_original
    ON receipt_prints (payment_id)
    WHERE is_copy = 0;

CREATE TRIGGER trg_company_logos_no_update
BEFORE UPDATE ON company_logos
BEGIN
    SELECT RAISE(ABORT, 'company logos are append-only');
END;

CREATE TRIGGER trg_company_logos_no_delete
BEFORE DELETE ON company_logos
BEGIN
    SELECT RAISE(ABORT, 'company logos are append-only');
END;

CREATE TRIGGER trg_receipt_snapshots_no_update
BEFORE UPDATE ON receipt_snapshots
BEGIN
    SELECT RAISE(ABORT, 'receipt snapshots are append-only');
END;

CREATE TRIGGER trg_receipt_snapshots_no_delete
BEFORE DELETE ON receipt_snapshots
BEGIN
    SELECT RAISE(ABORT, 'receipt snapshots are append-only');
END;

CREATE TRIGGER trg_receipt_snapshot_allocations_no_update
BEFORE UPDATE ON receipt_snapshot_allocations
BEGIN
    SELECT RAISE(ABORT, 'receipt allocation snapshots are append-only');
END;

CREATE TRIGGER trg_receipt_snapshot_allocations_no_delete
BEFORE DELETE ON receipt_snapshot_allocations
BEGIN
    SELECT RAISE(ABORT, 'receipt allocation snapshots are append-only');
END;

CREATE TRIGGER trg_receipt_prints_no_update
BEFORE UPDATE ON receipt_prints
BEGIN
    SELECT RAISE(ABORT, 'receipt prints are append-only');
END;

CREATE TRIGGER trg_receipt_prints_no_delete
BEFORE DELETE ON receipt_prints
BEGIN
    SELECT RAISE(ABORT, 'receipt prints are append-only');
END;

CREATE TRIGGER trg_receipt_snapshots_new_only
BEFORE INSERT ON receipt_snapshots
WHEN (SELECT source_type FROM payments WHERE id = NEW.payment_id) <> 'new'
BEGIN
    SELECT RAISE(ABORT, 'receipts exist only for new payments');
END;

INSERT INTO receipt_snapshots (
    payment_id, company_name, company_address, company_phone, company_logo_id,
    customer_name, customer_phone, administrator, total_balance_after_cents,
    backfilled, created_at
)
SELECT
    p.id,
    COALESCE((SELECT value FROM app_settings WHERE key = 'company.name'), ''),
    NULLIF((SELECT value FROM app_settings WHERE key = 'company.address'), ''),
    NULLIF((SELECT value FROM app_settings WHERE key = 'company.phone'), ''),
    NULL,
    c.name,
    c.phone,
    COALESCE((SELECT display_name FROM admin_credentials WHERE id = 1), 'Administrator'),
    NULL,
    1,
    p.created_at
FROM payments p
JOIN customers c ON c.id = p.customer_id
WHERE p.source_type = 'new';

INSERT INTO receipt_snapshot_allocations (
    id, payment_id, debt_id, description, debt_date, amount_cents,
    previous_balance_cents, new_balance_cents, sequence, created_at
)
SELECT
    pa.id,
    pa.payment_id,
    pa.debt_id,
    d.description,
    d.debt_date,
    pa.amount_cents,
    pa.previous_balance_cents,
    pa.new_balance_cents,
    ROW_NUMBER() OVER (
        PARTITION BY pa.payment_id
        ORDER BY d.debt_date, d.created_at, d.id
    ) - 1,
    pa.created_at
FROM payment_allocations pa
JOIN debts d ON d.id = pa.debt_id
JOIN receipt_snapshots rs ON rs.payment_id = pa.payment_id;
