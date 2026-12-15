use std::collections::HashMap;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::{auth, crypto};

use super::validate::normalize_text;
use super::{
    CommitRequest, ImportBatchDetail, ImportBatchSummary, ImportRowDetail, ImportSummary,
    ImportWarning, RecordDraft, insert_activity, insert_batch, update_summary,
};

#[derive(Debug, Clone)]
pub(crate) enum Resolution {
    Existing(String),
    Link(u32),
    Create,
}

pub(crate) async fn commit(
    db: &Database,
    state: &auth::SecurityState,
    request: &CommitRequest,
) -> AppResult<ImportBatchDetail> {
    let actor = auth::require_session(db, state).await?;
    let parsed =
        super::read_import_file(&request.preview.path, request.preview.sheet.as_deref()).await?;
    if parsed.file.sha256 != request.preview_sha256 {
        return Err(AppError::Conflict(
            "The file changed after preview. Preview it again.".to_string(),
        ));
    }
    let fingerprint = super::fingerprint(&parsed.file.sha256, &request.preview);
    if fingerprint != request.preview_fingerprint {
        return Err(AppError::Conflict(
            "The file or mapping changed after preview. Preview it again.".to_string(),
        ));
    }
    if super::load_batch_by_sha(db.pool(), &parsed.file.sha256)
        .await?
        .is_some()
    {
        return Err(AppError::Conflict(
            "This file has already been imported.".to_string(),
        ));
    }

    let prepared = super::prepare_parsed(db, parsed, &request.preview).await?;
    if prepared.preview.file_already_imported.is_some() {
        return Err(AppError::Conflict(
            "This file has already been imported.".to_string(),
        ));
    }
    if !prepared.preview.errors.is_empty() {
        let first = &prepared.preview.errors[0];
        return Err(AppError::Validation(format!(
            "The file has {} row error(s). Row {}: {}",
            prepared.preview.errors.len(),
            first.row_number,
            first.message
        )));
    }
    if prepared.records.is_empty() {
        return Err(AppError::Validation(
            "The file has no data rows.".to_string(),
        ));
    }
    if prepared
        .records
        .iter()
        .flat_map(|record| &record.rows)
        .any(|row| row.row_hash.is_empty())
    {
        return Err(AppError::Validation(
            "The import could not be prepared.".to_string(),
        ));
    }

    let resolutions = resolve_choices(
        &prepared.records,
        &prepared.customers,
        &prepared.preview,
        request,
    )?;
    enforce_acknowledgements(
        &prepared.preview.warnings,
        &prepared.records,
        &resolutions,
        &request.acknowledged_warnings,
    )?;

    let batch_id = crypto::new_uuid()?;
    let import_date = crypto::business_date();
    let now = crypto::now_iso();
    let rows_total = prepared
        .parsed
        .rows
        .len()
        .saturating_sub(prepared.parsed.trailing_blank_rows) as i64;
    if rows_total == 0 {
        return Err(AppError::Validation(
            "The file has no data rows.".to_string(),
        ));
    }
    let method = request.preview.method;
    let mut summary = ImportSummary {
        method: method.as_str().to_string(),
        rows: rows_total,
        customers_created: resolutions
            .iter()
            .filter(|resolution| matches!(resolution, Resolution::Create))
            .count() as i64,
        customers_linked: resolutions
            .iter()
            .filter(|resolution| !matches!(resolution, Resolution::Create))
            .count() as i64,
        debts_created: prepared.records.len() as i64,
        payments_created: prepared
            .records
            .iter()
            .map(|record| record.payments.len() as i64)
            .sum(),
        original_cents: prepared.preview.totals.original_cents,
        payment_cents: prepared.preview.totals.payment_cents,
        outstanding_cents: prepared.preview.totals.outstanding_cents,
        acknowledged_warnings: request.acknowledged_warnings.clone(),
        ..ImportSummary::default()
    };

    let records = prepared.records.clone();
    let customer_names: HashMap<String, String> = prepared
        .customers
        .records
        .iter()
        .map(|customer| (customer.id.clone(), customer.name.clone()))
        .collect();
    let preview_file = prepared.preview.file.clone();
    let resolutions_for_write = resolutions.clone();
    let request_actor = actor.clone();

    let detail = db
        .write_session(move |connection| {
            Box::pin(async move {
                if super::load_batch_by_sha_connection(connection, &preview_file.sha256)
                    .await?
                    .is_some()
                {
                    return Err(AppError::Conflict(
                        "This file has already been imported.".to_string(),
                    ));
                }
                for record in &records {
                    for row in &record.rows {
                        let exists: Option<String> = sqlx::query_scalar(
                            "SELECT id FROM imported_rows WHERE row_hash = ?",
                        )
                        .bind(&row.row_hash)
                        .fetch_optional(&mut *connection)
                        .await?;
                        if exists.is_some() {
                            return Err(AppError::Conflict(format!(
                                "Row {} was already imported from another file.",
                                row.row_number
                            )));
                        }
                    }
                }
                for resolution in &resolutions_for_write {
                    if let Resolution::Existing(customer_id) = resolution {
                        let status: Option<String> = sqlx::query_scalar(
                            "SELECT status FROM customers WHERE id = ?",
                        )
                        .bind(customer_id)
                        .fetch_optional(&mut *connection)
                        .await?;
                        if status.as_deref() != Some("active") {
                            return Err(AppError::Conflict(
                                "A selected customer is no longer active. Preview the file again."
                                    .to_string(),
                            ));
                        }
                    }
                }

                insert_batch(
                    &mut *connection,
                    &batch_id,
                    &preview_file.name,
                    &preview_file.sha256,
                    preview_file.size_bytes,
                    method,
                    rows_total,
                    &summary,
                    &import_date,
                    &now,
                )
                .await?;
                let activity_id = insert_activity(
                    &mut *connection,
                    &batch_id,
                    &request_actor,
                    &preview_file.name,
                    &preview_file.sha256,
                    method,
                    rows_total,
                    &summary,
                )
                .await?;

                let mut resolved_customers: HashMap<u32, String> = HashMap::new();
                let mut customer_name_by_id: HashMap<String, String> = customer_names;
                let mut guarantors: HashMap<String, String> = HashMap::new();
                let mut guarantors_created = 0i64;
                let mut guarantors_linked = 0i64;
                let mut rows_detail: Vec<ImportRowDetail> = Vec::new();

                for (index, record) in records.iter().enumerate() {
                    let customer_id = match &resolutions_for_write[index] {
                        Resolution::Existing(customer_id) => customer_id.clone(),
                        Resolution::Link(anchor) => resolved_customers
                            .get(anchor)
                            .cloned()
                            .ok_or_else(|| {
                                AppError::Validation(
                                    "A customer link points to a row that was not imported."
                                        .to_string(),
                                )
                            })?,
                        Resolution::Create => {
                            let customer_id = crypto::new_uuid()?;
                            sqlx::query(
                                "INSERT INTO customers (id, name, phone, phone_normalized, address, notes, status, created_at, updated_at) \
                                 VALUES (?, ?, ?, ?, NULL, NULL, 'active', ?, ?)",
                            )
                            .bind(&customer_id)
                            .bind(&record.name)
                            .bind(&record.phone)
                            .bind(&record.phone_normalized)
                            .bind(&now)
                            .bind(&now)
                            .execute(&mut *connection)
                            .await?;
                            customer_name_by_id.insert(customer_id.clone(), record.name.clone());
                            customer_id
                        }
                    };
                    resolved_customers.insert(record.anchor_row, customer_id.clone());

                    let mut guarantor_id = None;
                    if let Some(name) = &record.guarantor {
                        let normalized = normalize_text(name);
                        if let Some(existing) = guarantors.get(&normalized) {
                            guarantor_id = Some(existing.clone());
                            guarantors_linked += 1;
                        } else {
                            let existing: Vec<String> = sqlx::query_scalar(
                                "SELECT id FROM guarantors WHERE trim(name) = trim(?) COLLATE NOCASE AND status = 'active'",
                            )
                            .bind(name)
                            .fetch_all(&mut *connection)
                            .await?;
                            if existing.len() == 1 {
                                guarantors.insert(normalized, existing[0].clone());
                                guarantor_id = Some(existing[0].clone());
                                guarantors_linked += 1;
                            } else {
                                let id = crypto::new_uuid()?;
                                sqlx::query(
                                    "INSERT INTO guarantors (id, name, phone, phone_normalized, address, notes, status, created_at, updated_at) \
                                     VALUES (?, ?, NULL, NULL, NULL, NULL, 'active', ?, ?)",
                                )
                                .bind(&id)
                                .bind(name)
                                .bind(&now)
                                .bind(&now)
                                .execute(&mut *connection)
                                .await?;
                                guarantors.insert(normalized, id.clone());
                                guarantor_id = Some(id);
                                guarantors_created += 1;
                            }
                        }
                    }

                    let debt_id = crypto::new_uuid()?;
                    let status = if record.payments.is_empty() {
                        "active"
                    } else if record
                        .payments
                        .last()
                        .map(|payment| payment.balance_after == 0)
                        .unwrap_or(false)
                    {
                        "paid"
                    } else {
                        "active"
                    };
                    let final_balance = record
                        .payments
                        .last()
                        .map(|payment| payment.balance_after)
                        .unwrap_or(record.original_amount_cents);
                    sqlx::query(
                        "INSERT INTO debts (id, customer_id, description, original_amount_cents, current_balance_cents, debt_date, due_date, status, source_type, recorded_business_date, import_batch_id, notes, created_at, updated_at) \
                         VALUES (?, ?, ?, ?, ?, ?, NULL, ?, ?, ?, ?, ?, ?, ?)",
                    )
                    .bind(&debt_id)
                    .bind(&customer_id)
                    .bind(&record.description)
                    .bind(record.original_amount_cents)
                    .bind(final_balance)
                    .bind(&record.debt_date)
                    .bind(status)
                    .bind(&record.source_type)
                    .bind(&import_date)
                    .bind(&batch_id)
                    .bind(&record.notes)
                    .bind(&now)
                    .bind(&now)
                    .execute(&mut *connection)
                    .await?;

                    if let Some(guarantor_id) = &guarantor_id {
                        sqlx::query(
                            "INSERT INTO debt_guarantors (debt_id, guarantor_id, created_at) VALUES (?, ?, ?)",
                        )
                        .bind(&debt_id)
                        .bind(guarantor_id)
                        .bind(&now)
                        .execute(&mut *connection)
                        .await?;
                    }

                    sqlx::query(
                        "INSERT INTO financial_events (id, customer_id, debt_id, payment_id, event_type, balance_effect_cents, balance_before_cents, balance_after_cents, business_date, occurred_at, reference_type, reference_id, activity_log_id) \
                         VALUES (?, ?, ?, NULL, 'imported_debt', ?, 0, ?, ?, ?, 'import_batch', ?, ?)",
                    )
                    .bind(crypto::new_uuid()?)
                    .bind(&customer_id)
                    .bind(&debt_id)
                    .bind(record.original_amount_cents)
                    .bind(record.original_amount_cents)
                    .bind(&record.debt_date)
                    .bind(&now)
                    .bind(&batch_id)
                    .bind(&activity_id)
                    .execute(&mut *connection)
                    .await?;

                    let mut payment_id_by_index = vec![None; record.payments.len()];
                    for (payment_index, payment) in record.payments.iter().enumerate() {
                        let payment_id = crypto::new_uuid()?;
                        sqlx::query(
                            "INSERT INTO payments (id, request_id, customer_id, payment_date, amount_cents, method, reference, notes, receipt_number, source_type, status, reversed_at, created_at, updated_at) \
                             VALUES (?, ?, ?, ?, ?, ?, ?, NULL, NULL, 'imported', 'valid', NULL, ?, ?)",
                        )
                        .bind(&payment_id)
                        .bind(format!("import:{}:{}", batch_id, payment.row_number))
                        .bind(&customer_id)
                        .bind(&payment.payment_date)
                        .bind(payment.amount_cents)
                        .bind(&payment.method)
                        .bind(&payment.reference)
                        .bind(&now)
                        .bind(&now)
                        .execute(&mut *connection)
                        .await?;
                        sqlx::query(
                            "INSERT INTO payment_allocations (id, payment_id, debt_id, amount_cents, previous_balance_cents, new_balance_cents, created_at) \
                             VALUES (?, ?, ?, ?, ?, ?, ?)",
                        )
                        .bind(crypto::new_uuid()?)
                        .bind(&payment_id)
                        .bind(&debt_id)
                        .bind(payment.amount_cents)
                        .bind(payment.balance_before)
                        .bind(payment.balance_after)
                        .bind(&now)
                        .execute(&mut *connection)
                        .await?;
                        sqlx::query(
                            "INSERT INTO financial_events (id, customer_id, debt_id, payment_id, event_type, balance_effect_cents, balance_before_cents, balance_after_cents, business_date, occurred_at, reference_type, reference_id, activity_log_id) \
                             VALUES (?, ?, ?, ?, 'imported_payment', ?, ?, ?, ?, ?, 'import_batch', ?, ?)",
                        )
                        .bind(crypto::new_uuid()?)
                        .bind(&customer_id)
                        .bind(&debt_id)
                        .bind(&payment_id)
                        .bind(-payment.amount_cents)
                        .bind(payment.balance_before)
                        .bind(payment.balance_after)
                        .bind(&payment.payment_date)
                        .bind(&now)
                        .bind(&batch_id)
                        .bind(&activity_id)
                        .execute(&mut *connection)
                        .await?;
                        payment_id_by_index[payment_index] = Some(payment_id);
                    }
                    for row in &record.rows {
                        let payment_id = row
                            .payment_index
                            .and_then(|index| payment_id_by_index.get(index).cloned().flatten());
                        sqlx::query(
                            "INSERT INTO imported_rows (id, import_batch_id, row_number, row_hash, customer_id, debt_id, payment_id, created_at) \
                             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                        )
                        .bind(crypto::new_uuid()?)
                        .bind(&batch_id)
                        .bind(row.row_number)
                        .bind(&row.row_hash)
                        .bind(&customer_id)
                        .bind(&debt_id)
                        .bind(&payment_id)
                        .bind(&now)
                        .execute(&mut *connection)
                        .await?;
                        rows_detail.push(ImportRowDetail {
                            row_number: row.row_number,
                            customer_id: Some(customer_id.clone()),
                            customer_name: customer_name_by_id.get(&customer_id).cloned(),
                            debt_id: Some(debt_id.clone()),
                            payment_id,
                            row_hash: row.row_hash.clone(),
                            created_at: now.clone(),
                        });
                    }
                }

                summary.customers_created = resolved_customers.len() as i64
                    - resolutions_for_write
                        .iter()
                        .filter(|resolution| !matches!(resolution, Resolution::Create))
                        .count() as i64;
                summary.customers_linked = resolutions_for_write
                    .iter()
                    .filter(|resolution| !matches!(resolution, Resolution::Create))
                    .count() as i64;
                summary.guarantors_created = guarantors_created;
                summary.guarantors_linked = guarantors_linked;
                update_summary(&mut *connection, &batch_id, &summary).await?;

                let batch = ImportBatchSummary {
                    id: batch_id.clone(),
                    file_name: preview_file.name.clone(),
                    file_sha256: preview_file.sha256.clone(),
                    file_size_bytes: preview_file.size_bytes,
                    method: method.as_str().to_string(),
                    status: "completed".to_string(),
                    rows_total,
                    rows_imported: rows_total,
                    rows_failed: 0,
                    import_date: import_date.clone(),
                    created_at: now.clone(),
                    summary: summary.clone(),
                };
                rows_detail.sort_by_key(|row| row.row_number);
                Ok(ImportBatchDetail {
                    batch,
                    rows: rows_detail,
                })
            })
        })
        .await?;

    Ok(detail)
}

fn resolve_choices(
    records: &[RecordDraft],
    customers: &super::validate::CustomerIndex,
    preview: &super::ImportPreview,
    request: &CommitRequest,
) -> AppResult<Vec<Resolution>> {
    let anchors: Vec<u32> = records.iter().map(|record| record.anchor_row).collect();
    let mut choices: HashMap<u32, &super::CustomerChoice> = HashMap::new();
    for choice in &request.customer_choices {
        if !anchors.contains(&choice.row_number) {
            return Err(AppError::Validation(format!(
                "Row {} is not an imported record.",
                choice.row_number
            )));
        }
        if choice.customer_id.is_some() && choice.link_to_row.is_some() {
            return Err(AppError::Validation(
                "Choose either an existing customer or an earlier row, not both.".to_string(),
            ));
        }
        if choices.insert(choice.row_number, choice).is_some() {
            return Err(AppError::Validation(format!(
                "Row {} has more than one customer choice.",
                choice.row_number
            )));
        }
    }

    let mut resolutions = Vec::with_capacity(records.len());
    let mut earlier: HashMap<String, u32> = HashMap::new();
    for (index, record) in records.iter().enumerate() {
        let default_earlier = record.phone_normalized.as_deref().and_then(|phone| {
            earlier
                .get(&format!("{}|{}", normalize_text(&record.name), phone))
                .copied()
        });
        let resolution = if let Some(choice) = choices.get(&record.anchor_row) {
            if let Some(customer_id) = &choice.customer_id {
                let customer = customers.get(customer_id).ok_or_else(|| {
                    AppError::Validation("A selected customer was not found.".to_string())
                })?;
                if customer.status != "active" {
                    return Err(AppError::Validation(
                        "An archived customer cannot be linked to an import.".to_string(),
                    ));
                }
                Resolution::Existing(customer_id.clone())
            } else if let Some(link_to_row) = choice.link_to_row {
                let position = anchors.iter().position(|anchor| *anchor == link_to_row);
                match position {
                    Some(position) if position < index => Resolution::Link(link_to_row),
                    _ => {
                        return Err(AppError::Validation(
                            "Link a customer to an earlier row in the same file.".to_string(),
                        ));
                    }
                }
            } else {
                Resolution::Create
            }
        } else if let Some(suggested) = &preview.records[index].customer_match.suggested_customer_id
        {
            Resolution::Existing(suggested.clone())
        } else if preview.records[index].customer_match.ambiguous {
            return Err(AppError::Conflict(format!(
                "Row {} matches more than one customer. Choose which customer to use.",
                record.anchor_row
            )));
        } else if let Some(anchor) = default_earlier {
            Resolution::Link(anchor)
        } else {
            Resolution::Create
        };
        if let Some(phone) = record.phone_normalized.as_deref() {
            earlier.insert(
                format!("{}|{}", normalize_text(&record.name), phone),
                record.anchor_row,
            );
        }
        resolutions.push(resolution);
    }
    Ok(resolutions)
}

fn enforce_acknowledgements(
    warnings: &[ImportWarning],
    records: &[RecordDraft],
    resolutions: &[Resolution],
    acknowledged: &[String],
) -> AppResult<()> {
    let acknowledged: std::collections::HashSet<&str> =
        acknowledged.iter().map(String::as_str).collect();
    let mut required = Vec::new();
    for warning in warnings {
        let applies = match warning.kind.as_str() {
            "same_name_in_file" => warning.row_numbers.iter().any(|row_number| {
                records
                    .iter()
                    .position(|record| record.anchor_row == *row_number)
                    .map(|index| matches!(resolutions[index], Resolution::Create))
                    .unwrap_or(false)
            }),
            "likely_duplicate" => warning.row_numbers.iter().any(|row_number| {
                records
                    .iter()
                    .position(|record| record.anchor_row == *row_number)
                    .map(|index| matches!(resolutions[index], Resolution::Create))
                    .unwrap_or(false)
            }),
            _ => true,
        };
        if applies && !acknowledged.contains(warning.key.as_str()) {
            required.push(warning.key.clone());
        }
    }
    if !required.is_empty() {
        return Err(AppError::Conflict(format!(
            "Acknowledge these warnings before importing: {}",
            required.join(", ")
        )));
    }
    Ok(())
}
