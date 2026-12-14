use std::path::Path;

use serde::Serialize;
use sqlx::Row;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::auth::{self, SecurityState};
use crate::services::crypto;

const NO_RECEIPT_MESSAGE: &str = "This payment has no receipt.";
const VALID_FORMATS: [&str; 2] = ["a4", "thermal_80mm"];
const MIN_PDF_BYTES: usize = 8;
const MAX_PDF_BYTES: usize = 10 * 1024 * 1024;
const PDF_MAGIC: &[u8] = b"%PDF-";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptCompany {
    pub name: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub logo_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptCustomer {
    pub name: String,
    pub phone: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptAllocation {
    pub debt_id: String,
    pub description: Option<String>,
    pub debt_date: String,
    pub amount_cents: i64,
    pub previous_balance_cents: i64,
    pub new_balance_cents: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptReversal {
    pub reversed_on: String,
    pub reason: String,
    pub administrator: String,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptPrint {
    pub id: String,
    pub format: String,
    pub is_copy: bool,
    pub printed_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub payment_id: String,
    pub receipt_number: String,
    pub payment_date: String,
    pub amount_cents: i64,
    pub method: String,
    pub reference: Option<String>,
    pub notes: Option<String>,
    pub status: String,
    pub company: ReceiptCompany,
    pub customer: ReceiptCustomer,
    pub administrator: String,
    pub total_balance_after_cents: Option<i64>,
    pub allocations: Vec<ReceiptAllocation>,
    pub reversal: Option<ReceiptReversal>,
    pub prints: Vec<ReceiptPrint>,
    pub next_print_is_copy: bool,
    pub legacy: bool,
}

pub async fn get(db: &Database, state: &SecurityState, payment_id: &str) -> AppResult<Receipt> {
    auth::require_session(db, state).await?;

    let mut transaction = db.pool().begin().await?;
    let row = sqlx::query(
        "SELECT p.id, p.receipt_number, p.payment_date, p.amount_cents, p.method, \
         p.reference, p.notes, p.status, \
         rs.company_name, rs.company_address, rs.company_phone, \
         rs.customer_name, rs.customer_phone, rs.administrator, \
         rs.total_balance_after_cents, rs.backfilled, \
         cl.mime_type AS logo_mime_type, cl.bytes AS logo_bytes \
         FROM payments p \
         JOIN receipt_snapshots rs ON rs.payment_id = p.id \
         LEFT JOIN company_logos cl ON cl.id = rs.company_logo_id \
         WHERE p.id = ?",
    )
    .bind(payment_id)
    .fetch_optional(&mut *transaction)
    .await?
    .ok_or_else(no_receipt)?;

    let receipt_number: Option<String> = row.try_get("receipt_number")?;
    let receipt_number = receipt_number.ok_or_else(no_receipt)?;
    let logo_data_url = match (
        row.try_get::<Option<String>, _>("logo_mime_type")?,
        row.try_get::<Option<Vec<u8>>, _>("logo_bytes")?,
    ) {
        (Some(mime_type), Some(bytes)) => Some(format!(
            "data:{mime_type};base64,{}",
            crypto::base64_encode(&bytes)
        )),
        _ => None,
    };

    let allocations = sqlx::query(
        "SELECT debt_id, description, debt_date, amount_cents, \
         previous_balance_cents, new_balance_cents \
         FROM receipt_snapshot_allocations WHERE payment_id = ? ORDER BY sequence",
    )
    .bind(payment_id)
    .fetch_all(&mut *transaction)
    .await?
    .iter()
    .map(|row| -> AppResult<ReceiptAllocation> {
        Ok(ReceiptAllocation {
            debt_id: row.try_get("debt_id")?,
            description: row.try_get("description")?,
            debt_date: row.try_get("debt_date")?,
            amount_cents: row.try_get("amount_cents")?,
            previous_balance_cents: row.try_get("previous_balance_cents")?,
            new_balance_cents: row.try_get("new_balance_cents")?,
        })
    })
    .collect::<AppResult<Vec<_>>>()?;

    let reversal = sqlx::query(
        "SELECT reversed_business_date, reason, administrator, created_at \
         FROM payment_reversals WHERE payment_id = ?",
    )
    .bind(payment_id)
    .fetch_optional(&mut *transaction)
    .await?
    .map(|row| -> AppResult<ReceiptReversal> {
        Ok(ReceiptReversal {
            reversed_on: row.try_get("reversed_business_date")?,
            reason: row.try_get("reason")?,
            administrator: row.try_get("administrator")?,
            recorded_at: row.try_get("created_at")?,
        })
    })
    .transpose()?;

    let prints = sqlx::query(
        "SELECT id, format, is_copy, printed_at FROM receipt_prints \
         WHERE payment_id = ? ORDER BY printed_at, id",
    )
    .bind(payment_id)
    .fetch_all(&mut *transaction)
    .await?
    .iter()
    .map(|row| -> AppResult<ReceiptPrint> {
        Ok(ReceiptPrint {
            id: row.try_get("id")?,
            format: row.try_get("format")?,
            is_copy: row.try_get::<i64, _>("is_copy")? != 0,
            printed_at: row.try_get("printed_at")?,
        })
    })
    .collect::<AppResult<Vec<_>>>()?;

    transaction.commit().await?;

    let next_print_is_copy = !prints.is_empty();
    Ok(Receipt {
        payment_id: row.try_get("id")?,
        receipt_number,
        payment_date: row.try_get("payment_date")?,
        amount_cents: row.try_get("amount_cents")?,
        method: row.try_get("method")?,
        reference: row.try_get("reference")?,
        notes: row.try_get("notes")?,
        status: row.try_get("status")?,
        company: ReceiptCompany {
            name: row.try_get("company_name")?,
            address: row.try_get("company_address")?,
            phone: row.try_get("company_phone")?,
            logo_data_url,
        },
        customer: ReceiptCustomer {
            name: row.try_get("customer_name")?,
            phone: row.try_get("customer_phone")?,
        },
        administrator: row.try_get("administrator")?,
        total_balance_after_cents: row.try_get("total_balance_after_cents")?,
        allocations,
        reversal,
        prints,
        next_print_is_copy,
        legacy: row.try_get::<i64, _>("backfilled")? != 0,
    })
}

fn no_receipt() -> AppError {
    AppError::NotFound(NO_RECEIPT_MESSAGE.to_string())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintOutcome {
    pub print: ReceiptPrint,
    pub file_path: String,
}

#[allow(clippy::too_many_arguments)]
pub async fn record_print(
    db: &Database,
    state: &SecurityState,
    receipts_dir: &Path,
    payment_id: &str,
    format: &str,
    expected_copy: bool,
    expected_reversed: bool,
    pdf: &[u8],
) -> AppResult<PrintOutcome> {
    auth::require_session(db, state).await?;
    if !VALID_FORMATS.contains(&format) {
        return Err(AppError::Validation(
            "Choose a valid receipt format.".to_string(),
        ));
    }
    if pdf.len() < MIN_PDF_BYTES || pdf.len() > MAX_PDF_BYTES || !pdf.starts_with(PDF_MAGIC) {
        return Err(AppError::Validation(
            "The receipt PDF is invalid.".to_string(),
        ));
    }

    let payment_id = payment_id.trim().to_string();
    let row = sqlx::query(
        "SELECT p.status, p.receipt_number, rs.company_name \
         FROM payments p JOIN receipt_snapshots rs ON rs.payment_id = p.id \
         WHERE p.id = ?",
    )
    .bind(&payment_id)
    .fetch_optional(db.pool())
    .await?
    .ok_or_else(no_receipt)?;
    let status: String = row.try_get("status")?;
    let receipt_number: Option<String> = row.try_get("receipt_number")?;
    let receipt_number = receipt_number.ok_or_else(no_receipt)?;
    let company_name: String = row.try_get("company_name")?;
    if (status == "reversed") != expected_reversed {
        return Err(AppError::Conflict(
            "The payment status changed. Reload and try again.".to_string(),
        ));
    }
    if company_name.trim().is_empty() {
        return Err(AppError::Validation(
            "Complete the company profile in Settings before printing receipts.".to_string(),
        ));
    }

    let print_id = crypto::new_uuid()?;
    let file_name = format!(
        "{}-{}-{}.pdf",
        sanitize_file_component(&receipt_number),
        format,
        print_id
    );
    std::fs::create_dir_all(receipts_dir).map_err(pdf_io_error)?;
    let file_path = receipts_dir.join(&file_name);
    let temp_path = receipts_dir.join(format!(".{file_name}.tmp"));
    std::fs::write(&temp_path, pdf).map_err(pdf_io_error)?;
    std::fs::rename(&temp_path, &file_path).map_err(|error| {
        let _ = std::fs::remove_file(&temp_path);
        pdf_io_error(error)
    })?;

    let print_id_for_insert = print_id.clone();
    let payment_id_for_tx = payment_id.clone();
    let format_for_insert = format.to_string();
    let file_name_for_insert = file_name;
    let printed_at = crypto::now_iso();
    let result = db
        .write_session(move |connection| {
            Box::pin(async move {
                let row = sqlx::query(
                    "SELECT p.status, rs.company_name \
                     FROM payments p JOIN receipt_snapshots rs ON rs.payment_id = p.id \
                     WHERE p.id = ?",
                )
                .bind(&payment_id_for_tx)
                .fetch_optional(&mut *connection)
                .await?
                .ok_or_else(no_receipt)?;
                let status: String = row.try_get("status")?;
                let company_name: String = row.try_get("company_name")?;
                if (status == "reversed") != expected_reversed {
                    return Err(AppError::Conflict(
                        "The payment status changed. Reload and try again.".to_string(),
                    ));
                }
                if company_name.trim().is_empty() {
                    return Err(AppError::Validation(
                        "Complete the company profile in Settings before printing receipts."
                            .to_string(),
                    ));
                }

                let original_exists: i64 = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM receipt_prints \
                     WHERE payment_id = ? AND is_copy = 0)",
                )
                .bind(&payment_id_for_tx)
                .fetch_one(&mut *connection)
                .await?;
                let is_copy = original_exists != 0;
                if is_copy != expected_copy {
                    return Err(AppError::Conflict(
                        "The receipt print state changed. Reload and try again.".to_string(),
                    ));
                }

                sqlx::query(
                    "INSERT INTO receipt_prints (id, payment_id, format, is_copy, file_name, printed_at) \
                     VALUES (?, ?, ?, ?, ?, ?)",
                )
                .bind(&print_id_for_insert)
                .bind(&payment_id_for_tx)
                .bind(&format_for_insert)
                .bind(if is_copy { 1i64 } else { 0i64 })
                .bind(&file_name_for_insert)
                .bind(&printed_at)
                .execute(&mut *connection)
                .await?;

                Ok(ReceiptPrint {
                    id: print_id_for_insert,
                    format: format_for_insert,
                    is_copy,
                    printed_at,
                })
            })
        })
        .await;

    match result {
        Ok(print) => Ok(PrintOutcome {
            print,
            file_path: file_path.to_string_lossy().to_string(),
        }),
        Err(error) => {
            let _ = std::fs::remove_file(&file_path);
            Err(error)
        }
    }
}

fn sanitize_file_component(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '-'
            }
        })
        .collect()
}

fn pdf_io_error(error: std::io::Error) -> AppError {
    AppError::Internal(format!("Unable to save the receipt PDF: {error}"))
}
