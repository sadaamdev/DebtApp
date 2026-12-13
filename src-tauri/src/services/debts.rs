use chrono::NaiveDate;
use serde::Serialize;
use serde_json::json;
use sqlx::Row;
use sqlx::SqliteConnection;
use sqlx::sqlite::SqliteRow;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::auth::{self, SecurityState};
use crate::services::{audit, crypto};

const DEBT_ENTITY_TYPE: &str = "debt";
pub const MAX_DEBT_CENTS: i64 = 10_000_000_000;
const MAX_DESCRIPTION_LENGTH: usize = 500;
const MAX_NOTES_LENGTH: usize = 2000;
const MAX_REASON_LENGTH: usize = 500;

const DEBT_SELECT: &str = "SELECT d.id, d.customer_id, c.name AS customer_name, c.phone AS customer_phone, \
    d.description, d.original_amount_cents, d.current_balance_cents, \
    COALESCE((SELECT SUM(pa.amount_cents) FROM payment_allocations pa \
              JOIN payments p ON p.id = pa.payment_id \
              WHERE pa.debt_id = d.id AND p.status = 'valid'), 0) AS paid_cents, \
    d.debt_date, d.due_date, d.status, d.source_type, d.recorded_business_date, d.notes, \
    d.created_at, d.updated_at, \
    CASE WHEN d.status = 'active' AND d.current_balance_cents > 0 \
              AND d.due_date IS NOT NULL AND d.due_date < ? THEN 1 ELSE 0 END AS overdue, \
    COALESCE((SELECT COUNT(*) FROM debt_guarantors dg WHERE dg.debt_id = d.id), 0) AS guarantor_count, \
    COALESCE((SELECT COUNT(*) FROM payment_allocations pa WHERE pa.debt_id = d.id), 0) AS allocation_count \
    FROM debts d JOIN customers c ON c.id = d.customer_id";

const DEBT_LIST: &str = " WHERE (? = 'all' OR d.status = ?) \
    AND (? = 'any' \
         OR (? = 'overdue' AND d.status = 'active' AND d.current_balance_cents > 0 AND d.due_date IS NOT NULL AND d.due_date < ?) \
         OR (? = 'has_due_date' AND d.due_date IS NOT NULL) \
         OR (? = 'no_due_date' AND d.due_date IS NULL)) \
    AND (? = '' OR instr(lower(c.name), lower(?)) > 0 OR instr(lower(COALESCE(d.description, '')), lower(?)) > 0) \
    AND (? IS NULL OR d.customer_id = ?) \
    ORDER BY CASE d.status WHEN 'active' THEN 0 WHEN 'paid' THEN 1 ELSE 2 END, d.debt_date DESC, d.created_at DESC, d.id";

#[derive(Debug, Clone)]
pub struct DebtInput {
    pub customer_id: String,
    pub description: Option<String>,
    pub original_amount_cents: i64,
    pub debt_date: String,
    pub due_date: Option<String>,
    pub notes: Option<String>,
    pub guarantor_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct DebtUpdateInput {
    pub description: Option<String>,
    pub due_date: Option<String>,
    pub notes: Option<String>,
    pub guarantor_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Debt {
    pub id: String,
    pub customer_id: String,
    pub customer_name: String,
    pub customer_phone: Option<String>,
    pub description: Option<String>,
    pub original_amount_cents: i64,
    pub current_balance_cents: i64,
    pub paid_cents: i64,
    pub debt_date: String,
    pub due_date: Option<String>,
    pub status: String,
    pub source_type: String,
    pub recorded_business_date: String,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub overdue: bool,
    pub guarantor_count: i64,
    pub allocation_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebtGuarantor {
    pub id: String,
    pub name: String,
    pub phone: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebtAdjustment {
    pub id: String,
    pub adjustment_type: String,
    pub amount_cents: i64,
    pub reason: String,
    pub previous_balance_cents: i64,
    pub new_balance_cents: i64,
    pub administrator: String,
    pub business_date: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebtEvent {
    pub id: String,
    pub event_type: String,
    pub balance_effect_cents: i64,
    pub balance_before_cents: i64,
    pub balance_after_cents: i64,
    pub business_date: String,
    pub occurred_at: String,
    pub reference_type: Option<String>,
    pub reference_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebtProfile {
    pub debt: Debt,
    pub guarantors: Vec<DebtGuarantor>,
    pub adjustments: Vec<DebtAdjustment>,
    pub events: Vec<DebtEvent>,
}

pub async fn list(
    db: &Database,
    state: &SecurityState,
    search: Option<String>,
    status: Option<String>,
    due: Option<String>,
    customer_id: Option<String>,
) -> AppResult<Vec<Debt>> {
    auth::require_session(db, state).await?;
    let status = normalize_status(status.as_deref())?;
    let due = normalize_due(due.as_deref())?;
    let search = search.unwrap_or_default();
    let search = search.trim().to_string();
    let business_date = crypto::business_date();
    let query = format!("{DEBT_SELECT}{DEBT_LIST}");

    let rows = sqlx::query(&query)
        .bind(&business_date)
        .bind(status)
        .bind(status)
        .bind(due)
        .bind(due)
        .bind(&business_date)
        .bind(due)
        .bind(due)
        .bind(&search)
        .bind(&search)
        .bind(&search)
        .bind(customer_id.as_deref())
        .bind(customer_id.as_deref())
        .fetch_all(db.pool())
        .await?;

    rows.iter().map(map_debt).collect()
}

pub async fn get(db: &Database, state: &SecurityState, debt_id: &str) -> AppResult<DebtProfile> {
    auth::require_session(db, state).await?;
    let debt = load_debt(db, debt_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Debt not found.".to_string()))?;
    let guarantors = load_guarantors(db, debt_id).await?;
    let adjustments = load_adjustments(db, debt_id).await?;
    let events = load_events(db, debt_id).await?;

    Ok(DebtProfile {
        debt,
        guarantors,
        adjustments,
        events,
    })
}

pub async fn create(db: &Database, state: &SecurityState, input: DebtInput) -> AppResult<Debt> {
    let actor = auth::require_session(db, state).await?;
    let input = clean_debt_input(input)?;
    let id = crypto::new_uuid()?;
    let insert_id = id.clone();
    let now = crypto::now_iso();
    let recorded_business_date = crypto::business_date();

    let customer_id = input.customer_id;
    let description = input.description;
    let original_amount_cents = input.original_amount_cents;
    let debt_date = input.debt_date;
    let due_date = input.due_date;
    let notes = input.notes;
    let guarantor_ids = input.guarantor_ids;

    db.write_session(move |connection| {
        Box::pin(async move {
            let customer = sqlx::query("SELECT status FROM customers WHERE id = ?")
                .bind(&customer_id)
                .fetch_optional(&mut *connection)
                .await?
                .ok_or_else(|| AppError::NotFound("Customer not found.".to_string()))?;
            let customer_status: String = customer.try_get("status")?;
            if customer_status == "archived" {
                return Err(AppError::Conflict(
                    "An archived customer cannot receive a new debt.".to_string(),
                ));
            }

            for guarantor_id in &guarantor_ids {
                let guarantor = sqlx::query("SELECT status FROM guarantors WHERE id = ?")
                    .bind(guarantor_id)
                    .fetch_optional(&mut *connection)
                    .await?
                    .ok_or_else(|| AppError::NotFound("Guarantor not found.".to_string()))?;
                let guarantor_status: String = guarantor.try_get("status")?;
                if guarantor_status == "archived" {
                    return Err(AppError::Conflict(
                        "An archived guarantor cannot be linked to a new debt.".to_string(),
                    ));
                }
            }

            sqlx::query(
                "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, 'active', 'new', ?, NULL, ?, ?, ?)",
            )
            .bind(&insert_id)
            .bind(&customer_id)
            .bind(&description)
            .bind(original_amount_cents)
            .bind(original_amount_cents)
            .bind(&debt_date)
            .bind(&due_date)
            .bind(&recorded_business_date)
            .bind(&notes)
            .bind(&now)
            .bind(&now)
            .execute(&mut *connection)
            .await?;

            for guarantor_id in &guarantor_ids {
                sqlx::query(
                    "INSERT INTO debt_guarantors (debt_id, guarantor_id, created_at) VALUES (?, ?, ?)",
                )
                .bind(&insert_id)
                .bind(guarantor_id)
                .bind(&now)
                .execute(&mut *connection)
                .await?;
            }

            let audit_id = audit::insert_for_entity_returning_id(
                &mut *connection,
                "debt_created",
                DEBT_ENTITY_TYPE,
                &insert_id,
                &actor,
                Some(json!({
                    "customerId": &customer_id,
                    "originalAmountCents": original_amount_cents,
                    "debtDate": &debt_date,
                })),
            )
            .await?;

            sqlx::query(
                "INSERT INTO financial_events (id, customer_id, debt_id, payment_id, event_type, balance_effect_cents, balance_before_cents, balance_after_cents, business_date, occurred_at, reference_type, reference_id, activity_log_id) \
                 VALUES (?, ?, ?, NULL, 'debt_created', ?, 0, ?, ?, ?, NULL, NULL, ?)",
            )
            .bind(crypto::new_uuid()?)
            .bind(&customer_id)
            .bind(&insert_id)
            .bind(original_amount_cents)
            .bind(original_amount_cents)
            .bind(&debt_date)
            .bind(&now)
            .bind(&audit_id)
            .execute(&mut *connection)
            .await?;

            Ok(())
        })
    })
    .await?;

    load_debt(db, &id)
        .await?
        .ok_or_else(|| AppError::Internal("The debt could not be reloaded.".to_string()))
}

pub async fn update(
    db: &Database,
    state: &SecurityState,
    debt_id: &str,
    input: DebtUpdateInput,
) -> AppResult<Debt> {
    let actor = auth::require_session(db, state).await?;
    let description = clean_optional(input.description, MAX_DESCRIPTION_LENGTH, "description")?;
    let notes = clean_optional(input.notes, MAX_NOTES_LENGTH, "notes")?;
    let due_date = match input.due_date {
        Some(value) => {
            let value = value.trim();
            if value.is_empty() {
                None
            } else {
                Some(parse_business_date(value, "due date")?)
            }
        }
        None => None,
    };
    let guarantor_ids = clean_guarantor_ids(input.guarantor_ids);

    let debt_id = debt_id.trim().to_string();
    let transaction_debt_id = debt_id.clone();

    db.write_session(move |connection| {
        Box::pin(async move {
            let debt_id = transaction_debt_id;
            let debt = load_debt_for_update(&mut *connection, &debt_id).await?;
            if debt.status == "cancelled" {
                return Err(AppError::Conflict(
                    "A cancelled debt cannot be edited.".to_string(),
                ));
            }

            if let Some(due_date) = &due_date {
                let debt_date = parse_stored_date(&debt.debt_date)?;
                if *due_date < debt_date {
                    return Err(AppError::Validation(
                        "The due date cannot be before the debt date.".to_string(),
                    ));
                }
            }

            let existing: Vec<String> = sqlx::query_scalar(
                "SELECT guarantor_id FROM debt_guarantors WHERE debt_id = ? ORDER BY guarantor_id",
            )
            .bind(&debt_id)
            .fetch_all(&mut *connection)
            .await?;
            let added: Vec<String> = guarantor_ids
                .iter()
                .filter(|id| !existing.contains(id))
                .cloned()
                .collect();
            let removed: Vec<String> = existing
                .iter()
                .filter(|id| !guarantor_ids.contains(id))
                .cloned()
                .collect();

            for guarantor_id in &added {
                let guarantor = sqlx::query("SELECT status FROM guarantors WHERE id = ?")
                    .bind(guarantor_id)
                    .fetch_optional(&mut *connection)
                    .await?
                    .ok_or_else(|| AppError::NotFound("Guarantor not found.".to_string()))?;
                let guarantor_status: String = guarantor.try_get("status")?;
                if guarantor_status == "archived" {
                    return Err(AppError::Conflict(
                        "An archived guarantor cannot be linked to a debt.".to_string(),
                    ));
                }
            }

            let now = crypto::now_iso();
            for guarantor_id in &added {
                sqlx::query(
                    "INSERT INTO debt_guarantors (debt_id, guarantor_id, created_at) VALUES (?, ?, ?)",
                )
                .bind(&debt_id)
                .bind(guarantor_id)
                .bind(&now)
                .execute(&mut *connection)
                .await?;
            }
            for guarantor_id in &removed {
                sqlx::query("DELETE FROM debt_guarantors WHERE debt_id = ? AND guarantor_id = ?")
                    .bind(&debt_id)
                    .bind(guarantor_id)
                    .execute(&mut *connection)
                    .await?;
            }

            let due_date_text = due_date.map(|date| date.format("%Y-%m-%d").to_string());
            sqlx::query(
                "UPDATE debts SET description = ?, due_date = ?, notes = ?, updated_at = ? WHERE id = ?",
            )
            .bind(&description)
            .bind(&due_date_text)
            .bind(&notes)
            .bind(&now)
            .bind(&debt_id)
            .execute(&mut *connection)
            .await?;

            audit::insert_for_entity(
                &mut *connection,
                "debt_updated",
                DEBT_ENTITY_TYPE,
                &debt_id,
                &actor,
                Some(json!({
                    "addedGuarantorIds": added,
                    "removedGuarantorIds": removed,
                    "dueDate": due_date_text,
                })),
            )
            .await?;

            Ok(())
        })
    })
    .await?;

    load_debt(db, &debt_id)
        .await?
        .ok_or_else(|| AppError::Internal("The debt could not be reloaded.".to_string()))
}

pub async fn correct_original(
    db: &Database,
    state: &SecurityState,
    debt_id: &str,
    new_original_amount_cents: i64,
    reason: &str,
) -> AppResult<Debt> {
    let actor = auth::require_session(db, state).await?;
    if new_original_amount_cents <= 0 {
        return Err(AppError::Validation(
            "The original amount must be greater than zero.".to_string(),
        ));
    }
    if new_original_amount_cents > MAX_DEBT_CENTS {
        return Err(AppError::Validation(format!(
            "The original amount must be {MAX_DEBT_CENTS} cents or less."
        )));
    }
    let reason = clean_reason(reason)?;

    let debt_id = debt_id.trim().to_string();
    let transaction_debt_id = debt_id.clone();

    db.write_session(move |connection| {
        Box::pin(async move {
            let debt_id = transaction_debt_id;
            let debt = load_debt_for_update(&mut *connection, &debt_id).await?;
            if debt.status == "cancelled" {
                return Err(AppError::Conflict(
                    "A cancelled debt cannot be corrected.".to_string(),
                ));
            }
            if count_allocations_ever(&mut *connection, &debt_id).await? > 0 {
                return Err(AppError::Conflict(
                    "The original amount cannot change after a payment is allocated."
                        .to_string(),
                ));
            }
            if new_original_amount_cents == debt.original_amount_cents {
                return Err(AppError::Conflict(
                    "The corrected amount equals the current original amount.".to_string(),
                ));
            }

            let difference = new_original_amount_cents - debt.original_amount_cents;
            let previous_balance = debt.current_balance_cents;
            let Some(new_balance) = previous_balance
                .checked_add(difference)
                .filter(|balance| *balance >= 0)
            else {
                return Err(AppError::Conflict(
                    "The correction cannot make the balance negative.".to_string(),
                ));
            };
            let now = crypto::now_iso();

            let adjustment_id = insert_adjustment(
                &mut *connection,
                &debt_id,
                "original_amount_correction",
                difference,
                &reason,
                previous_balance,
                new_balance,
                &actor,
                &now,
            )
            .await?;

            sqlx::query(
                "UPDATE debts SET original_amount_cents = ?, current_balance_cents = ?, status = ?, updated_at = ? WHERE id = ?",
            )
            .bind(new_original_amount_cents)
            .bind(new_balance)
            .bind(status_for_balance(new_balance))
            .bind(&now)
            .bind(&debt_id)
            .execute(&mut *connection)
            .await?;

            let audit_id = audit::insert_for_entity_returning_id(
                &mut *connection,
                "debt_original_corrected",
                DEBT_ENTITY_TYPE,
                &debt_id,
                &actor,
                Some(json!({
                    "previousOriginalAmountCents": debt.original_amount_cents,
                    "newOriginalAmountCents": new_original_amount_cents,
                    "reason": &reason,
                })),
            )
            .await?;

            let event_type = if difference > 0 {
                "adjustment_increase"
            } else {
                "adjustment_decrease"
            };
            insert_balance_event(
                &mut *connection,
                &debt.customer_id,
                &debt_id,
                event_type,
                difference,
                previous_balance,
                new_balance,
                &now,
                Some("adjustment"),
                Some(&adjustment_id),
                &audit_id,
            )
            .await?;

            Ok(())
        })
    })
    .await?;

    load_debt(db, &debt_id)
        .await?
        .ok_or_else(|| AppError::Internal("The debt could not be reloaded.".to_string()))
}

pub async fn increase(
    db: &Database,
    state: &SecurityState,
    debt_id: &str,
    amount_cents: i64,
    reason: &str,
) -> AppResult<Debt> {
    apply_adjustment(db, state, debt_id, amount_cents, reason, true).await
}

pub async fn decrease(
    db: &Database,
    state: &SecurityState,
    debt_id: &str,
    amount_cents: i64,
    reason: &str,
) -> AppResult<Debt> {
    apply_adjustment(db, state, debt_id, amount_cents, reason, false).await
}

async fn apply_adjustment(
    db: &Database,
    state: &SecurityState,
    debt_id: &str,
    amount_cents: i64,
    reason: &str,
    is_increase: bool,
) -> AppResult<Debt> {
    let actor = auth::require_session(db, state).await?;
    if amount_cents <= 0 {
        return Err(AppError::Validation(
            "The adjustment amount must be greater than zero.".to_string(),
        ));
    }
    let reason = clean_reason(reason)?;

    let debt_id = debt_id.trim().to_string();
    let transaction_debt_id = debt_id.clone();

    db.write_session(move |connection| {
        Box::pin(async move {
            let debt_id = transaction_debt_id;
            let debt = load_debt_for_update(&mut *connection, &debt_id).await?;
            if debt.status == "cancelled" {
                return Err(AppError::Conflict(
                    "A cancelled debt cannot be adjusted.".to_string(),
                ));
            }

            let previous_balance = debt.current_balance_cents;
            let new_balance = if is_increase {
                previous_balance + amount_cents
            } else {
                previous_balance - amount_cents
            };
            if new_balance < 0 {
                return Err(AppError::Conflict(
                    "The decrease cannot exceed the current balance.".to_string(),
                ));
            }

            let (adjustment_type, event_type, action) = if is_increase {
                ("increase", "adjustment_increase", "debt_increased")
            } else {
                ("decrease", "adjustment_decrease", "debt_decreased")
            };
            let status = status_for_balance(new_balance);
            let now = crypto::now_iso();

            let adjustment_id = insert_adjustment(
                &mut *connection,
                &debt_id,
                adjustment_type,
                amount_cents,
                &reason,
                previous_balance,
                new_balance,
                &actor,
                &now,
            )
            .await?;

            sqlx::query(
                "UPDATE debts SET current_balance_cents = ?, status = ?, updated_at = ? WHERE id = ?",
            )
            .bind(new_balance)
            .bind(status)
            .bind(&now)
            .bind(&debt_id)
            .execute(&mut *connection)
            .await?;

            let audit_id = audit::insert_for_entity_returning_id(
                &mut *connection,
                action,
                DEBT_ENTITY_TYPE,
                &debt_id,
                &actor,
                Some(json!({
                    "amountCents": amount_cents,
                    "previousBalanceCents": previous_balance,
                    "newBalanceCents": new_balance,
                    "reason": &reason,
                })),
            )
            .await?;

            let effect = if is_increase {
                amount_cents
            } else {
                -amount_cents
            };
            insert_balance_event(
                &mut *connection,
                &debt.customer_id,
                &debt_id,
                event_type,
                effect,
                previous_balance,
                new_balance,
                &now,
                Some("adjustment"),
                Some(&adjustment_id),
                &audit_id,
            )
            .await?;

            Ok(())
        })
    })
    .await?;

    load_debt(db, &debt_id)
        .await?
        .ok_or_else(|| AppError::Internal("The debt could not be reloaded.".to_string()))
}

pub async fn cancel(
    db: &Database,
    state: &SecurityState,
    debt_id: &str,
    reason: &str,
) -> AppResult<Debt> {
    let actor = auth::require_session(db, state).await?;
    let reason = clean_reason(reason)?;

    let debt_id = debt_id.trim().to_string();
    let transaction_debt_id = debt_id.clone();

    db.write_session(move |connection| {
        Box::pin(async move {
            let debt_id = transaction_debt_id;
            let debt = load_debt_for_update(&mut *connection, &debt_id).await?;
            if debt.status == "cancelled" {
                return Err(AppError::Conflict(
                    "The debt is already cancelled.".to_string(),
                ));
            }
            if has_valid_allocation(&mut *connection, &debt_id).await? {
                return Err(AppError::Conflict(
                    "A debt with valid payments cannot be cancelled.".to_string(),
                ));
            }

            let previous_balance = debt.current_balance_cents;
            let now = crypto::now_iso();

            let adjustment_id = if previous_balance > 0 {
                Some(
                    insert_adjustment(
                        &mut *connection,
                        &debt_id,
                        "decrease",
                        previous_balance,
                        &reason,
                        previous_balance,
                        0,
                        &actor,
                        &now,
                    )
                    .await?,
                )
            } else {
                None
            };

            sqlx::query(
                "UPDATE debts SET current_balance_cents = 0, status = 'cancelled', updated_at = ? WHERE id = ?",
            )
            .bind(&now)
            .bind(&debt_id)
            .execute(&mut *connection)
            .await?;

            let audit_id = audit::insert_for_entity_returning_id(
                &mut *connection,
                "debt_cancelled",
                DEBT_ENTITY_TYPE,
                &debt_id,
                &actor,
                Some(json!({
                    "reason": &reason,
                    "cancelledBalanceCents": previous_balance,
                })),
            )
            .await?;

            let reference_type = adjustment_id.as_ref().map(|_| "adjustment");
            insert_balance_event(
                &mut *connection,
                &debt.customer_id,
                &debt_id,
                "debt_cancelled",
                -previous_balance,
                previous_balance,
                0,
                &now,
                reference_type,
                adjustment_id.as_deref(),
                &audit_id,
            )
            .await?;

            Ok(())
        })
    })
    .await?;

    load_debt(db, &debt_id)
        .await?
        .ok_or_else(|| AppError::Internal("The debt could not be reloaded.".to_string()))
}

async fn load_debt(db: &Database, debt_id: &str) -> AppResult<Option<Debt>> {
    let query = format!("{DEBT_SELECT} WHERE d.id = ?");
    let row = sqlx::query(&query)
        .bind(crypto::business_date())
        .bind(debt_id)
        .fetch_optional(db.pool())
        .await?;

    row.as_ref().map(map_debt).transpose()
}

async fn load_guarantors(db: &Database, debt_id: &str) -> AppResult<Vec<DebtGuarantor>> {
    let rows = sqlx::query(
        "SELECT g.id, g.name, g.phone, g.status \
         FROM guarantors g \
         JOIN debt_guarantors dg ON dg.guarantor_id = g.id \
         WHERE dg.debt_id = ? \
         ORDER BY g.name COLLATE NOCASE, g.created_at",
    )
    .bind(debt_id)
    .fetch_all(db.pool())
    .await?;

    rows.iter()
        .map(|row| {
            Ok(DebtGuarantor {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                phone: row.try_get("phone")?,
                status: row.try_get("status")?,
            })
        })
        .collect()
}

async fn load_adjustments(db: &Database, debt_id: &str) -> AppResult<Vec<DebtAdjustment>> {
    let rows = sqlx::query(
        "SELECT id, type AS adjustment_type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at \
         FROM financial_adjustments WHERE debt_id = ? ORDER BY business_date, created_at, rowid",
    )
    .bind(debt_id)
    .fetch_all(db.pool())
    .await?;

    rows.iter()
        .map(|row| {
            Ok(DebtAdjustment {
                id: row.try_get("id")?,
                adjustment_type: row.try_get("adjustment_type")?,
                amount_cents: row.try_get("amount_cents")?,
                reason: row.try_get("reason")?,
                previous_balance_cents: row.try_get("previous_balance_cents")?,
                new_balance_cents: row.try_get("new_balance_cents")?,
                administrator: row.try_get("administrator")?,
                business_date: row.try_get("business_date")?,
                created_at: row.try_get("created_at")?,
            })
        })
        .collect()
}

async fn load_events(db: &Database, debt_id: &str) -> AppResult<Vec<DebtEvent>> {
    let rows = sqlx::query(
        "SELECT id, event_type, balance_effect_cents, balance_before_cents, balance_after_cents, business_date, occurred_at, reference_type, reference_id \
         FROM financial_events WHERE debt_id = ? ORDER BY business_date, occurred_at, rowid",
    )
    .bind(debt_id)
    .fetch_all(db.pool())
    .await?;

    rows.iter()
        .map(|row| {
            Ok(DebtEvent {
                id: row.try_get("id")?,
                event_type: row.try_get("event_type")?,
                balance_effect_cents: row.try_get("balance_effect_cents")?,
                balance_before_cents: row.try_get("balance_before_cents")?,
                balance_after_cents: row.try_get("balance_after_cents")?,
                business_date: row.try_get("business_date")?,
                occurred_at: row.try_get("occurred_at")?,
                reference_type: row.try_get("reference_type")?,
                reference_id: row.try_get("reference_id")?,
            })
        })
        .collect()
}

fn map_debt(row: &SqliteRow) -> AppResult<Debt> {
    let overdue: i64 = row.try_get("overdue")?;
    Ok(Debt {
        id: row.try_get("id")?,
        customer_id: row.try_get("customer_id")?,
        customer_name: row.try_get("customer_name")?,
        customer_phone: row.try_get("customer_phone")?,
        description: row.try_get("description")?,
        original_amount_cents: row.try_get("original_amount_cents")?,
        current_balance_cents: row.try_get("current_balance_cents")?,
        paid_cents: row.try_get("paid_cents")?,
        debt_date: row.try_get("debt_date")?,
        due_date: row.try_get("due_date")?,
        status: row.try_get("status")?,
        source_type: row.try_get("source_type")?,
        recorded_business_date: row.try_get("recorded_business_date")?,
        notes: row.try_get("notes")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        overdue: overdue != 0,
        guarantor_count: row.try_get("guarantor_count")?,
        allocation_count: row.try_get("allocation_count")?,
    })
}

struct LoadedDebt {
    customer_id: String,
    original_amount_cents: i64,
    current_balance_cents: i64,
    debt_date: String,
    status: String,
}

async fn load_debt_for_update(
    connection: &mut SqliteConnection,
    debt_id: &str,
) -> AppResult<LoadedDebt> {
    let row = sqlx::query(
        "SELECT customer_id, original_amount_cents, current_balance_cents, debt_date, status \
         FROM debts WHERE id = ?",
    )
    .bind(debt_id)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(|| AppError::NotFound("Debt not found.".to_string()))?;

    Ok(LoadedDebt {
        customer_id: row.try_get("customer_id")?,
        original_amount_cents: row.try_get("original_amount_cents")?,
        current_balance_cents: row.try_get("current_balance_cents")?,
        debt_date: row.try_get("debt_date")?,
        status: row.try_get("status")?,
    })
}

async fn count_allocations_ever(
    connection: &mut SqliteConnection,
    debt_id: &str,
) -> AppResult<i64> {
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM payment_allocations WHERE debt_id = ?")
            .bind(debt_id)
            .fetch_one(&mut *connection)
            .await?;
    Ok(count)
}

async fn has_valid_allocation(connection: &mut SqliteConnection, debt_id: &str) -> AppResult<bool> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payment_allocations pa \
         JOIN payments p ON p.id = pa.payment_id \
         WHERE pa.debt_id = ? AND p.status = 'valid'",
    )
    .bind(debt_id)
    .fetch_one(&mut *connection)
    .await?;
    Ok(count > 0)
}

#[allow(clippy::too_many_arguments)]
async fn insert_adjustment(
    connection: &mut SqliteConnection,
    debt_id: &str,
    adjustment_type: &str,
    amount_cents: i64,
    reason: &str,
    previous_balance_cents: i64,
    new_balance_cents: i64,
    administrator: &str,
    now: &str,
) -> AppResult<String> {
    let id = crypto::new_uuid()?;
    sqlx::query(
        "INSERT INTO financial_adjustments (id, debt_id, type, amount_cents, reason, previous_balance_cents, new_balance_cents, administrator, business_date, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(debt_id)
    .bind(adjustment_type)
    .bind(amount_cents)
    .bind(reason)
    .bind(previous_balance_cents)
    .bind(new_balance_cents)
    .bind(administrator)
    .bind(crypto::business_date())
    .bind(now)
    .execute(&mut *connection)
    .await?;

    Ok(id)
}

#[allow(clippy::too_many_arguments)]
async fn insert_balance_event(
    connection: &mut SqliteConnection,
    customer_id: &str,
    debt_id: &str,
    event_type: &str,
    balance_effect_cents: i64,
    balance_before_cents: i64,
    balance_after_cents: i64,
    now: &str,
    reference_type: Option<&str>,
    reference_id: Option<&str>,
    activity_log_id: &str,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO financial_events (id, customer_id, debt_id, payment_id, event_type, balance_effect_cents, balance_before_cents, balance_after_cents, business_date, occurred_at, reference_type, reference_id, activity_log_id) \
         VALUES (?, ?, ?, NULL, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(crypto::new_uuid()?)
    .bind(customer_id)
    .bind(debt_id)
    .bind(event_type)
    .bind(balance_effect_cents)
    .bind(balance_before_cents)
    .bind(balance_after_cents)
    .bind(crypto::business_date())
    .bind(now)
    .bind(reference_type)
    .bind(reference_id)
    .bind(activity_log_id)
    .execute(&mut *connection)
    .await?;

    Ok(())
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

fn clean_guarantor_ids(guarantor_ids: Vec<String>) -> Vec<String> {
    let mut cleaned = Vec::new();
    for id in guarantor_ids {
        let id = id.trim();
        if id.is_empty() {
            continue;
        }
        if !cleaned.iter().any(|existing| existing == id) {
            cleaned.push(id.to_string());
        }
    }
    cleaned
}

fn status_for_balance(balance_cents: i64) -> &'static str {
    if balance_cents == 0 { "paid" } else { "active" }
}

fn parse_stored_date(value: &str) -> AppResult<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| AppError::Internal("A stored date has an invalid format.".to_string()))
}

fn normalize_status(status: Option<&str>) -> AppResult<&'static str> {
    let status = status.unwrap_or("active").trim();
    match status {
        "active" => Ok("active"),
        "paid" => Ok("paid"),
        "cancelled" => Ok("cancelled"),
        "all" => Ok("all"),
        _ => Err(AppError::Validation(
            "Unknown debt status filter.".to_string(),
        )),
    }
}

fn normalize_due(due: Option<&str>) -> AppResult<&'static str> {
    let due = due.unwrap_or("any").trim();
    match due {
        "any" => Ok("any"),
        "overdue" => Ok("overdue"),
        "has_due_date" => Ok("has_due_date"),
        "no_due_date" => Ok("no_due_date"),
        _ => Err(AppError::Validation(
            "Unknown debt due-date filter.".to_string(),
        )),
    }
}

fn clean_debt_input(input: DebtInput) -> AppResult<DebtInput> {
    let customer_id = input.customer_id.trim().to_string();
    if customer_id.is_empty() {
        return Err(AppError::Validation("Select a customer.".to_string()));
    }

    if input.original_amount_cents <= 0 {
        return Err(AppError::Validation(
            "The original amount must be greater than zero.".to_string(),
        ));
    }
    if input.original_amount_cents > MAX_DEBT_CENTS {
        return Err(AppError::Validation(format!(
            "The original amount must be {MAX_DEBT_CENTS} cents or less."
        )));
    }

    let today = today_date()?;
    let debt_date = parse_business_date(&input.debt_date, "debt date")?;
    if debt_date > today {
        return Err(AppError::Validation(
            "The debt date cannot be in the future.".to_string(),
        ));
    }

    let due_date = match input.due_date {
        Some(value) => {
            let value = value.trim();
            if value.is_empty() {
                None
            } else {
                let date = parse_business_date(value, "due date")?;
                if date < debt_date {
                    return Err(AppError::Validation(
                        "The due date cannot be before the debt date.".to_string(),
                    ));
                }
                Some(date.format("%Y-%m-%d").to_string())
            }
        }
        None => None,
    };

    let description = clean_optional(input.description, MAX_DESCRIPTION_LENGTH, "description")?;
    let notes = clean_optional(input.notes, MAX_NOTES_LENGTH, "notes")?;

    let guarantor_ids = clean_guarantor_ids(input.guarantor_ids);

    Ok(DebtInput {
        customer_id,
        description,
        original_amount_cents: input.original_amount_cents,
        debt_date: debt_date.format("%Y-%m-%d").to_string(),
        due_date,
        notes,
        guarantor_ids,
    })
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

fn clean_optional(value: Option<String>, max: usize, label: &str) -> AppResult<Option<String>> {
    let Some(value) = value else {
        return Ok(None);
    };
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > max {
        return Err(AppError::Validation(format!(
            "The {label} must be {max} characters or fewer."
        )));
    }
    Ok(Some(value.to_string()))
}
