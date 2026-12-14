use serde::Serialize;
use tauri::State;
use tauri_plugin_opener::OpenerExt;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::auth::SecurityState;
use crate::services::crypto;
use crate::services::receipts::{self, Receipt, ReceiptPrint};
use crate::settings::AppPaths;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptPrintResult {
    pub print: ReceiptPrint,
    pub file_path: String,
    pub opened: bool,
}

#[tauri::command]
pub async fn receipt_get(
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    payment_id: String,
) -> AppResult<Receipt> {
    receipts::get(db.inner(), security.inner(), &payment_id).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn receipt_print(
    app: tauri::AppHandle,
    db: State<'_, Database>,
    security: State<'_, SecurityState>,
    paths: State<'_, AppPaths>,
    payment_id: String,
    format: String,
    expected_copy: bool,
    expected_reversed: bool,
    pdf_base64: String,
) -> AppResult<ReceiptPrintResult> {
    let pdf = crypto::base64_decode(&pdf_base64)
        .map_err(|_| AppError::Validation("The receipt PDF is invalid.".to_string()))?;
    let outcome = receipts::record_print(
        db.inner(),
        security.inner(),
        std::path::Path::new(&paths.receipts_dir),
        &payment_id,
        &format,
        expected_copy,
        expected_reversed,
        &pdf,
    )
    .await?;

    let opened = match app
        .opener()
        .open_path(outcome.file_path.clone(), None::<&str>)
    {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(error = %error, path = %outcome.file_path, "unable to open receipt pdf");
            false
        }
    };

    Ok(ReceiptPrintResult {
        print: outcome.print,
        file_path: outcome.file_path,
        opened,
    })
}
