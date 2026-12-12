use tauri::State;

use crate::db::Database;
use crate::error::AppResult;
use crate::services::auth::{self, AuthStatus, RecoveryIssued, SecurityState};

#[tauri::command]
pub async fn auth_status(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
) -> AppResult<AuthStatus> {
    auth::status(db.inner(), security.inner()).await
}

#[tauri::command]
pub async fn auth_activity(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
) -> AppResult<AuthStatus> {
    auth::activity(db.inner(), security.inner()).await
}

#[tauri::command]
pub async fn auth_setup(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    password: String,
    display_name: Option<String>,
) -> AppResult<RecoveryIssued> {
    auth::setup(
        db.inner(),
        security.inner(),
        password,
        display_name.unwrap_or_default(),
    )
    .await
}

#[tauri::command]
pub async fn auth_unlock(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    password: String,
) -> AppResult<AuthStatus> {
    auth::unlock(db.inner(), security.inner(), password).await
}

#[tauri::command]
pub async fn auth_lock(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
) -> AppResult<AuthStatus> {
    auth::lock(db.inner(), security.inner()).await
}

#[tauri::command]
pub async fn auth_change_password(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    current_password: String,
    new_password: String,
) -> AppResult<AuthStatus> {
    auth::change_password(db.inner(), security.inner(), current_password, new_password).await
}

#[tauri::command]
pub async fn auth_reset_with_recovery(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    recovery_code: String,
    new_password: String,
) -> AppResult<RecoveryIssued> {
    auth::reset_with_recovery(db.inner(), security.inner(), recovery_code, new_password).await
}

#[tauri::command]
pub async fn auth_change_display_name(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    display_name: String,
) -> AppResult<AuthStatus> {
    auth::change_display_name(db.inner(), security.inner(), display_name).await
}
