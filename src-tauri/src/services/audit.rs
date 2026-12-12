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
    let details_json = match details {
        Some(value) => serde_json::to_string(&value).map_err(|error| {
            AppError::Internal(format!("Unable to serialize audit details: {error}"))
        })?,
        None => "{}".to_string(),
    };

    sqlx::query(
        "INSERT INTO activity_logs (id, action, entity_type, entity_id, administrator, details_json, business_date, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(crypto::new_uuid()?)
    .bind(action)
    .bind(ADMINISTRATOR_ENTITY_TYPE)
    .bind(ADMINISTRATOR_ENTITY_ID)
    .bind(administrator)
    .bind(details_json)
    .bind(crypto::business_date())
    .bind(crypto::now_iso())
    .execute(&mut *connection)
    .await?;

    Ok(())
}
