use tauri::State;

use crate::db::Database;
use crate::error::AppResult;
use crate::services::auth::SecurityState;
use crate::services::receipts::{self, Receipt};

#[tauri::command]
pub async fn receipt_get(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    payment_id: String,
) -> AppResult<Receipt> {
    receipts::get(db.inner(), security.inner(), &payment_id).await
}
