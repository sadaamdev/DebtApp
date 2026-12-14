use tauri::State;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::auth::SecurityState;
use crate::services::company::{self, CompanySettings};
use crate::services::crypto;

#[tauri::command]
pub async fn company_get(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
) -> AppResult<CompanySettings> {
    company::get(db.inner(), security.inner()).await
}

#[tauri::command]
pub async fn company_update(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    name: String,
    address: Option<String>,
    phone: Option<String>,
) -> AppResult<CompanySettings> {
    company::update(db.inner(), security.inner(), name, address, phone).await
}

#[tauri::command]
pub async fn company_set_logo(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    data_base64: String,
) -> AppResult<CompanySettings> {
    let bytes = crypto::base64_decode(&data_base64)
        .map_err(|_| AppError::Validation("The logo data is invalid.".to_string()))?;
    company::set_logo(db.inner(), security.inner(), &bytes).await
}

#[tauri::command]
pub async fn company_remove_logo(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
) -> AppResult<CompanySettings> {
    company::remove_logo(db.inner(), security.inner()).await
}
