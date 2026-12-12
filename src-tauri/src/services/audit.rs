use serde_json::Value;
use sqlx::SqliteConnection;

use crate::error::{AppError, AppResult};
use crate::services::crypto;

pub const ADMINISTRATOR_ENTITY_TYPE: &str = "administrator";
pub const ADMINISTRATOR_ENTITY_ID: &str = "1";

pub async fn insert(
    connection: &mut SqliteConnection,
    action: &str,
    administrator: &str,
    details: Option<Value>,
) -> AppResult<()> {
    insert_for_entity(
        connection,
        action,
        ADMINISTRATOR_ENTITY_TYPE,
        ADMINISTRATOR_ENTITY_ID,
        administrator,
        details,
    )
    .await
}

pub async fn insert_for_entity(
    connection: &mut SqliteConnection,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    administrator: &str,
    details: Option<Value>,
) -> AppResult<()> {
    insert_for_entity_returning_id(
        connection,
        action,
        entity_type,
        entity_id,
        administrator,
        details,
    )
    .await?;
    Ok(())
}

pub async fn insert_for_entity_returning_id(
    connection: &mut SqliteConnection,
    action: &str,
    entity_type: &str,
    entity_id: &str,
    administrator: &str,
    details: Option<Value>,
) -> AppResult<String> {
    let details_json = match details {
        Some(value) => serde_json::to_string(&value).map_err(|error| {
            AppError::Internal(format!("Unable to serialize audit details: {error}"))
        })?,
        None => "{}".to_string(),
    };

    let id = crypto::new_uuid()?;
    sqlx::query(
        "INSERT INTO activity_logs (id, action, entity_type, entity_id, administrator, details_json, business_date, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(action)
    .bind(entity_type)
    .bind(entity_id)
    .bind(administrator)
    .bind(details_json)
    .bind(crypto::business_date())
    .bind(crypto::now_iso())
    .execute(&mut *connection)
    .await?;

    Ok(id)
}
