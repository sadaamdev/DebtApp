pub(crate) mod commit;
pub(crate) mod file;
pub(crate) mod validate;

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Row, SqlitePool};

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::{audit, auth};

use self::file::ParsedFile;
use self::validate::{
    CustomerIndex, build_records, format_cents, normalize_text, preview_record, validate_mapping,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportMethod {
    OpeningBalance,
    KnownHistory,
}

impl ImportMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpeningBalance => "opening_balance",
            Self::KnownHistory => "known_history",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DateFormat {
    Iso,
    Dmy,
    Mdy,
}

impl DateFormat {
    fn as_str(self) -> &'static str {
        match self {
            Self::Iso => "iso",
            Self::Dmy => "dmy",
            Self::Mdy => "mdy",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ColumnMapping {
    pub name: Option<usize>,
    pub phone: Option<usize>,
    pub guarantor: Option<usize>,
    pub description: Option<usize>,
    pub notes: Option<usize>,
    pub opening_amount: Option<usize>,
    pub opening_date: Option<usize>,
    pub original_amount: Option<usize>,
    pub debt_date: Option<usize>,
    pub debt_key: Option<usize>,
    pub payment_amount: Option<usize>,
    pub payment_date: Option<usize>,
    pub payment_method: Option<usize>,
    pub payment_reference: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRequest {
    pub path: String,
    pub sheet: Option<String>,
    pub method: ImportMethod,
    pub mapping: ColumnMapping,
    pub date_format: DateFormat,
    pub opening_balance_date: Option<String>,
    pub default_payment_method: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerChoice {
    pub row_number: u32,
    pub customer_id: Option<String>,
    pub link_to_row: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitRequest {
    #[serde(flatten)]
    pub preview: PreviewRequest,
    pub preview_sha256: String,
    pub preview_fingerprint: String,
    pub customer_choices: Vec<CustomerChoice>,
    pub acknowledged_warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportFileInfo {
    pub name: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub format: String,
    pub sheet: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetInfo {
    pub name: String,
    pub row_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportInspection {
    pub file: ImportFileInfo,
    pub sheets: Vec<SheetInfo>,
    pub sheet: Option<String>,
    pub headers: Vec<String>,
    pub sample_rows: Vec<Vec<String>>,
    pub row_count: usize,
    pub file_already_imported: Option<ImportBatchSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerCandidate {
    pub id: String,
    pub name: String,
    pub phone: Option<String>,
    pub status: String,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerMatch {
    pub suggested_customer_id: Option<String>,
    pub candidates: Vec<CustomerCandidate>,
    pub ambiguous: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewPayment {
    pub row_number: u32,
    pub payment_date: String,
    pub amount_cents: i64,
    pub method: String,
    pub reference: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRecord {
    pub row_number: u32,
    pub row_numbers: Vec<u32>,
    pub name: String,
    pub phone: Option<String>,
    pub guarantor: Option<String>,
    pub description: Option<String>,
    pub notes: Option<String>,
    pub original_amount_cents: i64,
    pub debt_date: String,
    pub outstanding_cents: i64,
    pub payments: Vec<PreviewPayment>,
    pub customer_match: CustomerMatch,
    pub warning_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowIssue {
    pub row_number: u32,
    pub field: Option<String>,
    pub code: String,
    pub message: String,
    pub raw_row: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportWarning {
    pub key: String,
    pub kind: String,
    pub message: String,
    pub row_numbers: Vec<u32>,
    pub customer_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportTotals {
    pub original_cents: i64,
    pub payment_cents: i64,
    pub outstanding_cents: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportCounts {
    pub records: i64,
    pub debts: i64,
    pub payments: i64,
    pub new_customers: i64,
    pub suggested_customers: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub file: ImportFileInfo,
    pub method: ImportMethod,
    pub headers: Vec<String>,
    pub records: Vec<PreviewRecord>,
    pub errors: Vec<RowIssue>,
    pub warnings: Vec<ImportWarning>,
    pub totals: ImportTotals,
    pub counts: ImportCounts,
    pub file_already_imported: Option<ImportBatchSummary>,
    pub can_commit: bool,
    pub preview_fingerprint: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImportSummary {
    pub method: String,
    pub rows: i64,
    pub customers_created: i64,
    pub customers_linked: i64,
    pub guarantors_created: i64,
    pub guarantors_linked: i64,
    pub debts_created: i64,
    pub payments_created: i64,
    pub original_cents: i64,
    pub payment_cents: i64,
    pub outstanding_cents: i64,
    pub acknowledged_warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportBatchSummary {
    pub id: String,
    pub file_name: String,
    pub file_sha256: String,
    pub file_size_bytes: i64,
    pub method: String,
    pub status: String,
    pub rows_total: i64,
    pub rows_imported: i64,
    pub rows_failed: i64,
    pub import_date: String,
    pub created_at: String,
    pub summary: ImportSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRowDetail {
    pub row_number: u32,
    pub customer_id: Option<String>,
    pub customer_name: Option<String>,
    pub debt_id: Option<String>,
    pub payment_id: Option<String>,
    pub row_hash: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportBatchDetail {
    pub batch: ImportBatchSummary,
    pub rows: Vec<ImportRowDetail>,
}

#[derive(Debug, Clone)]
pub struct RecordDraft {
    pub anchor_row: u32,
    pub rows: Vec<RowDraft>,
    pub name: String,
    pub phone: Option<String>,
    pub phone_normalized: Option<String>,
    pub guarantor: Option<String>,
    pub description: Option<String>,
    pub notes: Option<String>,
    pub original_amount_cents: i64,
    pub debt_date: String,
    pub source_type: String,
    pub payments: Vec<PaymentDraft>,
}

#[derive(Debug, Clone)]
pub struct RowDraft {
    pub row_number: u32,
    pub row_hash: String,
    pub payment_index: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct PaymentDraft {
    pub row_number: u32,
    pub amount_cents: i64,
    pub payment_date: String,
    pub method: String,
    pub reference: Option<String>,
    pub balance_before: i64,
    pub balance_after: i64,
}

pub(crate) struct PreparedImport {
    pub parsed: Arc<ParsedFile>,
    pub preview: ImportPreview,
    pub records: Vec<RecordDraft>,
    pub customers: CustomerIndex,
}

pub fn fingerprint(file_sha256: &str, request: &PreviewRequest) -> String {
    let payload = json!({
        "fileSha256": file_sha256,
        "sheet": request.sheet,
        "method": request.method.as_str(),
        "mapping": request.mapping,
        "dateFormat": request.date_format.as_str(),
        "openingBalanceDate": request.opening_balance_date,
        "defaultPaymentMethod": request.default_payment_method,
    });
    file::sha256_hex(&serde_json::to_vec(&payload).unwrap_or_default())
}

async fn read_import_file(path: &str, sheet: Option<&str>) -> AppResult<ParsedFile> {
    let path = path.to_string();
    let sheet = sheet.map(str::to_string);
    tokio::task::spawn_blocking(move || file::read_file(&path, sheet.as_deref()))
        .await
        .map_err(|_| AppError::Internal("The import file could not be read.".to_string()))?
}

pub async fn inspect(
    db: &Database,
    state: &auth::SecurityState,
    path: &str,
    sheet: Option<&str>,
) -> AppResult<ImportInspection> {
    auth::require_session(db, state).await?;
    let parsed = read_import_file(path, sheet).await?;
    let existing = load_batch_by_sha(db.pool(), &parsed.file.sha256).await?;
    let sample_rows = parsed
        .rows
        .iter()
        .take(file::MAX_SAMPLE_ROWS)
        .map(|row| row.cells.iter().map(file::render_cell).collect())
        .collect();
    let row_count = parsed.rows.len().saturating_sub(parsed.trailing_blank_rows);
    Ok(ImportInspection {
        file: parsed.file.clone(),
        sheets: parsed.sheets.clone(),
        sheet: parsed.file.sheet.clone(),
        headers: parsed.headers.clone(),
        sample_rows,
        row_count,
        file_already_imported: existing,
    })
}

pub async fn preview(
    db: &Database,
    state: &auth::SecurityState,
    request: &PreviewRequest,
) -> AppResult<ImportPreview> {
    auth::require_session(db, state).await?;
    let prepared = prepare(db, request).await?;
    Ok(prepared.preview)
}

pub(crate) async fn prepare(db: &Database, request: &PreviewRequest) -> AppResult<PreparedImport> {
    let parsed = read_import_file(&request.path, request.sheet.as_deref()).await?;
    prepare_parsed(db, parsed, request).await
}

pub(crate) async fn prepare_parsed(
    db: &Database,
    parsed: ParsedFile,
    request: &PreviewRequest,
) -> AppResult<PreparedImport> {
    let parsed = Arc::new(parsed);
    let build_parsed = Arc::clone(&parsed);
    let build_request = request.clone();
    let build = tokio::task::spawn_blocking(move || {
        validate_mapping(&build_parsed, &build_request)?;
        build_records(&build_parsed, &build_request)
    })
    .await
    .map_err(|_| AppError::Internal("The import validation task failed.".to_string()))??;
    let customers = CustomerIndex::load(db.pool()).await?;
    let existing_file = load_batch_by_sha(db.pool(), &parsed.file.sha256).await?;
    let mut errors = build.errors;
    let duplicate_hashes = existing_row_hashes(db.pool(), &build.records).await?;
    for record in &build.records {
        for row in &record.rows {
            if duplicate_hashes.contains(&row.row_hash) {
                errors.push(RowIssue {
                    row_number: row.row_number,
                    field: None,
                    code: "duplicate_row".to_string(),
                    message: "This record was already imported from another file.".to_string(),
                    raw_row: String::new(),
                });
            }
        }
    }

    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, record) in build.records.iter().enumerate() {
        groups
            .entry(normalize_text(&record.name))
            .or_default()
            .push(index);
    }

    let mut warnings: BTreeMap<String, ImportWarning> = BTreeMap::new();
    for (name, indexes) in &groups {
        if indexes.len() < 2 {
            continue;
        }
        let key = format!("same-name:{name}");
        let row_numbers = indexes
            .iter()
            .map(|index| build.records[*index].anchor_row)
            .collect();
        warnings.insert(
            key.clone(),
            ImportWarning {
                key,
                kind: "same_name_in_file".to_string(),
                message: format!(
                    "{} records share the name \"{}\". They will be separate customers unless you link them.",
                    indexes.len(),
                    build.records[indexes[0]].name
                ),
                row_numbers,
                customer_ids: Vec::new(),
            },
        );
    }

    let mut matches = Vec::with_capacity(build.records.len());
    for record in &build.records {
        let customer_match =
            customers.match_records(&record.name, record.phone_normalized.as_deref());
        if customer_match.suggested_customer_id.is_none()
            && customer_match
                .candidates
                .iter()
                .any(|candidate| candidate.reasons.iter().any(|reason| reason == "same_name"))
        {
            let key = format!("row:{}:likely-duplicate", record.anchor_row);
            warnings.entry(key.clone()).or_insert_with(|| ImportWarning {
                key,
                kind: "likely_duplicate".to_string(),
                message: format!(
                    "A customer named \"{}\" already exists. Confirm this is a new customer or link the existing one.",
                    record.name
                ),
                row_numbers: vec![record.anchor_row],
                customer_ids: customer_match
                    .candidates
                    .iter()
                    .map(|candidate| candidate.id.clone())
                    .collect(),
            });
        }
        let mut customer_ids: Vec<String> = customer_match
            .candidates
            .iter()
            .map(|candidate| candidate.id.clone())
            .collect();
        if let Some(suggested) = &customer_match.suggested_customer_id {
            customer_ids.push(suggested.clone());
        }
        customer_ids.sort();
        customer_ids.dedup();
        for customer_id in customer_ids {
            let debts = existing_debts(
                db.pool(),
                &customer_id,
                record.original_amount_cents,
                &record.debt_date,
            )
            .await?;
            for debt_id in debts {
                let key = format!("row:{}:existing-debt:{debt_id}", record.anchor_row);
                warnings.entry(key.clone()).or_insert_with(|| ImportWarning {
                    key,
                    kind: "existing_debt".to_string(),
                    message: format!(
                        "This customer already has an imported debt of {} on {}. Importing again may duplicate it.",
                        format_cents(record.original_amount_cents),
                        record.debt_date
                    ),
                    row_numbers: vec![record.anchor_row],
                    customer_ids: vec![customer_id.clone()],
                });
            }
        }
        matches.push(customer_match);
    }

    let same_name_keys: Vec<(String, Vec<u32>)> = warnings
        .values()
        .filter(|warning| warning.kind == "same_name_in_file")
        .map(|warning| (warning.key.clone(), warning.row_numbers.clone()))
        .collect();
    let record_warning_keys: Vec<Vec<String>> = build
        .records
        .iter()
        .map(|record| {
            let mut keys: Vec<String> = warnings
                .values()
                .filter(|warning| {
                    warning.kind != "same_name_in_file"
                        && warning.row_numbers.contains(&record.anchor_row)
                })
                .map(|warning| warning.key.clone())
                .collect();
            for (key, row_numbers) in &same_name_keys {
                if row_numbers.contains(&record.anchor_row) {
                    keys.push(key.clone());
                }
            }
            keys.sort();
            keys.dedup();
            keys
        })
        .collect();

    let records: Vec<PreviewRecord> = build
        .records
        .iter()
        .enumerate()
        .map(|(index, record)| {
            preview_record(
                record,
                matches[index].clone(),
                record_warning_keys[index].clone(),
            )
        })
        .collect();
    let totals = ImportTotals {
        original_cents: records
            .iter()
            .map(|record| record.original_amount_cents)
            .sum(),
        payment_cents: records
            .iter()
            .flat_map(|record| &record.payments)
            .map(|payment| payment.amount_cents)
            .sum(),
        outstanding_cents: records.iter().map(|record| record.outstanding_cents).sum(),
    };
    let counts = ImportCounts {
        records: records.len() as i64,
        debts: records.len() as i64,
        payments: records
            .iter()
            .map(|record| record.payments.len() as i64)
            .sum(),
        new_customers: records
            .iter()
            .filter(|record| record.customer_match.suggested_customer_id.is_none())
            .count() as i64,
        suggested_customers: records
            .iter()
            .filter(|record| record.customer_match.suggested_customer_id.is_some())
            .count() as i64,
    };
    let preview_fingerprint = fingerprint(&parsed.file.sha256, request);
    let can_commit = errors.is_empty()
        && existing_file.is_none()
        && duplicate_hashes.is_empty()
        && !records.is_empty();

    let preview = ImportPreview {
        file: parsed.file.clone(),
        method: request.method,
        headers: parsed.headers.clone(),
        records,
        errors,
        warnings: warnings.into_values().collect(),
        totals,
        counts,
        file_already_imported: existing_file,
        can_commit,
        preview_fingerprint,
    };
    Ok(PreparedImport {
        parsed,
        preview,
        records: build.records,
        customers,
    })
}

async fn existing_row_hashes(
    pool: &SqlitePool,
    records: &[RecordDraft],
) -> AppResult<HashSet<String>> {
    let hashes: Vec<String> = records
        .iter()
        .flat_map(|record| record.rows.iter().map(|row| row.row_hash.clone()))
        .collect();
    let mut found = HashSet::new();
    for chunk in hashes.chunks(500) {
        if chunk.is_empty() {
            continue;
        }
        let placeholders = vec!["?"; chunk.len()].join(",");
        let query =
            format!("SELECT row_hash FROM imported_rows WHERE row_hash IN ({placeholders})");
        let mut request = sqlx::query_scalar::<_, String>(&query);
        for hash in chunk {
            request = request.bind(hash);
        }
        for hash in request.fetch_all(pool).await? {
            found.insert(hash);
        }
    }
    Ok(found)
}

async fn existing_debts(
    pool: &SqlitePool,
    customer_id: &str,
    original_cents: i64,
    debt_date: &str,
) -> AppResult<Vec<String>> {
    let rows = sqlx::query(
        "SELECT id FROM debts WHERE customer_id = ? AND original_amount_cents = ? AND debt_date = ? \
         AND source_type IN ('opening_balance', 'imported')",
    )
    .bind(customer_id)
    .bind(original_cents)
    .bind(debt_date)
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().map(|row| row.get("id")).collect())
}

pub(crate) async fn load_batch_by_sha(
    pool: &SqlitePool,
    sha: &str,
) -> AppResult<Option<ImportBatchSummary>> {
    let row = sqlx::query(
        "SELECT id, file_name, file_sha256, file_size_bytes, method, status, rows_total, \
         rows_imported, rows_failed, summary_json, import_date, created_at \
         FROM import_batches WHERE file_sha256 = ?",
    )
    .bind(sha)
    .fetch_optional(pool)
    .await?;
    row.as_ref().map(map_batch).transpose()
}

fn map_batch(row: &sqlx::sqlite::SqliteRow) -> AppResult<ImportBatchSummary> {
    let summary_json: String = row.get("summary_json");
    let summary = serde_json::from_str(&summary_json).unwrap_or_default();
    Ok(ImportBatchSummary {
        id: row.get("id"),
        file_name: row.get("file_name"),
        file_sha256: row.get("file_sha256"),
        file_size_bytes: row.get("file_size_bytes"),
        method: row.get("method"),
        status: row.get("status"),
        rows_total: row.get("rows_total"),
        rows_imported: row.get("rows_imported"),
        rows_failed: row.get("rows_failed"),
        summary,
        import_date: row.get("import_date"),
        created_at: row.get("created_at"),
    })
}

pub async fn commit(
    db: &Database,
    state: &auth::SecurityState,
    request: &CommitRequest,
) -> AppResult<ImportBatchDetail> {
    commit::commit(db, state, request).await
}

pub async fn list(
    db: &Database,
    state: &auth::SecurityState,
) -> AppResult<Vec<ImportBatchSummary>> {
    auth::require_session(db, state).await?;
    let rows = sqlx::query(
        "SELECT id, file_name, file_sha256, file_size_bytes, method, status, rows_total, \
         rows_imported, rows_failed, summary_json, import_date, created_at \
         FROM import_batches ORDER BY created_at DESC, id DESC",
    )
    .fetch_all(db.pool())
    .await?;
    rows.iter().map(map_batch).collect()
}

pub async fn get(
    db: &Database,
    state: &auth::SecurityState,
    batch_id: &str,
) -> AppResult<ImportBatchDetail> {
    auth::require_session(db, state).await?;
    let row = sqlx::query(
        "SELECT id, file_name, file_sha256, file_size_bytes, method, status, rows_total, \
         rows_imported, rows_failed, summary_json, import_date, created_at \
         FROM import_batches WHERE id = ?",
    )
    .bind(batch_id)
    .fetch_optional(db.pool())
    .await?
    .ok_or_else(|| AppError::NotFound("The import batch was not found.".to_string()))?;
    let batch = map_batch(&row)?;
    let rows = sqlx::query(
        "SELECT r.row_number, r.customer_id, c.name AS customer_name, r.debt_id, r.payment_id, \
         r.row_hash, r.created_at \
         FROM imported_rows r LEFT JOIN customers c ON c.id = r.customer_id \
         WHERE r.import_batch_id = ? ORDER BY r.row_number",
    )
    .bind(batch_id)
    .fetch_all(db.pool())
    .await?;
    let rows = rows
        .iter()
        .map(|row| ImportRowDetail {
            row_number: row.get::<i64, _>("row_number") as u32,
            customer_id: row.get("customer_id"),
            customer_name: row.get("customer_name"),
            debt_id: row.get("debt_id"),
            payment_id: row.get("payment_id"),
            row_hash: row.get("row_hash"),
            created_at: row.get("created_at"),
        })
        .collect();
    Ok(ImportBatchDetail { batch, rows })
}

pub async fn save_error_report(
    db: &Database,
    state: &auth::SecurityState,
    path: &str,
    request: &PreviewRequest,
    preview_fingerprint: &str,
) -> AppResult<()> {
    auth::require_session(db, state).await?;
    if !path.to_lowercase().ends_with(".csv") {
        return Err(AppError::Validation(
            "Choose a .csv file for the error report.".to_string(),
        ));
    }
    let prepared = prepare(db, request).await?;
    if prepared.preview.preview_fingerprint != preview_fingerprint {
        return Err(AppError::Conflict(
            "The file or mapping changed after preview. Preview it again.".to_string(),
        ));
    }
    if prepared.preview.errors.is_empty() {
        return Err(AppError::Validation(
            "The file has no errors to report.".to_string(),
        ));
    }
    let report_preview = prepared.preview.clone();
    let report_path = path.to_string();
    tokio::task::spawn_blocking(move || {
        let report = render_error_report(&report_preview);
        std::fs::write(&report_path, report)
            .map_err(|_| AppError::Validation("The error report could not be saved.".to_string()))
    })
    .await
    .map_err(|_| AppError::Internal("The error report task failed.".to_string()))??;
    Ok(())
}

pub(crate) fn render_error_report(preview: &ImportPreview) -> String {
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer
        .write_record(["Row", "Field", "Code", "Message", "Raw row"])
        .ok();
    for error in &preview.errors {
        writer
            .write_record([
                error.row_number.to_string().as_str(),
                error.field.as_deref().unwrap_or(""),
                error.code.as_str(),
                error.message.as_str(),
                error.raw_row.as_str(),
            ])
            .ok();
    }
    let bytes = writer.into_inner().unwrap_or_default();
    format!("\u{feff}{}", String::from_utf8_lossy(&bytes))
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_batch(
    connection: &mut sqlx::SqliteConnection,
    id: &str,
    file_name: &str,
    file_sha256: &str,
    file_size_bytes: i64,
    method: ImportMethod,
    rows: i64,
    summary: &ImportSummary,
    import_date: &str,
    created_at: &str,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO import_batches (id, file_name, file_sha256, file_size_bytes, method, status, \
         rows_total, rows_imported, rows_failed, summary_json, import_date, created_at) \
         VALUES (?, ?, ?, ?, ?, 'completed', ?, ?, 0, ?, ?, ?)",
    )
    .bind(id)
    .bind(file_name)
    .bind(file_sha256)
    .bind(file_size_bytes)
    .bind(method.as_str())
    .bind(rows)
    .bind(rows)
    .bind(serde_json::to_string(summary).unwrap_or_default())
    .bind(import_date)
    .bind(created_at)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_activity(
    connection: &mut sqlx::SqliteConnection,
    batch_id: &str,
    actor: &str,
    file_name: &str,
    file_sha256: &str,
    method: ImportMethod,
    rows: i64,
    summary: &ImportSummary,
) -> AppResult<String> {
    let details = json!({
        "fileName": file_name,
        "fileSha256": file_sha256,
        "method": method.as_str(),
        "rows": rows,
        "originalCents": summary.original_cents,
        "paymentCents": summary.payment_cents,
        "outstandingCents": summary.outstanding_cents,
    });
    audit::insert_for_entity_returning_id(
        connection,
        "import_completed",
        "import_batch",
        batch_id,
        actor,
        Some(details),
    )
    .await
}

pub(crate) async fn load_batch_by_sha_connection(
    connection: &mut sqlx::SqliteConnection,
    sha: &str,
) -> AppResult<Option<String>> {
    let id: Option<String> =
        sqlx::query_scalar("SELECT id FROM import_batches WHERE file_sha256 = ?")
            .bind(sha)
            .fetch_optional(&mut *connection)
            .await?;
    Ok(id)
}

pub(crate) async fn update_summary(
    connection: &mut sqlx::SqliteConnection,
    batch_id: &str,
    summary: &ImportSummary,
) -> AppResult<()> {
    sqlx::query("UPDATE import_batches SET summary_json = ? WHERE id = ?")
        .bind(serde_json::to_string(summary).unwrap_or_default())
        .bind(batch_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}
