use chrono::NaiveDate;
use sqlx::Row;

use crate::db::Database;
use crate::error::AppResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DebtReport {
    Outstanding,
    Partial,
    Paid,
}

pub(crate) struct DebtRow {
    pub customer_id: String,
    pub customer_name: String,
    pub description: Option<String>,
    pub debt_date: String,
    pub due_date: Option<String>,
    pub charged_cents: i64,
    pub paid_cents: i64,
    pub outstanding_cents: i64,
    pub status: String,
}

pub(crate) async fn debt_rows(
    db: &Database,
    report: DebtReport,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> AppResult<Vec<DebtRow>> {
    let condition = match report {
        DebtReport::Outstanding => "status <> 'cancelled'",
        DebtReport::Partial => "status = 'active' AND current_balance_cents > 0 AND paid_cents > 0",
        DebtReport::Paid => "status = 'paid'",
    };
    let sql = format!(
        "SELECT id, customer_id, customer_name, description, debt_date, due_date, \
         original_amount_cents, current_balance_cents, paid_cents, status FROM ( \
             SELECT d.id AS id, d.customer_id AS customer_id, c.name AS customer_name, \
                 d.description AS description, d.debt_date AS debt_date, \
                 d.due_date AS due_date, \
                 d.original_amount_cents AS original_amount_cents, \
                 d.current_balance_cents AS current_balance_cents, d.status AS status, \
                 COALESCE((SELECT SUM(pa.amount_cents) FROM payment_allocations pa \
                     JOIN payments p ON p.id = pa.payment_id \
                     WHERE pa.debt_id = d.id AND p.status = 'valid'), 0) AS paid_cents \
             FROM debts d JOIN customers c ON c.id = d.customer_id \
         ) WHERE {condition} \
         AND (? IS NULL OR debt_date >= ?) AND (? IS NULL OR debt_date <= ?) \
         ORDER BY debt_date DESC, id"
    );
    let from_text = from.map(sql_date);
    let to_text = to.map(sql_date);
    let rows = sqlx::query(&sql)
        .bind(from_text.clone())
        .bind(from_text)
        .bind(to_text.clone())
        .bind(to_text)
        .fetch_all(db.pool())
        .await?;
    Ok(rows.iter().map(map_debt_row).collect())
}

fn map_debt_row(row: &sqlx::sqlite::SqliteRow) -> DebtRow {
    DebtRow {
        customer_id: row.get("customer_id"),
        customer_name: row.get("customer_name"),
        description: row.get("description"),
        debt_date: row.get("debt_date"),
        due_date: row.get("due_date"),
        charged_cents: row.get("original_amount_cents"),
        paid_cents: row.get("paid_cents"),
        outstanding_cents: row.get("current_balance_cents"),
        status: row.get("status"),
    }
}

pub(crate) struct CollectionRow {
    pub id: String,
    pub payment_date: String,
    pub customer_name: String,
    pub method: String,
    pub reference: Option<String>,
    pub receipt_number: Option<String>,
    pub source_type: String,
    pub amount_cents: i64,
}

pub(crate) struct MethodRow {
    pub method: String,
    pub count: i64,
    pub amount_cents: i64,
}

pub(crate) async fn collection_rows(
    db: &Database,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> AppResult<Vec<CollectionRow>> {
    let from_text = from.map(sql_date);
    let to_text = to.map(sql_date);
    let rows = sqlx::query(
        "SELECT p.id, p.payment_date, c.name AS customer_name, p.method, p.reference, \
         p.receipt_number, p.source_type, p.amount_cents \
         FROM payments p JOIN customers c ON c.id = p.customer_id \
         WHERE p.status = 'valid' \
         AND (? IS NULL OR p.payment_date >= ?) AND (? IS NULL OR p.payment_date <= ?) \
         ORDER BY p.payment_date DESC, p.created_at DESC, p.id",
    )
    .bind(from_text.clone())
    .bind(from_text)
    .bind(to_text.clone())
    .bind(to_text)
    .fetch_all(db.pool())
    .await?;
    Ok(rows
        .iter()
        .map(|row| CollectionRow {
            id: row.get("id"),
            payment_date: row.get("payment_date"),
            customer_name: row.get("customer_name"),
            method: row.get("method"),
            reference: row.get("reference"),
            receipt_number: row.get("receipt_number"),
            source_type: row.get("source_type"),
            amount_cents: row.get("amount_cents"),
        })
        .collect())
}

pub(crate) async fn method_rows(
    db: &Database,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> AppResult<Vec<MethodRow>> {
    let from_text = from.map(sql_date);
    let to_text = to.map(sql_date);
    let rows = sqlx::query(
        "SELECT method, COUNT(*) AS payments, COALESCE(SUM(amount_cents), 0) AS amount_cents \
         FROM payments WHERE status = 'valid' \
         AND (? IS NULL OR payment_date >= ?) AND (? IS NULL OR payment_date <= ?) \
         GROUP BY method",
    )
    .bind(from_text.clone())
    .bind(from_text)
    .bind(to_text.clone())
    .bind(to_text)
    .fetch_all(db.pool())
    .await?;
    let mut methods = rows
        .iter()
        .map(|row| MethodRow {
            method: row.get("method"),
            count: row.get("payments"),
            amount_cents: row.get("amount_cents"),
        })
        .collect::<Vec<_>>();
    methods.sort_by_key(|row| method_position(&row.method));
    Ok(methods)
}

fn method_position(method: &str) -> usize {
    const METHODS: [&str; 6] = [
        "cash",
        "evc_plus",
        "sahal",
        "premier_wallet",
        "bank_transfer",
        "other",
    ];
    METHODS
        .iter()
        .position(|candidate| *candidate == method)
        .unwrap_or(METHODS.len())
}

pub(crate) fn method_label(method: &str) -> &'static str {
    match method {
        "cash" => "Cash",
        "evc_plus" => "EVC Plus",
        "sahal" => "Sahal",
        "premier_wallet" => "Premier Wallet",
        "bank_transfer" => "Bank Transfer",
        _ => "Other",
    }
}

pub(crate) struct ImportBatchRow {
    pub import_date: String,
    pub file_name: String,
    pub method: String,
    pub rows_imported: i64,
    pub original_cents: i64,
    pub payment_cents: i64,
    pub outstanding_cents: i64,
}

pub(crate) async fn overdue_rows(
    db: &Database,
    today: &str,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> AppResult<Vec<DebtRow>> {
    let from_text = from.map(sql_date);
    let to_text = to.map(sql_date);
    let rows = sqlx::query(
        "SELECT d.id AS id, d.customer_id AS customer_id, c.name AS customer_name, \
         d.description AS description, d.debt_date AS debt_date, d.due_date AS due_date, \
         d.original_amount_cents AS original_amount_cents, \
         d.current_balance_cents AS current_balance_cents, d.status AS status, \
         COALESCE((SELECT SUM(pa.amount_cents) FROM payment_allocations pa \
             JOIN payments p ON p.id = pa.payment_id \
             WHERE pa.debt_id = d.id AND p.status = 'valid'), 0) AS paid_cents \
         FROM debts d JOIN customers c ON c.id = d.customer_id \
         WHERE d.status = 'active' AND d.current_balance_cents > 0 \
         AND d.due_date IS NOT NULL AND d.due_date < ? \
         AND (? IS NULL OR d.due_date >= ?) AND (? IS NULL OR d.due_date <= ?) \
         ORDER BY d.due_date, d.id",
    )
    .bind(today)
    .bind(from_text.clone())
    .bind(from_text)
    .bind(to_text.clone())
    .bind(to_text)
    .fetch_all(db.pool())
    .await?;
    Ok(rows.iter().map(map_debt_row).collect())
}

pub(crate) async fn import_batch_rows(db: &Database) -> AppResult<Vec<ImportBatchRow>> {
    let rows = sqlx::query(
        "SELECT import_date, file_name, method, rows_imported, summary_json \
         FROM import_batches ORDER BY created_at DESC, id DESC",
    )
    .fetch_all(db.pool())
    .await?;
    Ok(rows
        .iter()
        .map(|row| {
            let summary: serde_json::Value =
                serde_json::from_str(&row.get::<String, _>("summary_json")).unwrap_or_default();
            ImportBatchRow {
                import_date: row.get("import_date"),
                file_name: row.get("file_name"),
                method: row.get("method"),
                rows_imported: row.get("rows_imported"),
                original_cents: summary["originalCents"].as_i64().unwrap_or(0),
                payment_cents: summary["paymentCents"].as_i64().unwrap_or(0),
                outstanding_cents: summary["outstandingCents"].as_i64().unwrap_or(0),
            }
        })
        .collect())
}

pub(crate) fn import_method_label(method: &str) -> &'static str {
    match method {
        "opening_balance" => "Opening balances",
        "known_history" => "Known history",
        _ => "Import",
    }
}

pub(crate) fn sql_date(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}
