use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use sqlx::SqliteConnection;
use sqlx::sqlite::SqliteRow;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::auth::{self, SecurityState};
use crate::services::{audit, company, crypto};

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

const PAYMENT_ENTITY_TYPE: &str = "payment";
const VALID_METHODS: [&str; 6] = [
    "cash",
    "evc_plus",
    "sahal",
    "premier_wallet",
    "bank_transfer",
    "other",
];
const MAX_RECEIPT_VALUE: i64 = 999_999;

pub const MAX_REFERENCE_LENGTH: usize = 255;
pub const MAX_NOTES_LENGTH: usize = 2000;
pub const MAX_REQUEST_ID_LENGTH: usize = 100;
const MAX_REASON_LENGTH: usize = 500;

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

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentInput {
    pub request_id: String,
    pub customer_id: String,
    pub payment_date: String,
    pub amount_cents: i64,
    pub method: String,
    pub reference: Option<String>,
    pub notes: Option<String>,
    pub allocations: Vec<PaymentAllocationInput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentAllocationInput {
    pub debt_id: String,
    pub amount_cents: i64,
}

pub async fn collected_cents_on(
    db: &Database,
    state: &SecurityState,
    business_date: &str,
) -> AppResult<i64> {
    auth::require_session(db, state).await?;
    chrono::NaiveDate::parse_from_str(business_date, "%Y-%m-%d")
        .map_err(|_| AppError::Validation("Enter a valid business date.".to_string()))?;
    let total = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount_cents), 0) FROM payments \
         WHERE status = 'valid' AND source_type = 'new' AND payment_date = ?",
    )
    .bind(business_date)
    .fetch_one(db.pool())
    .await?;
    Ok(total)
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

pub async fn get(
    db: &Database,
    state: &SecurityState,
    payment_id: &str,
) -> AppResult<PaymentProfile> {
    auth::require_session(db, state).await?;
    let payment = load_payment(db.pool(), payment_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Payment not found.".to_string()))?;
    let allocations = load_allocations(db.pool(), payment_id).await?;
    let reversal = load_reversal(db.pool(), payment_id).await?;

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

pub async fn record(
    db: &Database,
    state: &SecurityState,
    input: PaymentInput,
) -> AppResult<PaymentProfile> {
    let actor = auth::require_session(db, state).await?;
    let input = clean_payment_input(input)?;

    let payment_id = crypto::new_uuid()?;
    let now = crypto::now_iso();
    let receipt_year: i32 = input.payment_date[..4].parse().map_err(|_| {
        AppError::Internal("A stored payment date has an invalid year.".to_string())
    })?;

    let customer_id = input.customer_id;
    let payment_date = input.payment_date;
    let amount_cents = input.amount_cents;
    let method = input.method;
    let reference = input.reference;
    let notes = input.notes;
    let allocations = input.allocations;
    let request_id = input.request_id;

    db.write_session(move |connection| {
        Box::pin(async move {
            if let Some(existing_payment_id) =
                find_by_request_id(&mut *connection, &request_id).await?
            {
                let existing = load_profile(&mut *connection, &existing_payment_id).await?;
                if payload_matches(
                    &existing,
                    &customer_id,
                    &payment_date,
                    amount_cents,
                    &method,
                    reference.as_deref(),
                    notes.as_deref(),
                    &allocations,
                ) {
                    return Ok(existing);
                }
                return Err(AppError::Conflict(
                    "This request ID was already used for a different payment.".to_string(),
                ));
            }

            let customer = sqlx::query("SELECT status, name, phone FROM customers WHERE id = ?")
                .bind(&customer_id)
                .fetch_optional(&mut *connection)
                .await?
                .ok_or_else(|| AppError::NotFound("Customer not found.".to_string()))?;
            let customer_status: String = customer.try_get("status")?;
            if customer_status == "archived" {
                return Err(AppError::Conflict(
                    "An archived customer cannot receive a payment.".to_string(),
                ));
            }
            let customer_name: String = customer.try_get("name")?;
            let customer_phone: Option<String> = customer.try_get("phone")?;
            let company_snapshot = company::load_snapshot(&mut *connection).await?;

            let total_outstanding: i64 = sqlx::query_scalar(
                "SELECT COALESCE(SUM(current_balance_cents), 0) FROM debts \
                 WHERE customer_id = ? AND status <> 'cancelled'",
            )
            .bind(&customer_id)
            .fetch_one(&mut *connection)
            .await?;
            if amount_cents > total_outstanding {
                return Err(AppError::Conflict(
                    "The payment exceeds the customer's total outstanding balance.".to_string(),
                ));
            }

            struct TargetAllocation {
                allocation_id: String,
                debt_id: String,
                description: Option<String>,
                amount_cents: i64,
                balance_cents: i64,
                debt_date: String,
                created_at: String,
            }

            let mut targets = Vec::with_capacity(allocations.len());
            for allocation in &allocations {
                let row = sqlx::query(
                    "SELECT id, customer_id, description, current_balance_cents, debt_date, created_at, status \
                     FROM debts WHERE id = ?",
                )
                .bind(&allocation.debt_id)
                .fetch_optional(&mut *connection)
                .await?
                .ok_or_else(|| AppError::NotFound("Debt not found.".to_string()))?;
                let debt_customer_id: String = row.try_get("customer_id")?;
                if debt_customer_id != customer_id {
                    return Err(AppError::Conflict(
                        "A payment may only cover debts owned by the same customer.".to_string(),
                    ));
                }
                let debt_status: String = row.try_get("status")?;
                if debt_status == "cancelled" {
                    return Err(AppError::Conflict(
                        "A cancelled debt cannot receive a payment.".to_string(),
                    ));
                }
                let balance_cents: i64 = row.try_get("current_balance_cents")?;
                if balance_cents <= 0 {
                    return Err(AppError::Conflict(
                        "The debt has no outstanding balance to pay.".to_string(),
                    ));
                }
                let debt_date: String = row.try_get("debt_date")?;
                if payment_date.as_str() < debt_date.as_str() {
                    return Err(AppError::Validation(
                        "The payment date cannot be before a covered debt's date.".to_string(),
                    ));
                }
                if allocation.amount_cents > balance_cents {
                    return Err(AppError::Conflict(
                        "The allocation exceeds the debt's outstanding balance.".to_string(),
                    ));
                }
                targets.push(TargetAllocation {
                    allocation_id: crypto::new_uuid()?,
                    debt_id: allocation.debt_id.clone(),
                    description: row.try_get("description")?,
                    amount_cents: allocation.amount_cents,
                    balance_cents,
                    debt_date,
                    created_at: row.try_get("created_at")?,
                });
            }
            targets.sort_by(|a, b| {
                (&a.debt_date, &a.created_at, &a.debt_id).cmp(&(&b.debt_date, &b.created_at, &b.debt_id))
            });

            let receipt_value: i64 = sqlx::query_scalar(
                "INSERT INTO receipt_sequences (year, last_value, updated_at) \
                 VALUES (?1, 1, ?2) \
                 ON CONFLICT (year) DO UPDATE \
                 SET last_value = last_value + 1, updated_at = excluded.updated_at \
                 RETURNING last_value",
            )
            .bind(receipt_year)
            .bind(&now)
            .fetch_one(&mut *connection)
            .await?;
            if receipt_value > MAX_RECEIPT_VALUE {
                return Err(AppError::Conflict(
                    "The receipt sequence for this year is exhausted.".to_string(),
                ));
            }
            let receipt_number = format!("RCPT-{receipt_year}-{receipt_value:06}");

            sqlx::query(
                "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'new', 'valid', NULL, ?, ?)",
            )
            .bind(&payment_id)
            .bind(&request_id)
            .bind(&customer_id)
            .bind(&payment_date)
            .bind(amount_cents)
            .bind(&method)
            .bind(&reference)
            .bind(&notes)
            .bind(&receipt_number)
            .bind(&now)
            .bind(&now)
            .execute(&mut *connection)
            .await?;

            for target in &targets {
                let new_balance = target
                    .balance_cents
                    .checked_sub(target.amount_cents)
                    .ok_or_else(|| {
                        AppError::Internal("The allocation balance arithmetic overflowed.".to_string())
                    })?;
                sqlx::query(
                    "INSERT INTO payment_allocations (id, payment_id, debt_id, amount_cents, previous_balance_cents, new_balance_cents, created_at) \
                     VALUES (?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(&target.allocation_id)
                .bind(&payment_id)
                .bind(&target.debt_id)
                .bind(target.amount_cents)
                .bind(target.balance_cents)
                .bind(new_balance)
                .bind(&now)
                .execute(&mut *connection)
                .await?;

                let debt_status = if new_balance == 0 { "paid" } else { "active" };
                sqlx::query(
                    "UPDATE debts SET current_balance_cents = ?, status = ?, updated_at = ? WHERE id = ?",
                )
                .bind(new_balance)
                .bind(debt_status)
                .bind(&now)
                .bind(&target.debt_id)
                .execute(&mut *connection)
                .await?;
            }

            let total_balance_after_cents: i64 = sqlx::query_scalar(
                "SELECT COALESCE(SUM(current_balance_cents), 0) FROM debts \
                 WHERE customer_id = ? AND status <> 'cancelled'",
            )
            .bind(&customer_id)
            .fetch_one(&mut *connection)
            .await?;

            sqlx::query(
                "INSERT INTO receipt_snapshots (payment_id, company_name, company_address, company_phone, company_logo_id, customer_name, customer_phone, administrator, total_balance_after_cents, backfilled, created_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?)",
            )
            .bind(&payment_id)
            .bind(&company_snapshot.name)
            .bind(&company_snapshot.address)
            .bind(&company_snapshot.phone)
            .bind(&company_snapshot.logo_id)
            .bind(&customer_name)
            .bind(&customer_phone)
            .bind(&actor)
            .bind(total_balance_after_cents)
            .bind(&now)
            .execute(&mut *connection)
            .await?;

            for (sequence, target) in targets.iter().enumerate() {
                let new_balance =
                    target
                        .balance_cents
                        .checked_sub(target.amount_cents)
                        .ok_or_else(|| {
                            AppError::Internal(
                                "The allocation balance arithmetic overflowed.".to_string(),
                            )
                        })?;
                sqlx::query(
                    "INSERT INTO receipt_snapshot_allocations (id, payment_id, debt_id, description, debt_date, amount_cents, previous_balance_cents, new_balance_cents, sequence, created_at) \
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(&target.allocation_id)
                .bind(&payment_id)
                .bind(&target.debt_id)
                .bind(&target.description)
                .bind(&target.debt_date)
                .bind(target.amount_cents)
                .bind(target.balance_cents)
                .bind(new_balance)
                .bind(sequence as i64)
                .bind(&now)
                .execute(&mut *connection)
                .await?;
            }

            let audit_id = audit::insert_for_entity_returning_id(
                &mut *connection,
                "payment.recorded",
                PAYMENT_ENTITY_TYPE,
                &payment_id,
                &actor,
                Some(json!({
                    "customerId": customer_id,
                    "paymentDate": payment_date,
                    "amountCents": amount_cents,
                    "method": method,
                    "receiptNumber": receipt_number,
                    "allocationCount": targets.len(),
                })),
            )
            .await?;

            for target in &targets {
                let balance_after = target
                    .balance_cents
                    .checked_sub(target.amount_cents)
                    .ok_or_else(|| {
                        AppError::Internal("The allocation balance arithmetic overflowed.".to_string())
                    })?;
                insert_payment_event(
                    &mut *connection,
                    "payment_allocated",
                    &customer_id,
                    &target.debt_id,
                    &payment_id,
                    -target.amount_cents,
                    target.balance_cents,
                    balance_after,
                    &payment_date,
                    &now,
                    &audit_id,
                )
                .await?;
            }

            load_profile(&mut *connection, &payment_id).await
        })
    })
    .await
}

pub async fn reverse(
    db: &Database,
    state: &SecurityState,
    payment_id: &str,
    reason: &str,
) -> AppResult<PaymentProfile> {
    let actor = auth::require_session(db, state).await?;
    let reason = clean_reason(reason)?;
    let payment_id = payment_id.trim().to_string();

    db.write_session(move |connection| {
        Box::pin(async move {
            let payment = load_payment(&mut *connection, &payment_id)
                .await?
                .ok_or_else(|| AppError::NotFound("Payment not found.".to_string()))?;
            if payment.status != "valid" {
                return Err(AppError::Conflict(
                    "Only a valid payment can be reversed.".to_string(),
                ));
            }
            let allocations = load_allocations(&mut *connection, &payment_id).await?;

            let now = crypto::now_iso();
            let reversed_business_date = crypto::business_date();

            let updated_rows = sqlx::query(
                "UPDATE payments SET status = 'reversed', reversed_at = ?, updated_at = ? WHERE id = ?",
            )
            .bind(&now)
            .bind(&now)
            .bind(&payment_id)
            .execute(&mut *connection)
            .await?
            .rows_affected();
            if updated_rows != 1 {
                return Err(AppError::Internal(
                    "The payment could not be reversed.".to_string(),
                ));
            }

            sqlx::query(
                "INSERT INTO payment_reversals (id, payment_id, reason, reversed_business_date, administrator, created_at) \
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(crypto::new_uuid()?)
            .bind(&payment_id)
            .bind(&reason)
            .bind(&reversed_business_date)
            .bind(&actor)
            .bind(&now)
            .execute(&mut *connection)
            .await?;

            let audit_id = audit::insert_for_entity_returning_id(
                &mut *connection,
                "payment.reversed",
                PAYMENT_ENTITY_TYPE,
                &payment_id,
                &actor,
                Some(json!({
                    "reason": reason,
                    "reversedBusinessDate": reversed_business_date,
                    "amountCents": payment.amount_cents,
                    "allocationCount": allocations.len(),
                })),
            )
            .await?;

            for allocation in &allocations {
                let current_balance: i64 =
                    sqlx::query_scalar("SELECT current_balance_cents FROM debts WHERE id = ?")
                        .bind(&allocation.debt_id)
                        .fetch_one(&mut *connection)
                        .await?;
                let restored_balance = current_balance
                    .checked_add(allocation.amount_cents)
                    .ok_or_else(|| {
                        AppError::Internal("The reversal balance arithmetic overflowed.".to_string())
                    })?;
                sqlx::query(
                    "UPDATE debts SET current_balance_cents = ?, status = 'active', updated_at = ? WHERE id = ?",
                )
                .bind(restored_balance)
                .bind(&now)
                .bind(&allocation.debt_id)
                .execute(&mut *connection)
                .await?;

                insert_payment_event(
                    &mut *connection,
                    "payment_reversed",
                    &payment.customer_id,
                    &allocation.debt_id,
                    &payment_id,
                    allocation.amount_cents,
                    current_balance,
                    restored_balance,
                    &reversed_business_date,
                    &now,
                    &audit_id,
                )
                .await?;
            }

            load_profile(&mut *connection, &payment_id).await
        })
    })
    .await
}

fn clean_reason(reason: &str) -> AppResult<String> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(AppError::Validation("A reason is required.".to_string()));
    }
    if reason.chars().count() > MAX_REASON_LENGTH {
        return Err(AppError::Validation(format!(
            "The reason must be {MAX_REASON_LENGTH} characters or fewer."
        )));
    }
    Ok(reason.to_string())
}

fn clean_payment_input(input: PaymentInput) -> AppResult<PaymentInput> {
    let request_id = input.request_id.trim().to_string();
    if request_id.is_empty() {
        return Err(AppError::Validation(
            "A request id is required.".to_string(),
        ));
    }
    if request_id.chars().count() > MAX_REQUEST_ID_LENGTH {
        return Err(AppError::Validation(format!(
            "The request id must be {MAX_REQUEST_ID_LENGTH} characters or fewer."
        )));
    }

    let customer_id = input.customer_id.trim().to_string();
    if customer_id.is_empty() {
        return Err(AppError::Validation("Select a customer.".to_string()));
    }

    if input.amount_cents <= 0 {
        return Err(AppError::Validation(
            "The payment amount must be greater than zero.".to_string(),
        ));
    }

    let today = today_date()?;
    let payment_date = parse_business_date(&input.payment_date, "payment date")?;
    if payment_date > today {
        return Err(AppError::Validation(
            "The payment date cannot be in the future.".to_string(),
        ));
    }
    let payment_date = payment_date.format("%Y-%m-%d").to_string();

    let method = input.method.trim().to_string();
    if !VALID_METHODS.contains(&method.as_str()) {
        return Err(AppError::Validation("Choose a payment method.".to_string()));
    }

    let reference = clean_optional(input.reference, MAX_REFERENCE_LENGTH, "reference")?;
    if method == "other" && reference.is_none() {
        return Err(AppError::Validation(
            "A reference is required for the Other method.".to_string(),
        ));
    }
    let notes = clean_optional(input.notes, MAX_NOTES_LENGTH, "notes")?;

    let mut seen_debt_ids = HashSet::new();
    let mut allocations = Vec::with_capacity(input.allocations.len());
    for allocation in input.allocations {
        let debt_id = allocation.debt_id.trim().to_string();
        if debt_id.is_empty() {
            return Err(AppError::Validation(
                "Each allocation must name a debt.".to_string(),
            ));
        }
        if allocation.amount_cents <= 0 {
            return Err(AppError::Validation(
                "Each allocation must be greater than zero.".to_string(),
            ));
        }
        if !seen_debt_ids.insert(debt_id.clone()) {
            return Err(AppError::Validation(
                "Each debt may appear only once per payment.".to_string(),
            ));
        }
        allocations.push(PaymentAllocationInput {
            debt_id,
            amount_cents: allocation.amount_cents,
        });
    }
    if allocations.is_empty() {
        return Err(AppError::Validation(
            "Allocate the payment to at least one debt.".to_string(),
        ));
    }

    let mut allocation_sum: i64 = 0;
    for allocation in &allocations {
        allocation_sum = allocation_sum
            .checked_add(allocation.amount_cents)
            .ok_or_else(|| {
                AppError::Validation("The allocation amounts are too large.".to_string())
            })?;
    }
    if allocation_sum != input.amount_cents {
        return Err(AppError::Validation(
            "The allocation amounts must equal the payment amount.".to_string(),
        ));
    }

    Ok(PaymentInput {
        request_id,
        customer_id,
        payment_date,
        amount_cents: input.amount_cents,
        method,
        reference,
        notes,
        allocations,
    })
}

#[allow(clippy::too_many_arguments)]
async fn insert_payment_event(
    connection: &mut SqliteConnection,
    event_type: &str,
    customer_id: &str,
    debt_id: &str,
    payment_id: &str,
    balance_effect_cents: i64,
    balance_before_cents: i64,
    balance_after_cents: i64,
    business_date: &str,
    now: &str,
    activity_log_id: &str,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO financial_events (id, customer_id, debt_id, payment_id, event_type, balance_effect_cents, balance_before_cents, balance_after_cents, business_date, occurred_at, reference_type, reference_id, activity_log_id) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'payment', ?, ?)",
    )
    .bind(crypto::new_uuid()?)
    .bind(customer_id)
    .bind(debt_id)
    .bind(payment_id)
    .bind(event_type)
    .bind(balance_effect_cents)
    .bind(balance_before_cents)
    .bind(balance_after_cents)
    .bind(business_date)
    .bind(now)
    .bind(payment_id)
    .bind(activity_log_id)
    .execute(&mut *connection)
    .await?;

    Ok(())
}

async fn find_by_request_id(
    connection: &mut SqliteConnection,
    request_id: &str,
) -> AppResult<Option<String>> {
    let existing: Option<String> =
        sqlx::query_scalar("SELECT id FROM payments WHERE request_id = ?")
            .bind(request_id)
            .fetch_optional(&mut *connection)
            .await?;
    Ok(existing)
}

async fn load_profile(
    connection: &mut SqliteConnection,
    payment_id: &str,
) -> AppResult<PaymentProfile> {
    let payment = load_payment(&mut *connection, payment_id)
        .await?
        .ok_or_else(|| AppError::Internal("The payment could not be reloaded.".to_string()))?;
    let allocations = load_allocations(&mut *connection, payment_id).await?;
    let reversal = load_reversal(&mut *connection, payment_id).await?;

    Ok(PaymentProfile {
        payment,
        allocations,
        reversal,
    })
}

#[allow(clippy::too_many_arguments)]
fn payload_matches(
    profile: &PaymentProfile,
    customer_id: &str,
    payment_date: &str,
    amount_cents: i64,
    method: &str,
    reference: Option<&str>,
    notes: Option<&str>,
    allocations: &[PaymentAllocationInput],
) -> bool {
    if profile.payment.customer_id != customer_id
        || profile.payment.payment_date != payment_date
        || profile.payment.amount_cents != amount_cents
        || profile.payment.method != method
        || profile.payment.reference.as_deref() != reference
        || profile.payment.notes.as_deref() != notes
    {
        return false;
    }

    let stored: HashMap<&str, i64> = profile
        .allocations
        .iter()
        .map(|allocation| (allocation.debt_id.as_str(), allocation.amount_cents))
        .collect();
    let incoming: HashMap<&str, i64> = allocations
        .iter()
        .map(|allocation| (allocation.debt_id.as_str(), allocation.amount_cents))
        .collect();
    stored == incoming
}

async fn load_payment<'e, E>(executor: E, payment_id: &str) -> AppResult<Option<Payment>>
where
    E: sqlx::SqliteExecutor<'e>,
{
    let query = format!("{PAYMENT_SELECT} WHERE p.id = ?");
    let row = sqlx::query(&query)
        .bind(payment_id)
        .fetch_optional(executor)
        .await?;
    row.as_ref().map(map_payment).transpose()
}

async fn load_allocations<'e, E>(executor: E, payment_id: &str) -> AppResult<Vec<PaymentAllocation>>
where
    E: sqlx::SqliteExecutor<'e>,
{
    let rows = sqlx::query(
        "SELECT pa.id, pa.debt_id, d.description AS debt_description, d.debt_date, \
                pa.amount_cents, pa.previous_balance_cents, pa.new_balance_cents, pa.created_at \
         FROM payment_allocations pa \
         JOIN debts d ON d.id = pa.debt_id \
         WHERE pa.payment_id = ? \
         ORDER BY d.debt_date, d.created_at, d.id",
    )
    .bind(payment_id)
    .fetch_all(executor)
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

async fn load_reversal<'e, E>(executor: E, payment_id: &str) -> AppResult<Option<PaymentReversal>>
where
    E: sqlx::SqliteExecutor<'e>,
{
    let row = sqlx::query(
        "SELECT id, reason, reversed_business_date, administrator, created_at \
         FROM payment_reversals WHERE payment_id = ?",
    )
    .bind(payment_id)
    .fetch_optional(executor)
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

fn clean_optional(value: Option<String>, max: usize, label: &str) -> AppResult<Option<String>> {
    let Some(value) = value else {
        return Ok(None);
    };
    let value = value.trim().to_string();
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > max {
        return Err(AppError::Validation(format!(
            "The {label} must be {max} characters or fewer."
        )));
    }
    Ok(Some(value))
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
