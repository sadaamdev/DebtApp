use tauri::State;

use crate::db::Database;
use crate::error::AppResult;
use crate::services::auth::SecurityState;
use crate::services::contacts::ContactInput;
use crate::services::guarantors::{self, Guarantor, GuarantorProfile};

#[tauri::command]
pub async fn guarantors_list(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    search: Option<String>,
    status: Option<String>,
) -> AppResult<Vec<Guarantor>> {
    guarantors::list(db.inner(), security.inner(), search, status).await
}

#[tauri::command]
pub async fn guarantor_get(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    guarantor_id: String,
) -> AppResult<GuarantorProfile> {
    guarantors::get(db.inner(), security.inner(), &guarantor_id).await
}

#[tauri::command]
pub async fn guarantor_create(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    name: String,
    phone: Option<String>,
    address: Option<String>,
    notes: Option<String>,
) -> AppResult<Guarantor> {
    guarantors::create(
        db.inner(),
        security.inner(),
        ContactInput {
            name,
            phone,
            address,
            notes,
        },
    )
    .await
}

#[tauri::command]
pub async fn guarantor_update(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    guarantor_id: String,
    name: String,
    phone: Option<String>,
    address: Option<String>,
    notes: Option<String>,
) -> AppResult<Guarantor> {
    guarantors::update(
        db.inner(),
        security.inner(),
        &guarantor_id,
        ContactInput {
            name,
            phone,
            address,
            notes,
        },
    )
    .await
}

#[tauri::command]
pub async fn guarantor_archive(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    guarantor_id: String,
) -> AppResult<Guarantor> {
    guarantors::archive(db.inner(), security.inner(), &guarantor_id).await
}

#[tauri::command]
pub async fn guarantor_restore(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    guarantor_id: String,
) -> AppResult<Guarantor> {
    guarantors::restore(db.inner(), security.inner(), &guarantor_id).await
}
