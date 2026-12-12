use serde::Serialize;
use serde_json::json;
use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::auth::{self, SecurityState};
use crate::services::contacts::{self, ContactInput, ContactRef};
use crate::services::{audit, crypto};

const CUSTOMER_ENTITY_TYPE: &str = "customer";

const CUSTOMER_SELECT: &str = "SELECT c.id, c.name, c.phone, c.address, c.notes, c.status, c.archived_at, c.created_at, c.updated_at, \
    COALESCE((SELECT SUM(d.current_balance_cents) FROM debts d WHERE d.customer_id = c.id AND d.status <> 'cancelled'), 0) AS outstanding_cents, \
    COALESCE((SELECT COUNT(*) FROM debts d WHERE d.customer_id = c.id AND d.status = 'active' AND d.current_balance_cents > 0), 0) AS active_debt_count, \
    COALESCE((SELECT COUNT(*) FROM debts d WHERE d.customer_id = c.id AND d.status = 'active' AND d.current_balance_cents > 0 AND d.due_date IS NOT NULL AND d.due_date < ?), 0) AS overdue_debt_count \
    FROM customers c";

const CUSTOMER_LIST: &str = "SELECT c.id, c.name, c.phone, c.address, c.notes, c.status, c.archived_at, c.created_at, c.updated_at, \
    COALESCE((SELECT SUM(d.current_balance_cents) FROM debts d WHERE d.customer_id = c.id AND d.status <> 'cancelled'), 0) AS outstanding_cents, \
    COALESCE((SELECT COUNT(*) FROM debts d WHERE d.customer_id = c.id AND d.status = 'active' AND d.current_balance_cents > 0), 0) AS active_debt_count, \
    COALESCE((SELECT COUNT(*) FROM debts d WHERE d.customer_id = c.id AND d.status = 'active' AND d.current_balance_cents > 0 AND d.due_date IS NOT NULL AND d.due_date < ?), 0) AS overdue_debt_count \
    FROM customers c \
    WHERE (? = 'all' OR c.status = ?) \
      AND (? = '' OR instr(lower(c.name), lower(?)) > 0 OR (? <> '' AND instr(COALESCE(c.phone_normalized, ''), ?) > 0)) \
    ORDER BY CASE c.status WHEN 'active' THEN 0 ELSE 1 END, c.name COLLATE NOCASE, c.created_at";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Customer {
    pub id: String,
    pub name: String,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub notes: Option<String>,
    pub status: String,
    pub archived_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub outstanding_cents: i64,
    pub active_debt_count: i64,
    pub overdue_debt_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerSummary {
    pub total_debt_cents: i64,
    pub total_paid_cents: i64,
    pub outstanding_cents: i64,
    pub active_debt_count: i64,
    pub paid_debt_count: i64,
    pub overdue_debt_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerProfile {
    pub customer: Customer,
    pub summary: CustomerSummary,
    pub guarantors: Vec<ContactRef>,
}

pub async fn list(
    db: &Database,
    state: &SecurityState,
    search: Option<String>,
    status: Option<String>,
) -> AppResult<Vec<Customer>> {
    auth::require_session(db, state).await?;
    let status = normalize_status(status.as_deref())?;
    let search = search.unwrap_or_default();
    let search = search.trim().to_string();
    let digits = contacts::phone_digits(&search);
    let business_date = crypto::business_date();

    let rows = sqlx::query(CUSTOMER_LIST)
        .bind(&business_date)
        .bind(status)
        .bind(status)
        .bind(&search)
        .bind(&search)
        .bind(&digits)
        .bind(&digits)
        .fetch_all(db.pool())
        .await?;

    rows.iter().map(map_customer).collect()
}

pub async fn get(
    db: &Database,
    state: &SecurityState,
    customer_id: &str,
) -> AppResult<CustomerProfile> {
    auth::require_session(db, state).await?;
    let customer = load_customer(db, customer_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Customer not found.".to_string()))?;
    let summary = load_summary(db, customer_id).await?;
    let guarantors = load_guarantors(db, customer_id).await?;

    Ok(CustomerProfile {
        customer,
        summary,
        guarantors,
    })
}

pub async fn create(
    db: &Database,
    state: &SecurityState,
    input: ContactInput,
) -> AppResult<Customer> {
    let actor = auth::require_session(db, state).await?;
    let contact = contacts::clean_contact(input)?;
    let id = crypto::new_uuid()?;
    let now = crypto::now_iso();

    let insert_id = id.clone();
    let audit_id = id.clone();
    let audit_name = contact.name.clone();
    let audit_phone = contact.phone.clone();
    let contact_for_insert = contact.clone();

    db.write_session(move |connection| {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO customers (id, name, phone, phone_normalized, address, notes, status, archived_at, created_at, updated_at) \
                 VALUES (?, ?, ?, ?, ?, ?, 'active', NULL, ?, ?)",
            )
            .bind(&insert_id)
            .bind(&contact_for_insert.name)
            .bind(&contact_for_insert.phone)
            .bind(&contact_for_insert.phone_normalized)
            .bind(&contact_for_insert.address)
            .bind(&contact_for_insert.notes)
            .bind(&now)
            .bind(&now)
            .execute(&mut *connection)
            .await?;

            audit::insert_for_entity(
                &mut *connection,
                "customer_created",
                CUSTOMER_ENTITY_TYPE,
                &audit_id,
                &actor,
                Some(json!({ "name": audit_name, "phone": audit_phone })),
            )
            .await
        })
    })
    .await?;

    load_customer(db, &id)
        .await?
        .ok_or_else(|| AppError::Internal("The customer could not be reloaded.".to_string()))
}

pub async fn update(
    db: &Database,
    state: &SecurityState,
    customer_id: &str,
    input: ContactInput,
) -> AppResult<Customer> {
    let actor = auth::require_session(db, state).await?;
    let contact = contacts::clean_contact(input)?;
    let now = crypto::now_iso();

    let id = customer_id.to_string();
    let update_id = id.clone();
    let audit_id = id.clone();
    let audit_name = contact.name.clone();
    let audit_phone = contact.phone.clone();

    db.write_session(move |connection| {
        Box::pin(async move {
            let result = sqlx::query(
                "UPDATE customers SET name = ?, phone = ?, phone_normalized = ?, address = ?, notes = ?, updated_at = ? WHERE id = ?",
            )
            .bind(&contact.name)
            .bind(&contact.phone)
            .bind(&contact.phone_normalized)
            .bind(&contact.address)
            .bind(&contact.notes)
            .bind(&now)
            .bind(&update_id)
            .execute(&mut *connection)
            .await?;

            if result.rows_affected() == 0 {
                return Err(AppError::NotFound("Customer not found.".to_string()));
            }

            audit::insert_for_entity(
                &mut *connection,
                "customer_updated",
                CUSTOMER_ENTITY_TYPE,
                &audit_id,
                &actor,
                Some(json!({ "name": audit_name, "phone": audit_phone })),
            )
            .await
        })
    })
    .await?;

    load_customer(db, &id)
        .await?
        .ok_or_else(|| AppError::Internal("The customer could not be reloaded.".to_string()))
}

pub async fn archive(
    db: &Database,
    state: &SecurityState,
    customer_id: &str,
) -> AppResult<Customer> {
    let actor = auth::require_session(db, state).await?;
    let id = customer_id.to_string();
    let now = crypto::now_iso();

    db.write_session(move |connection| {
        Box::pin(async move {
            let row = sqlx::query("SELECT name, status FROM customers WHERE id = ?")
                .bind(&id)
                .fetch_optional(&mut *connection)
                .await?
                .ok_or_else(|| AppError::NotFound("Customer not found.".to_string()))?;
            let name: String = row.try_get("name")?;
            let status: String = row.try_get("status")?;

            if status == "archived" {
                return Err(AppError::Conflict(
                    "This customer is already archived.".to_string(),
                ));
            }

            let outstanding: i64 = sqlx::query_scalar(
                "SELECT COALESCE(SUM(current_balance_cents), 0) FROM debts WHERE customer_id = ? AND status <> 'cancelled'",
            )
            .bind(&id)
            .fetch_one(&mut *connection)
            .await?;

            if outstanding > 0 {
                return Err(AppError::Conflict(
                    "A customer with an outstanding balance cannot be archived.".to_string(),
                ));
            }

            sqlx::query(
                "UPDATE customers SET status = 'archived', archived_at = ?, updated_at = ? WHERE id = ?",
            )
            .bind(&now)
            .bind(&now)
            .bind(&id)
            .execute(&mut *connection)
            .await?;

            audit::insert_for_entity(
                &mut *connection,
                "customer_archived",
                CUSTOMER_ENTITY_TYPE,
                &id,
                &actor,
                Some(json!({ "name": name })),
            )
            .await
        })
    })
    .await?;

    load_customer(db, customer_id)
        .await?
        .ok_or_else(|| AppError::Internal("The customer could not be reloaded.".to_string()))
}

pub async fn restore(
    db: &Database,
    state: &SecurityState,
    customer_id: &str,
) -> AppResult<Customer> {
    let actor = auth::require_session(db, state).await?;
    let id = customer_id.to_string();
    let now = crypto::now_iso();

    db.write_session(move |connection| {
        Box::pin(async move {
            let row = sqlx::query("SELECT name, status FROM customers WHERE id = ?")
                .bind(&id)
                .fetch_optional(&mut *connection)
                .await?
                .ok_or_else(|| AppError::NotFound("Customer not found.".to_string()))?;
            let name: String = row.try_get("name")?;
            let status: String = row.try_get("status")?;

            if status == "active" {
                return Err(AppError::Conflict(
                    "This customer is already active.".to_string(),
                ));
            }

            sqlx::query(
                "UPDATE customers SET status = 'active', archived_at = NULL, updated_at = ? WHERE id = ?",
            )
            .bind(&now)
            .bind(&id)
            .execute(&mut *connection)
            .await?;

            audit::insert_for_entity(
                &mut *connection,
                "customer_restored",
                CUSTOMER_ENTITY_TYPE,
                &id,
                &actor,
                Some(json!({ "name": name })),
            )
            .await
        })
    })
    .await?;

    load_customer(db, customer_id)
        .await?
        .ok_or_else(|| AppError::Internal("The customer could not be reloaded.".to_string()))
}

pub async fn duplicates(
    db: &Database,
    state: &SecurityState,
    name: &str,
    exclude_id: Option<&str>,
) -> AppResult<Vec<ContactRef>> {
    auth::require_session(db, state).await?;
    let name = name.trim();
    if name.is_empty() {
        return Ok(Vec::new());
    }

    let rows = sqlx::query(
        "SELECT id, name, phone, status FROM customers \
         WHERE trim(name) = trim(?) COLLATE NOCASE \
           AND (? IS NULL OR id <> ?) \
         ORDER BY CASE status WHEN 'active' THEN 0 ELSE 1 END, created_at \
         LIMIT 5",
    )
    .bind(name)
    .bind(exclude_id)
    .bind(exclude_id)
    .fetch_all(db.pool())
    .await?;

    rows.iter()
        .map(|row| {
            Ok(ContactRef {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                phone: row.try_get("phone")?,
                status: row.try_get("status")?,
            })
        })
        .collect::<AppResult<Vec<_>>>()
}

async fn load_customer(db: &Database, customer_id: &str) -> AppResult<Option<Customer>> {
    let business_date = crypto::business_date();
    let query = format!("{CUSTOMER_SELECT} WHERE c.id = ?");
    let row = sqlx::query(&query)
        .bind(business_date)
        .bind(customer_id)
        .fetch_optional(db.pool())
        .await?;

    row.as_ref().map(map_customer).transpose()
}

async fn load_summary(db: &Database, customer_id: &str) -> AppResult<CustomerSummary> {
    let business_date = crypto::business_date();
    let row = sqlx::query(
        "SELECT \
            COALESCE((SELECT SUM(d.original_amount_cents) FROM debts d WHERE d.customer_id = ?), 0) AS total_debt_cents, \
            COALESCE((SELECT SUM(pa.amount_cents) FROM payment_allocations pa JOIN payments p ON p.id = pa.payment_id JOIN debts d ON d.id = pa.debt_id WHERE d.customer_id = ? AND p.status = 'valid'), 0) AS total_paid_cents, \
            COALESCE((SELECT SUM(d.current_balance_cents) FROM debts d WHERE d.customer_id = ? AND d.status <> 'cancelled'), 0) AS outstanding_cents, \
            COALESCE((SELECT COUNT(*) FROM debts d WHERE d.customer_id = ? AND d.status = 'active' AND d.current_balance_cents > 0), 0) AS active_debt_count, \
            COALESCE((SELECT COUNT(*) FROM debts d WHERE d.customer_id = ? AND d.status = 'paid'), 0) AS paid_debt_count, \
            COALESCE((SELECT COUNT(*) FROM debts d WHERE d.customer_id = ? AND d.status = 'active' AND d.current_balance_cents > 0 AND d.due_date IS NOT NULL AND d.due_date < ?), 0) AS overdue_debt_count",
    )
    .bind(customer_id)
    .bind(customer_id)
    .bind(customer_id)
    .bind(customer_id)
    .bind(customer_id)
    .bind(customer_id)
    .bind(business_date)
    .fetch_one(db.pool())
    .await?;

    Ok(CustomerSummary {
        total_debt_cents: row.try_get("total_debt_cents")?,
        total_paid_cents: row.try_get("total_paid_cents")?,
        outstanding_cents: row.try_get("outstanding_cents")?,
        active_debt_count: row.try_get("active_debt_count")?,
        paid_debt_count: row.try_get("paid_debt_count")?,
        overdue_debt_count: row.try_get("overdue_debt_count")?,
    })
}

async fn load_guarantors(db: &Database, customer_id: &str) -> AppResult<Vec<ContactRef>> {
    let rows = sqlx::query(
        "SELECT DISTINCT g.id, g.name, g.phone, g.status \
         FROM guarantors g \
         JOIN debt_guarantors dg ON dg.guarantor_id = g.id \
         JOIN debts d ON d.id = dg.debt_id \
         WHERE d.customer_id = ? \
         ORDER BY g.name COLLATE NOCASE",
    )
    .bind(customer_id)
    .fetch_all(db.pool())
    .await?;

    rows.iter()
        .map(|row| {
            Ok(ContactRef {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                phone: row.try_get("phone")?,
                status: row.try_get("status")?,
            })
        })
        .collect::<AppResult<Vec<_>>>()
}

fn map_customer(row: &SqliteRow) -> AppResult<Customer> {
    Ok(Customer {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        phone: row.try_get("phone")?,
        address: row.try_get("address")?,
        notes: row.try_get("notes")?,
        status: row.try_get("status")?,
        archived_at: row.try_get("archived_at")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        outstanding_cents: row.try_get("outstanding_cents")?,
        active_debt_count: row.try_get("active_debt_count")?,
        overdue_debt_count: row.try_get("overdue_debt_count")?,
    })
}

fn normalize_status(status: Option<&str>) -> AppResult<&'static str> {
    let status = status.unwrap_or("active").trim();
    match status {
        "active" => Ok("active"),
        "archived" => Ok("archived"),
        "all" => Ok("all"),
        _ => Err(AppError::Validation(
            "Unknown customer status filter.".to_string(),
        )),
    }
}
