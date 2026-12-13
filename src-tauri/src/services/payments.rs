use chrono::NaiveDate;
use serde::Serialize;
use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::auth::{self, SecurityState};
use crate::services::crypto;

const PAYMENT_SELECT: &str = "SELECT p.id, p.customer_id, c.name AS customer_name, c.phone AS customer_phone, \
    p.payment_date, p.amount_cents, p.method, p.reference, p.notes, p.receipt_number, \
    p.source_type, p.status, p.reversed_at, p.created_at, p.updated_at, \
    COALESCE((SELECT COUNT(*) FROM payment_allocations pa WHERE pa.payment_id = p.id), 0) AS allocation_count \
    FROM payments p JOIN customers c ON c.id = p.customer_id";

const PAYMENT_LIST: &str = " WHERE (? = 'all' OR p.status = ?) \
    AND (? = '' OR instr(lower(c.name), lower(?)) > 0 \
         OR instr(lower(COALESCE(p.receipt_number, '')), lower(?)) > 0 \
         OR instr(lower(COALESCE(p.reference, '')), lower(?)) > 0) \
    AND (? IS NULL OR p.customer_id = ?) \
    ORDER BY p.payment_date DESC, p.created_at DESC, p.id DESC";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payment {
    pub id: String,
    pub customer_id: String,
    pub customer_name: String,
    pub customer_phone: Option<String>,
    pub payment_date: String,
    pub amount_cents: i64,
    pub method: String,
    pub reference: Option<String>,
    pub notes: Option<String>,
    pub receipt_number: Option<String>,
    pub source_type: String,
    pub status: String,
    pub reversed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub allocation_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentAllocation {
    pub id: String,
    pub debt_id: String,
    pub debt_description: Option<String>,
    pub debt_date: String,
    pub amount_cents: i64,
    pub previous_balance_cents: i64,
    pub new_balance_cents: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentReversal {
    pub id: String,
    pub reason: String,
    pub reversed_business_date: String,
    pub administrator: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentProfile {
    pub payment: Payment,
    pub allocations: Vec<PaymentAllocation>,
    pub reversal: Option<PaymentReversal>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllocationSuggestion {
    pub debt_id: String,
    pub description: Option<String>,
    pub debt_date: String,
    pub current_balance_cents: i64,
    pub suggested_amount_cents: i64,
}

pub async fn list(
    db: &Database,
    state: &SecurityState,
    search: Option<String>,
    status: Option<String>,
    customer_id: Option<String>,
) -> AppResult<Vec<Payment>> {
    auth::require_session(db, state).await?;
    let status = normalize_status(status.as_deref())?;
    let search = search.unwrap_or_default();
    let search = search.trim().to_string();
    let query = format!("{PAYMENT_SELECT}{PAYMENT_LIST}");

    let rows = sqlx::query(&query)
        .bind(status)
        .bind(status)
        .bind(&search)
        .bind(&search)
        .bind(&search)
        .bind(&search)
        .bind(customer_id.as_deref())
        .bind(customer_id.as_deref())
        .fetch_all(db.pool())
        .await?;

    rows.iter().map(map_payment).collect()
}

pub async fn get(db: &Database, state: &SecurityState, payment_id: &str) -> AppResult<PaymentProfile> {
    auth::require_session(db, state).await?;
    let payment = load_payment(db, payment_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Payment not found.".to_string()))?;
    let allocations = load_allocations(db, payment_id).await?;
    let reversal = load_reversal(db, payment_id).await?;

    Ok(PaymentProfile {
        payment,
        allocations,
        reversal,
    })
}

pub async fn suggest_allocations(
    db: &Database,
    state: &SecurityState,
    customer_id: &str,
    amount_cents: i64,
    payment_date: &str,
) -> AppResult<Vec<AllocationSuggestion>> {
    auth::require_session(db, state).await?;
    let customer_id = customer_id.trim();
    if customer_id.is_empty() {
        return Err(AppError::Validation("Select a customer.".to_string()));
    }
    if amount_cents <= 0 {
        return Err(AppError::Validation(
            "The payment amount must be greater than zero.".to_string(),
        ));
    }

    let today = today_date()?;
    let payment_date = parse_business_date(payment_date, "payment date")?;
    if payment_date > today {
        return Err(AppError::Validation(
            "The payment date cannot be in the future.".to_string(),
        ));
    }

    let customer = sqlx::query("SELECT status FROM customers WHERE id = ?")
        .bind(customer_id)
        .fetch_optional(db.pool())
        .await?
        .ok_or_else(|| AppError::NotFound("Customer not found.".to_string()))?;
    let customer_status: String = customer.try_get("status")?;
    if customer_status == "archived" {
        return Err(AppError::Conflict(
            "An archived customer cannot receive a payment.".to_string(),
        ));
    }

    let rows = sqlx::query(
        "SELECT id, description, debt_date, current_balance_cents \
         FROM debts \
         WHERE customer_id = ? AND status = 'active' AND current_balance_cents > 0 AND debt_date <= ? \
         ORDER BY debt_date, created_at, id",
    )
    .bind(customer_id)
    .bind(payment_date.format("%Y-%m-%d").to_string())
    .fetch_all(db.pool())
    .await?;

    let mut remaining = amount_cents;
    let mut suggestions = Vec::with_capacity(rows.len());
    for row in &rows {
        let current_balance_cents: i64 = row.try_get("current_balance_cents")?;
        let suggested_amount_cents = remaining.min(current_balance_cents);
        remaining -= suggested_amount_cents;
        suggestions.push(AllocationSuggestion {
            debt_id: row.try_get("id")?,
            description: row.try_get("description")?,
            debt_date: row.try_get("debt_date")?,
            current_balance_cents,
            suggested_amount_cents,
        });
    }

    Ok(suggestions)
}

async fn load_payment(db: &Database, payment_id: &str) -> AppResult<Option<Payment>> {
    let query = format!("{PAYMENT_SELECT} WHERE p.id = ?");
    let row = sqlx::query(&query)
        .bind(payment_id)
        .fetch_optional(db.pool())
        .await?;
    row.as_ref().map(map_payment).transpose()
}

async fn load_allocations(db: &Database, payment_id: &str) -> AppResult<Vec<PaymentAllocation>> {
    let rows = sqlx::query(
        "SELECT pa.id, pa.debt_id, d.description AS debt_description, d.debt_date, \
                pa.amount_cents, pa.previous_balance_cents, pa.new_balance_cents, pa.created_at \
         FROM payment_allocations pa \
         JOIN debts d ON d.id = pa.debt_id \
         WHERE pa.payment_id = ? \
         ORDER BY d.debt_date, d.created_at, d.id",
    )
    .bind(payment_id)
    .fetch_all(db.pool())
    .await?;

    rows.iter()
        .map(|row| {
            Ok(PaymentAllocation {
                id: row.try_get("id")?,
                debt_id: row.try_get("debt_id")?,
                debt_description: row.try_get("debt_description")?,
                debt_date: row.try_get("debt_date")?,
                amount_cents: row.try_get("amount_cents")?,
                previous_balance_cents: row.try_get("previous_balance_cents")?,
                new_balance_cents: row.try_get("new_balance_cents")?,
                created_at: row.try_get("created_at")?,
            })
        })
        .collect()
}

async fn load_reversal(db: &Database, payment_id: &str) -> AppResult<Option<PaymentReversal>> {
    let row = sqlx::query(
        "SELECT id, reason, reversed_business_date, administrator, created_at \
         FROM payment_reversals WHERE payment_id = ?",
    )
    .bind(payment_id)
    .fetch_optional(db.pool())
    .await?;

    row.as_ref()
        .map(|row| {
            Ok(PaymentReversal {
                id: row.try_get("id")?,
                reason: row.try_get("reason")?,
                reversed_business_date: row.try_get("reversed_business_date")?,
                administrator: row.try_get("administrator")?,
                created_at: row.try_get("created_at")?,
            })
        })
        .transpose()
}

fn map_payment(row: &SqliteRow) -> AppResult<Payment> {
    Ok(Payment {
        id: row.try_get("id")?,
        customer_id: row.try_get("customer_id")?,
        customer_name: row.try_get("customer_name")?,
        customer_phone: row.try_get("customer_phone")?,
        payment_date: row.try_get("payment_date")?,
        amount_cents: row.try_get("amount_cents")?,
        method: row.try_get("method")?,
        reference: row.try_get("reference")?,
        notes: row.try_get("notes")?,
        receipt_number: row.try_get("receipt_number")?,
        source_type: row.try_get("source_type")?,
        status: row.try_get("status")?,
        reversed_at: row.try_get("reversed_at")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        allocation_count: row.try_get("allocation_count")?,
    })
}

fn normalize_status(status: Option<&str>) -> AppResult<&'static str> {
    let status = status.unwrap_or("all").trim();
    match status {
        "valid" => Ok("valid"),
        "reversed" => Ok("reversed"),
        "all" => Ok("all"),
        _ => Err(AppError::Validation(
            "Unknown payment status filter.".to_string(),
        )),
    }
}

fn today_date() -> AppResult<NaiveDate> {
    let today = crypto::business_date();
    NaiveDate::parse_from_str(&today, "%Y-%m-%d")
        .map_err(|_| AppError::Internal("Unable to read the current business date.".to_string()))
}

fn parse_business_date(value: &str, label: &str) -> AppResult<NaiveDate> {
    let value = value.trim();
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d").map_err(|_| {
        AppError::Validation(format!("Enter a valid {label} in YYYY-MM-DD format."))
    })?;
    if date.format("%Y-%m-%d").to_string() != value {
        return Err(AppError::Validation(format!(
            "Enter a valid {label} in YYYY-MM-DD format."
        )));
    }
    Ok(date)
}
