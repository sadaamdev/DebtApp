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
