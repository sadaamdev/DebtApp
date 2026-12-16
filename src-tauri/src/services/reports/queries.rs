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

pub(crate) fn sql_date(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}
