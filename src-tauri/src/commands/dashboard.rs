use tauri::State;

use crate::db::Database;
use crate::error::AppResult;
use crate::services::auth::SecurityState;
use crate::services::dashboard::{self, DashboardSummary};

#[tauri::command]
pub async fn dashboard_summary(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
) -> AppResult<DashboardSummary> {
    dashboard::summary(db.inner(), security.inner()).await
}
