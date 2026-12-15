use tauri::State;

use crate::db::Database;
use crate::error::AppResult;
use crate::services::auth::SecurityState;
use crate::services::imports::{
    self, CommitRequest, ImportBatchDetail, ImportBatchSummary, ImportInspection, ImportPreview,
    PreviewRequest,
};

#[tauri::command]
pub async fn import_inspect(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    path: String,
    sheet: Option<String>,
) -> AppResult<ImportInspection> {
    imports::inspect(db.inner(), security.inner(), &path, sheet.as_deref()).await
}

#[tauri::command]
pub async fn import_preview(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    request: PreviewRequest,
) -> AppResult<ImportPreview> {
    imports::preview(db.inner(), security.inner(), &request).await
}

#[tauri::command]
pub async fn import_commit(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    request: CommitRequest,
) -> AppResult<ImportBatchDetail> {
    imports::commit(db.inner(), security.inner(), &request).await
}

#[tauri::command]
pub async fn import_list(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
) -> AppResult<Vec<ImportBatchSummary>> {
    imports::list(db.inner(), security.inner()).await
}

#[tauri::command]
pub async fn import_get(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    batch_id: String,
) -> AppResult<ImportBatchDetail> {
    imports::get(db.inner(), security.inner(), &batch_id).await
}

#[tauri::command]
pub async fn import_save_error_report(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    path: String,
    request: PreviewRequest,
    preview_fingerprint: String,
) -> AppResult<()> {
    imports::save_error_report(
        db.inner(),
        security.inner(),
        &path,
        &request,
        &preview_fingerprint,
    )
    .await
}
