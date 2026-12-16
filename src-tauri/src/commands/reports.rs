use tauri::State;

use crate::db::Database;
use crate::error::AppResult;
use crate::services::auth::SecurityState;
use crate::services::reports::{self, ReportData, ReportRequest};

#[tauri::command]
pub async fn report_get(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    request: ReportRequest,
) -> AppResult<ReportData> {
    reports::get(db.inner(), security.inner(), &request).await
}

#[tauri::command]
pub async fn report_export_csv(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    request: ReportRequest,
    path: String,
) -> AppResult<usize> {
    reports::export_csv(db.inner(), security.inner(), &request, &path).await
}

#[tauri::command]
pub async fn report_export_excel(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    request: ReportRequest,
    path: String,
) -> AppResult<usize> {
    reports::export_excel(db.inner(), security.inner(), &request, &path).await
}

#[tauri::command]
pub async fn report_save_pdf(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    path: String,
    pdf_base64: String,
) -> AppResult<String> {
    reports::save_pdf(db.inner(), security.inner(), &path, &pdf_base64).await
}
