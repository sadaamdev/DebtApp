use serde::Serialize;
use sqlx::Row;

use crate::db::Database;
use crate::error::AppResult;
use crate::services::auth::{self, SecurityState};
use crate::services::{crypto, payments};

const RECENT_LIMIT: i32 = 5;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardPayment {
    pub id: String,
    pub customer_name: String,
    pub amount_cents: i64,
    pub payment_date: String,
    pub source_type: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardActivity {
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<String>,
    pub administrator: String,
    pub business_date: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardSummary {
    pub total_outstanding_cents: i64,
    pub collected_today_cents: i64,
    pub new_debt_today_count: i64,
    pub new_debt_today_cents: i64,
    pub customers_total: i64,
    pub customers_owing: i64,
    pub debts_unpaid: i64,
    pub debts_partial: i64,
    pub debts_paid: i64,
    pub debts_overdue: i64,
    pub recent_payments: Vec<DashboardPayment>,
    pub recent_activity: Vec<DashboardActivity>,
}

pub async fn summary(db: &Database, state: &SecurityState) -> AppResult<DashboardSummary> {
    auth::require_session(db, state).await?;
    let today = crypto::business_date();

    let total_outstanding_cents: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(current_balance_cents), 0) FROM debts WHERE status <> 'cancelled'",
    )
    .fetch_one(db.pool())
    .await?;

    let collected_today_cents = payments::collected_cents_on(db, state, &today).await?;

    let (new_debt_today_count, new_debt_today_cents) = sqlx::query_as::<_, (i64, i64)>(
        "SELECT COUNT(*), COALESCE(SUM(original_amount_cents), 0) FROM debts \
         WHERE source_type = 'new' AND recorded_business_date = ?",
    )
    .bind(&today)
    .fetch_one(db.pool())
    .await?;

    let customers_total: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM customers WHERE status = 'active'")
            .fetch_one(db.pool())
            .await?;

    let customers_owing: i64 = sqlx::query_scalar(
        "SELECT COUNT(DISTINCT customer_id) FROM debts \
         WHERE status <> 'cancelled' AND current_balance_cents > 0",
    )
    .fetch_one(db.pool())
    .await?;

    let bucket_rows = sqlx::query::<_>(
        "SELECT bucket, COUNT(*) AS total FROM ( \
           SELECT CASE \
             WHEN status = 'active' AND paid_cents = 0 THEN 'unpaid' \
             WHEN status = 'active' AND paid_cents > 0 AND current_balance_cents > 0 THEN 'partial' \
             WHEN status = 'paid' THEN 'paid' \
             ELSE NULL \
           END AS bucket \
           FROM ( \
             SELECT d.status AS status, d.current_balance_cents AS current_balance_cents, \
               COALESCE((SELECT SUM(pa.amount_cents) FROM payment_allocations pa \
                 JOIN payments p ON p.id = pa.payment_id \
                 WHERE pa.debt_id = d.id AND p.status = 'valid'), 0) AS paid_cents \
             FROM debts d \
           ) AS debt_paid \
         ) AS buckets \
         WHERE bucket IS NOT NULL GROUP BY bucket",
    )
    .fetch_all(db.pool())
    .await?;
    let mut debts_unpaid = 0i64;
    let mut debts_partial = 0i64;
    let mut debts_paid = 0i64;
    for row in &bucket_rows {
        let bucket: String = row.get("bucket");
        let total: i64 = row.get("total");
        match bucket.as_str() {
            "unpaid" => debts_unpaid = total,
            "partial" => debts_partial = total,
            "paid" => debts_paid = total,
            _ => {}
        }
    }

    let debts_overdue: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM debts WHERE status = 'active' AND current_balance_cents > 0 \
         AND due_date IS NOT NULL AND due_date < ?",
    )
    .bind(&today)
    .fetch_one(db.pool())
    .await?;

    let recent_payment_rows = sqlx::query(
        "SELECT p.id, c.name AS customer_name, p.amount_cents, p.payment_date, p.source_type \
         FROM payments p JOIN customers c ON c.id = p.customer_id \
         WHERE p.status = 'valid' \
         ORDER BY p.created_at DESC, p.id DESC LIMIT ?",
    )
    .bind(RECENT_LIMIT)
    .fetch_all(db.pool())
    .await?;
    let recent_payments = recent_payment_rows
        .iter()
        .map(|row| DashboardPayment {
            id: row.get("id"),
            customer_name: row.get("customer_name"),
            amount_cents: row.get("amount_cents"),
            payment_date: row.get("payment_date"),
            source_type: row.get("source_type"),
        })
        .collect();

    let recent_activity_rows = sqlx::query(
        "SELECT action, entity_type, entity_id, administrator, business_date \
         FROM activity_logs ORDER BY created_at DESC, id DESC LIMIT ?",
    )
    .bind(RECENT_LIMIT)
    .fetch_all(db.pool())
    .await?;
    let recent_activity = recent_activity_rows
        .iter()
        .map(|row| DashboardActivity {
            action: row.get("action"),
            entity_type: row.get("entity_type"),
            entity_id: row.get("entity_id"),
            administrator: row.get("administrator"),
            business_date: row.get("business_date"),
        })
        .collect();

    Ok(DashboardSummary {
        total_outstanding_cents,
        collected_today_cents,
        new_debt_today_count,
        new_debt_today_cents,
        customers_total,
        customers_owing,
        debts_unpaid,
        debts_partial,
        debts_paid,
        debts_overdue,
        recent_payments,
        recent_activity,
    })
}
