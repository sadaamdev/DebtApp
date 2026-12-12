use serde::Serialize;
use serde_json::json;
use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::auth::{self, SecurityState};
use crate::services::contacts::{self, ContactInput};
use crate::services::{audit, crypto};

const GUARANTOR_ENTITY_TYPE: &str = "guarantor";

const GUARANTOR_SELECT: &str = "SELECT g.id, g.name, g.phone, g.address, g.notes, g.status, g.archived_at, g.created_at, g.updated_at, \
    COALESCE((SELECT COUNT(*) FROM debt_guarantors dg WHERE dg.guarantor_id = g.id), 0) AS linked_debt_count, \
    COALESCE((SELECT COUNT(DISTINCT d.customer_id) FROM debt_guarantors dg JOIN debts d ON d.id = dg.debt_id WHERE dg.guarantor_id = g.id), 0) AS linked_customer_count \
    FROM guarantors g";

const GUARANTOR_LIST: &str = "SELECT g.id, g.name, g.phone, g.address, g.notes, g.status, g.archived_at, g.created_at, g.updated_at, \
    COALESCE((SELECT COUNT(*) FROM debt_guarantors dg WHERE dg.guarantor_id = g.id), 0) AS linked_debt_count, \
    COALESCE((SELECT COUNT(DISTINCT d.customer_id) FROM debt_guarantors dg JOIN debts d ON d.id = dg.debt_id WHERE dg.guarantor_id = g.id), 0) AS linked_customer_count \
    FROM guarantors g \
    WHERE (? = 'all' OR g.status = ?) \
      AND (? = '' OR instr(lower(g.name), lower(?)) > 0 OR (? <> '' AND instr(COALESCE(g.phone_normalized, ''), ?) > 0)) \
    ORDER BY CASE g.status WHEN 'active' THEN 0 ELSE 1 END, g.name COLLATE NOCASE, g.created_at";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Guarantor {
    pub id: String,
    pub name: String,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub notes: Option<String>,
    pub status: String,
    pub archived_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub linked_debt_count: i64,
    pub linked_customer_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuarantorDebt {
    pub debt_id: String,
    pub customer_id: String,
    pub customer_name: String,
    pub description: Option<String>,
    pub original_amount_cents: i64,
    pub current_balance_cents: i64,
    pub debt_date: String,
    pub due_date: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuarantorProfile {
    pub guarantor: Guarantor,
    pub debts: Vec<GuarantorDebt>,
}

pub async fn list(
    db: &Database,
    state: &SecurityState,
    search: Option<String>,
    status: Option<String>,
) -> AppResult<Vec<Guarantor>> {
    auth::require_session(db, state).await?;
    let status = normalize_status(status.as_deref())?;
    let search = search.unwrap_or_default();
    let search = search.trim().to_string();
    let digits = contacts::phone_digits(&search);

    let rows = sqlx::query(GUARANTOR_LIST)
        .bind(status)
        .bind(status)
        .bind(&search)
        .bind(&search)
        .bind(&digits)
        .bind(&digits)
        .fetch_all(db.pool())
        .await?;

    rows.iter().map(map_guarantor).collect()
}

pub async fn get(
    db: &Database,
    state: &SecurityState,
    guarantor_id: &str,
) -> AppResult<GuarantorProfile> {
    auth::require_session(db, state).await?;
    let guarantor = load_guarantor(db, guarantor_id)
        .await?
        .ok_or_else(|| AppError::NotFound("Guarantor not found.".to_string()))?;
    let debts = load_debts(db, guarantor_id).await?;

    Ok(GuarantorProfile { guarantor, debts })
}

pub async fn create(
    db: &Database,
    state: &SecurityState,
    input: ContactInput,
) -> AppResult<Guarantor> {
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
                "INSERT INTO guarantors (id, name, phone, phone_normalized, address, notes, status, archived_at, created_at, updated_at) \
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
                "guarantor_created",
                GUARANTOR_ENTITY_TYPE,
                &audit_id,
                &actor,
                Some(json!({ "name": audit_name, "phone": audit_phone })),
            )
            .await
        })
    })
    .await?;

    load_guarantor(db, &id)
        .await?
        .ok_or_else(|| AppError::Internal("The guarantor could not be reloaded.".to_string()))
}

pub async fn update(
    db: &Database,
    state: &SecurityState,
    guarantor_id: &str,
    input: ContactInput,
) -> AppResult<Guarantor> {
    let actor = auth::require_session(db, state).await?;
    let contact = contacts::clean_contact(input)?;
    let now = crypto::now_iso();

    let id = guarantor_id.to_string();
    let update_id = id.clone();
    let audit_id = id.clone();
    let audit_name = contact.name.clone();
    let audit_phone = contact.phone.clone();

    db.write_session(move |connection| {
        Box::pin(async move {
            let result = sqlx::query(
                "UPDATE guarantors SET name = ?, phone = ?, phone_normalized = ?, address = ?, notes = ?, updated_at = ? WHERE id = ?",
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
                return Err(AppError::NotFound("Guarantor not found.".to_string()));
            }

            audit::insert_for_entity(
                &mut *connection,
                "guarantor_updated",
                GUARANTOR_ENTITY_TYPE,
                &audit_id,
                &actor,
                Some(json!({ "name": audit_name, "phone": audit_phone })),
            )
            .await
        })
    })
    .await?;

    load_guarantor(db, &id)
        .await?
        .ok_or_else(|| AppError::Internal("The guarantor could not be reloaded.".to_string()))
}

pub async fn archive(
    db: &Database,
    state: &SecurityState,
    guarantor_id: &str,
) -> AppResult<Guarantor> {
    let actor = auth::require_session(db, state).await?;
    let id = guarantor_id.to_string();
    let now = crypto::now_iso();

    db.write_session(move |connection| {
        Box::pin(async move {
            let row = sqlx::query("SELECT name, status FROM guarantors WHERE id = ?")
                .bind(&id)
                .fetch_optional(&mut *connection)
                .await?
                .ok_or_else(|| AppError::NotFound("Guarantor not found.".to_string()))?;
            let name: String = row.try_get("name")?;
            let status: String = row.try_get("status")?;

            if status == "archived" {
                return Err(AppError::Conflict(
                    "This guarantor is already archived.".to_string(),
                ));
            }

            sqlx::query(
                "UPDATE guarantors SET status = 'archived', archived_at = ?, updated_at = ? WHERE id = ?",
            )
            .bind(&now)
            .bind(&now)
            .bind(&id)
            .execute(&mut *connection)
            .await?;

            audit::insert_for_entity(
                &mut *connection,
                "guarantor_archived",
                GUARANTOR_ENTITY_TYPE,
                &id,
                &actor,
                Some(json!({ "name": name })),
            )
            .await
        })
    })
    .await?;

    load_guarantor(db, guarantor_id)
        .await?
        .ok_or_else(|| AppError::Internal("The guarantor could not be reloaded.".to_string()))
}

pub async fn restore(
    db: &Database,
    state: &SecurityState,
    guarantor_id: &str,
) -> AppResult<Guarantor> {
    let actor = auth::require_session(db, state).await?;
    let id = guarantor_id.to_string();
    let now = crypto::now_iso();

    db.write_session(move |connection| {
        Box::pin(async move {
            let row = sqlx::query("SELECT name, status FROM guarantors WHERE id = ?")
                .bind(&id)
                .fetch_optional(&mut *connection)
                .await?
                .ok_or_else(|| AppError::NotFound("Guarantor not found.".to_string()))?;
            let name: String = row.try_get("name")?;
            let status: String = row.try_get("status")?;

            if status == "active" {
                return Err(AppError::Conflict(
                    "This guarantor is already active.".to_string(),
                ));
            }

            sqlx::query(
                "UPDATE guarantors SET status = 'active', archived_at = NULL, updated_at = ? WHERE id = ?",
            )
            .bind(&now)
            .bind(&id)
            .execute(&mut *connection)
            .await?;

            audit::insert_for_entity(
                &mut *connection,
                "guarantor_restored",
                GUARANTOR_ENTITY_TYPE,
                &id,
                &actor,
                Some(json!({ "name": name })),
            )
            .await
        })
    })
    .await?;

    load_guarantor(db, guarantor_id)
        .await?
        .ok_or_else(|| AppError::Internal("The guarantor could not be reloaded.".to_string()))
}

async fn load_guarantor(db: &Database, guarantor_id: &str) -> AppResult<Option<Guarantor>> {
    let query = format!("{GUARANTOR_SELECT} WHERE g.id = ?");
    let row = sqlx::query(&query)
        .bind(guarantor_id)
        .fetch_optional(db.pool())
        .await?;

    row.as_ref().map(map_guarantor).transpose()
}

async fn load_debts(db: &Database, guarantor_id: &str) -> AppResult<Vec<GuarantorDebt>> {
    let rows = sqlx::query(
        "SELECT d.id AS debt_id, d.customer_id, c.name AS customer_name, d.description, d.original_amount_cents, d.current_balance_cents, d.debt_date, d.due_date, d.status \
         FROM debts d \
         JOIN debt_guarantors dg ON dg.debt_id = d.id \
         JOIN customers c ON c.id = d.customer_id \
         WHERE dg.guarantor_id = ? \
         ORDER BY d.debt_date DESC, d.created_at DESC",
    )
    .bind(guarantor_id)
    .fetch_all(db.pool())
    .await?;

    rows.iter()
        .map(|row| {
            Ok(GuarantorDebt {
                debt_id: row.try_get("debt_id")?,
                customer_id: row.try_get("customer_id")?,
                customer_name: row.try_get("customer_name")?,
                description: row.try_get("description")?,
                original_amount_cents: row.try_get("original_amount_cents")?,
                current_balance_cents: row.try_get("current_balance_cents")?,
                debt_date: row.try_get("debt_date")?,
                due_date: row.try_get("due_date")?,
                status: row.try_get("status")?,
            })
        })
        .collect::<AppResult<Vec<_>>>()
}

fn map_guarantor(row: &SqliteRow) -> AppResult<Guarantor> {
    Ok(Guarantor {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        phone: row.try_get("phone")?,
        address: row.try_get("address")?,
        notes: row.try_get("notes")?,
        status: row.try_get("status")?,
        archived_at: row.try_get("archived_at")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        linked_debt_count: row.try_get("linked_debt_count")?,
        linked_customer_count: row.try_get("linked_customer_count")?,
    })
}

fn normalize_status(status: Option<&str>) -> AppResult<&'static str> {
    let status = status.unwrap_or("active").trim();
    match status {
        "active" => Ok("active"),
        "archived" => Ok("archived"),
        "all" => Ok("all"),
        _ => Err(AppError::Validation(
            "Unknown guarantor status filter.".to_string(),
        )),
    }
}
