use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use crate::error::{AppError, AppResult};
use crate::services::contacts::{self, MAX_NAME_LENGTH, MAX_NOTES_LENGTH};
use crate::services::debts::MAX_DEBT_CENTS;

use super::file::{Cell, ParsedFile, RawRow};
use super::{
    CustomerCandidate, CustomerMatch, DateFormat, ImportMethod, PaymentDraft, PreviewPayment,
    PreviewRecord, PreviewRequest, RecordDraft, RowDraft, RowIssue,
};

const MAX_DESCRIPTION_LENGTH: usize = 500;
const MAX_REFERENCE_LENGTH: usize = 255;
const PAYMENT_METHODS: [&str; 6] = [
    "cash",
    "evc_plus",
    "sahal",
    "premier_wallet",
    "bank_transfer",
    "other",
];

pub(crate) struct BuildResult {
    pub records: Vec<RecordDraft>,
    pub errors: Vec<RowIssue>,
}

pub(crate) struct CustomerRecord {
    pub id: String,
    pub name: String,
    pub phone: Option<String>,
    pub status: String,
    pub phone_normalized: Option<String>,
}

#[derive(Default)]
pub(crate) struct CustomerIndex {
    pub records: Vec<CustomerRecord>,
    by_phone: HashMap<String, Vec<usize>>,
    by_name: HashMap<String, Vec<usize>>,
}

impl CustomerIndex {
    pub(crate) async fn load(pool: &SqlitePool) -> AppResult<Self> {
        let rows = sqlx::query(
            "SELECT id, name, phone, phone_normalized, status FROM customers ORDER BY created_at",
        )
        .fetch_all(pool)
        .await
        .map_err(AppError::from)?;
        use sqlx::Row;
        let mut index = Self::default();
        for row in rows {
            let record = CustomerRecord {
                id: row.get("id"),
                name: row.get("name"),
                phone: row.get("phone"),
                status: row.get("status"),
                phone_normalized: row.get("phone_normalized"),
            };
            let position = index.records.len();
            if let Some(phone) = &record.phone_normalized {
                index
                    .by_phone
                    .entry(phone.clone())
                    .or_default()
                    .push(position);
            }
            index
                .by_name
                .entry(normalize_text(&record.name))
                .or_default()
                .push(position);
            index.records.push(record);
        }
        Ok(index)
    }

    pub(crate) fn get(&self, id: &str) -> Option<&CustomerRecord> {
        self.records.iter().find(|record| record.id == id)
    }

    pub(crate) fn match_records(
        &self,
        name: &str,
        phone_normalized: Option<&str>,
    ) -> CustomerMatch {
        let mut candidates: Vec<CustomerCandidate> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let phone_matches = phone_normalized
            .and_then(|phone| self.by_phone.get(phone))
            .cloned()
            .unwrap_or_default();
        let name_matches = self
            .by_name
            .get(&normalize_text(name))
            .cloned()
            .unwrap_or_default();

        for position in &name_matches {
            let record = &self.records[*position];
            if seen.insert(record.id.clone()) {
                candidates.push(CustomerCandidate {
                    id: record.id.clone(),
                    name: record.name.clone(),
                    phone: record.phone.clone(),
                    status: record.status.clone(),
                    reasons: vec!["same_name".to_string()],
                });
            }
        }
        for position in &phone_matches {
            let record = &self.records[*position];
            if seen.insert(record.id.clone()) {
                candidates.push(CustomerCandidate {
                    id: record.id.clone(),
                    name: record.name.clone(),
                    phone: record.phone.clone(),
                    status: record.status.clone(),
                    reasons: vec!["same_phone".to_string()],
                });
            }
        }

        let active_phone: Vec<&CustomerRecord> = phone_matches
            .iter()
            .map(|position| &self.records[*position])
            .filter(|record| record.status == "active")
            .collect();
        let suggested = if active_phone.len() == 1 {
            Some(active_phone[0].id.clone())
        } else {
            None
        };
        let ambiguous = active_phone.len() > 1;
        CustomerMatch {
            suggested_customer_id: suggested,
            candidates,
            ambiguous,
        }
    }
}

pub(crate) fn normalize_text(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(crate) fn clean_name(value: &str) -> AppResult<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(AppError::Validation("Enter a name.".to_string()));
    }
    if value.chars().count() > MAX_NAME_LENGTH {
        return Err(AppError::Validation(format!(
            "The name must be {MAX_NAME_LENGTH} characters or fewer."
        )));
    }
    Ok(value.to_string())
}

pub(crate) fn clean_optional_text(
    value: Option<&str>,
    max: usize,
    label: &str,
) -> AppResult<Option<String>> {
    let Some(value) = value else {
        return Ok(None);
    };
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if value.chars().count() > max {
        return Err(AppError::Validation(format!(
            "The {label} must be {max} characters or fewer."
        )));
    }
    Ok(Some(value.to_string()))
}

pub(crate) fn parse_amount_cents(value: &str) -> AppResult<i64> {
    let value = value.trim();
    let value = value.strip_prefix('$').unwrap_or(value).trim();
    if value.contains(',') && !valid_grouping(value) {
        return Err(AppError::Validation(
            "Enter a valid amount, for example 1200 or 1,200.00.".to_string(),
        ));
    }
    let value = value.replace(',', "");
    if value.is_empty() {
        return Err(AppError::Validation("Enter an amount.".to_string()));
    }
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value.as_str(), None),
    };
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) || whole.len() > 18 {
        return Err(AppError::Validation(
            "Enter a valid amount, for example 1200 or 1,200.00.".to_string(),
        ));
    }
    if let Some(fraction) = fraction
        && (fraction.is_empty()
            || fraction.len() > 2
            || !fraction.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err(AppError::Validation(
            "Enter a valid amount with at most two decimal places.".to_string(),
        ));
    }
    let whole: i64 = whole
        .parse()
        .map_err(|_| AppError::Validation("Enter a valid amount.".to_string()))?;
    let fraction: i64 = match fraction {
        Some("") => 0,
        Some(value) if value.len() == 1 => value.parse::<i64>().unwrap_or(0) * 10,
        Some(value) => value.parse().unwrap_or(0),
        None => 0,
    };
    let cents = whole
        .checked_mul(100)
        .and_then(|value| value.checked_add(fraction))
        .ok_or_else(|| AppError::Validation("The amount is too large.".to_string()))?;
    check_amount_range(cents)?;
    Ok(cents)
}

fn valid_grouping(value: &str) -> bool {
    let whole = value.split('.').next().unwrap_or(value);
    let mut groups = whole.split(',');
    let Some(first) = groups.next() else {
        return false;
    };
    if first.is_empty() || first.len() > 3 || !first.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    groups.all(|group| group.len() == 3 && group.bytes().all(|byte| byte.is_ascii_digit()))
}

fn check_amount_range(cents: i64) -> AppResult<()> {
    if cents <= 0 {
        return Err(AppError::Validation(
            "The amount must be greater than zero.".to_string(),
        ));
    }
    if cents > MAX_DEBT_CENTS {
        return Err(AppError::Validation(format!(
            "The amount must be {} or less.",
            MAX_DEBT_CENTS / 100
        )));
    }
    Ok(())
}

fn parse_number_cents(value: f64) -> AppResult<i64> {
    if !value.is_finite() || value <= 0.0 {
        return Err(AppError::Validation(
            "The amount must be greater than zero.".to_string(),
        ));
    }
    let scaled = value * 100.0;
    let rounded = scaled.round();
    if (scaled - rounded).abs() > 0.000_001 {
        return Err(AppError::Validation(
            "The amount must have at most two decimal places.".to_string(),
        ));
    }
    if rounded > MAX_DEBT_CENTS as f64 {
        return Err(AppError::Validation(format!(
            "The amount must be {} or less.",
            MAX_DEBT_CENTS / 100
        )));
    }
    Ok(rounded as i64)
}

pub(crate) fn parse_date(value: &str, format: DateFormat, today: NaiveDate) -> AppResult<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(AppError::Validation("Enter a date.".to_string()));
    }
    let parsed = match format {
        DateFormat::Iso => NaiveDate::parse_from_str(value, "%Y-%m-%d").ok(),
        DateFormat::Dmy => NaiveDate::parse_from_str(value, "%d/%m/%Y")
            .or_else(|_| NaiveDate::parse_from_str(value, "%d-%m-%Y"))
            .ok(),
        DateFormat::Mdy => NaiveDate::parse_from_str(value, "%m/%d/%Y")
            .or_else(|_| NaiveDate::parse_from_str(value, "%m-%d-%Y"))
            .ok(),
    }
    .ok_or_else(|| {
        AppError::Validation(
            "Enter a valid date in the selected format, for example 2024-01-31.".to_string(),
        )
    })?;
    check_date_range(parsed, today)?;
    Ok(parsed.format("%Y-%m-%d").to_string())
}

fn check_date_range(date: NaiveDate, today: NaiveDate) -> AppResult<()> {
    let earliest = NaiveDate::from_ymd_opt(1900, 1, 1).expect("valid date");
    if date < earliest {
        return Err(AppError::Validation(
            "The date must be on or after 1900-01-01.".to_string(),
        ));
    }
    if date > today {
        return Err(AppError::Validation(
            "The date cannot be in the future.".to_string(),
        ));
    }
    Ok(())
}

pub(crate) fn parse_payment_method(value: &str) -> AppResult<String> {
    let normalized = normalize_text(value).replace([' ', '-'], "_");
    let normalized = normalized.trim_matches('_').to_string();
    let mapped = match normalized.as_str() {
        "cash" => "cash",
        "evc" | "evc_plus" | "evcplus" => "evc_plus",
        "sahal" => "sahal",
        "premier" | "premier_wallet" | "premierwallet" => "premier_wallet",
        "bank" | "bank_transfer" | "banktransfer" => "bank_transfer",
        "other" => "other",
        _ => {
            return Err(AppError::Validation(format!(
                "The payment method \"{value}\" is not recognized."
            )));
        }
    };
    if !PAYMENT_METHODS.contains(&mapped) {
        return Err(AppError::Validation(
            "The payment method is not recognized.".to_string(),
        ));
    }
    Ok(mapped.to_string())
}

pub(crate) fn hash_row<S: AsRef<str>>(kind: &str, fields: &[S]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(kind.as_bytes());
    for field in fields {
        hasher.update(b"|");
        hasher.update(normalize_text(field.as_ref()).as_bytes());
    }
    let digest = hasher.finalize();
    let mut output = String::with_capacity(64);
    for byte in digest {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

pub(crate) fn today_date() -> AppResult<NaiveDate> {
    NaiveDate::parse_from_str(&crate::services::crypto::business_date(), "%Y-%m-%d")
        .map_err(|_| AppError::Internal("The business date is invalid.".to_string()))
}

pub(crate) fn validate_mapping(parsed: &ParsedFile, request: &PreviewRequest) -> AppResult<()> {
    let mapping = &request.mapping;
    let indexes = [
        mapping.name,
        mapping.phone,
        mapping.guarantor,
        mapping.description,
        mapping.notes,
        mapping.opening_amount,
        mapping.opening_date,
        mapping.original_amount,
        mapping.debt_date,
        mapping.debt_key,
        mapping.payment_amount,
        mapping.payment_date,
        mapping.payment_method,
        mapping.payment_reference,
    ];
    let mut seen = HashSet::new();
    for index in indexes.into_iter().flatten() {
        if index >= parsed.headers.len() {
            return Err(AppError::Validation(
                "A selected column is outside the file's headers.".to_string(),
            ));
        }
        if !seen.insert(index) {
            return Err(AppError::Validation(
                "Each file column can be mapped to only one field.".to_string(),
            ));
        }
    }
    if mapping.name.is_none() {
        return Err(AppError::Validation(
            "Map a column to Customer name.".to_string(),
        ));
    }

    match request.method {
        ImportMethod::OpeningBalance => {
            if mapping.opening_amount.is_none() {
                return Err(AppError::Validation(
                    "Map a column to Opening amount.".to_string(),
                ));
            }
            if mapping.original_amount.is_some()
                || mapping.debt_date.is_some()
                || mapping.debt_key.is_some()
                || mapping.payment_amount.is_some()
                || mapping.payment_date.is_some()
                || mapping.payment_method.is_some()
                || mapping.payment_reference.is_some()
            {
                return Err(AppError::Validation(
                    "Opening balance imports cannot use known-history columns.".to_string(),
                ));
            }
            if mapping.opening_date.is_none() && request.opening_balance_date.is_none() {
                return Err(AppError::Validation(
                    "Enter an opening balance date or map an opening date column.".to_string(),
                ));
            }
            if let Some(date) = &request.opening_balance_date {
                parse_date(date, DateFormat::Iso, today_date()?).map_err(|_| {
                    AppError::Validation("Enter a valid opening balance date.".to_string())
                })?;
            }
        }
        ImportMethod::KnownHistory => {
            if mapping.original_amount.is_none() || mapping.debt_date.is_none() {
                return Err(AppError::Validation(
                    "Map columns to Original amount and Debt date.".to_string(),
                ));
            }
            if mapping.opening_amount.is_some() || mapping.opening_date.is_some() {
                return Err(AppError::Validation(
                    "Known-history imports cannot use opening balance columns.".to_string(),
                ));
            }
            if let Some(method) = &request.default_payment_method {
                parse_payment_method(method)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn build_records(
    parsed: &ParsedFile,
    request: &PreviewRequest,
) -> AppResult<BuildResult> {
    let today = today_date()?;
    match request.method {
        ImportMethod::OpeningBalance => build_opening_balances(parsed, request, today),
        ImportMethod::KnownHistory => build_known_history(parsed, request, today),
    }
}

fn build_opening_balances(
    parsed: &ParsedFile,
    request: &PreviewRequest,
    today: NaiveDate,
) -> AppResult<BuildResult> {
    let mapping = &request.mapping;
    let mut errors = Vec::new();
    let mut records = Vec::new();

    for row in blank_row_issues(parsed, &mut errors) {
        let mut row_errors = Vec::new();
        let name = cell_text(row, mapping.name)
            .map(|value| clean_name(&value))
            .unwrap_or_else(|| Err(AppError::Validation("Enter a name.".to_string())));
        let name = push_result(name, row, "name", &mut row_errors);
        let phone = clean_phone_cell(row, mapping.phone, &mut row_errors);
        let guarantor = clean_optional_cell(
            row,
            mapping.guarantor,
            MAX_NAME_LENGTH,
            "guarantor name",
            "guarantor",
            &mut row_errors,
        );
        let description = clean_optional_cell(
            row,
            mapping.description,
            MAX_DESCRIPTION_LENGTH,
            "description",
            "description",
            &mut row_errors,
        );
        let notes = clean_optional_cell(
            row,
            mapping.notes,
            MAX_NOTES_LENGTH,
            "notes",
            "notes",
            &mut row_errors,
        );
        let amount = cell_amount(
            row,
            mapping.opening_amount,
            "openingAmount",
            &mut row_errors,
        );
        let date = opening_date(row, request, mapping.opening_date, today, &mut row_errors);

        if !row_errors.is_empty() {
            errors.extend(row_errors);
            continue;
        }
        let (Some(name), Some(amount), Some(date)) = (name, amount, date) else {
            errors.push(issue(
                row,
                None,
                "incomplete_record",
                "Each opening balance needs a customer name, amount, and date.",
            ));
            continue;
        };
        let normalized_phone = phone.as_ref().map(|(_, normalized)| normalized.clone());
        let phone = phone.map(|(stored, _)| stored);
        let hash = hash_row(
            "v1-debt",
            &[
                &normalize_text(&name),
                normalized_phone.as_deref().unwrap_or(""),
                &amount.to_string(),
                &date,
                "",
            ],
        );
        records.push(RecordDraft {
            anchor_row: row.row_number,
            rows: vec![RowDraft {
                row_number: row.row_number,
                row_hash: hash,
                payment_index: None,
            }],
            name,
            phone,
            phone_normalized: normalized_phone,
            guarantor,
            description,
            notes,
            original_amount_cents: amount,
            debt_date: date,
            source_type: "opening_balance".to_string(),
            payments: Vec::new(),
        });
    }

    let mut seen_hashes: HashMap<String, u32> = HashMap::new();
    check_duplicate_hashes(&records, &mut errors, &mut seen_hashes);

    Ok(BuildResult { records, errors })
}

fn build_known_history(
    parsed: &ParsedFile,
    request: &PreviewRequest,
    today: NaiveDate,
) -> AppResult<BuildResult> {
    let mapping = &request.mapping;
    let mut errors = Vec::new();
    let rows = blank_row_issues(parsed, &mut errors);
    let mut records = Vec::new();

    if mapping.debt_key.is_some() {
        let mut groups: Vec<(String, Vec<&RawRow>)> = Vec::new();
        let mut group_indexes: HashMap<String, usize> = HashMap::new();
        for row in &rows {
            let key = cell_text(row, mapping.debt_key).unwrap_or_default();
            if key.trim().is_empty() {
                errors.push(issue(
                    row,
                    Some("debtKey"),
                    "blank_debt_key",
                    "Every row needs a debt key when the debt key column is mapped.",
                ));
                continue;
            }
            let normalized = normalize_text(&key);
            if let Some(index) = group_indexes.get(&normalized) {
                groups[*index].1.push(row);
            } else {
                group_indexes.insert(normalized.clone(), groups.len());
                groups.push((normalized, vec![row]));
            }
        }
        for (_, group) in groups {
            match build_keyed_group(&group, request, today) {
                Ok(record) => records.push(record),
                Err(mut group_errors) => errors.append(&mut group_errors),
            }
        }
    } else {
        for row in &rows {
            match build_single_history_row(row, request, today) {
                Ok(record) => records.push(record),
                Err(mut row_errors) => errors.append(&mut row_errors),
            }
        }
    }

    let mut seen_hashes: HashMap<String, u32> = HashMap::new();
    check_duplicate_hashes(&records, &mut errors, &mut seen_hashes);

    Ok(BuildResult { records, errors })
}

fn check_duplicate_hashes(
    records: &[RecordDraft],
    errors: &mut Vec<RowIssue>,
    seen_hashes: &mut HashMap<String, u32>,
) {
    for record in records {
        for row in &record.rows {
            if let Some(first) = seen_hashes.insert(row.row_hash.clone(), row.row_number) {
                errors.push(RowIssue {
                    row_number: row.row_number,
                    field: None,
                    code: "duplicate_row_in_file".to_string(),
                    message: format!(
                        "Row {} repeats the same record as row {first}.",
                        row.row_number
                    ),
                    raw_row: String::new(),
                });
            }
        }
    }
}

fn build_keyed_group(
    group: &[&RawRow],
    request: &PreviewRequest,
    today: NaiveDate,
) -> Result<RecordDraft, Vec<RowIssue>> {
    let mapping = &request.mapping;
    let anchor = group[0];
    let mut errors = Vec::new();

    let key = cell_text(anchor, mapping.debt_key).unwrap_or_default();
    let name = push_result(
        cell_text(anchor, mapping.name)
            .map(|value| clean_name(&value))
            .unwrap_or_else(|| Err(AppError::Validation("Enter a name.".to_string()))),
        anchor,
        "name",
        &mut errors,
    );
    let phone = clean_phone_cell(anchor, mapping.phone, &mut errors);
    let guarantor = clean_optional_cell(
        anchor,
        mapping.guarantor,
        MAX_NAME_LENGTH,
        "guarantor name",
        "guarantor",
        &mut errors,
    );
    let mut description = clean_optional_cell(
        anchor,
        mapping.description,
        MAX_DESCRIPTION_LENGTH,
        "description",
        "description",
        &mut errors,
    );
    let mut notes = clean_optional_cell(
        anchor,
        mapping.notes,
        MAX_NOTES_LENGTH,
        "notes",
        "notes",
        &mut errors,
    );
    let original = cell_amount(
        anchor,
        mapping.original_amount,
        "originalAmount",
        &mut errors,
    );
    let debt_date = cell_date(
        anchor,
        mapping.debt_date,
        "debtDate",
        request.date_format,
        today,
        &mut errors,
    );

    let normalized_phone = phone.as_ref().map(|(_, normalized)| normalized.clone());
    let phone = phone.map(|(stored, _)| stored);

    let mut payments = Vec::new();
    if has_payment_fields(group[0], request)
        && let Some(payment) =
            extract_payment(group[0], request, debt_date.as_deref(), today, &mut errors)
    {
        payments.push(payment);
    }

    for row in &group[1..] {
        if let Some(value) = cell_text(row, mapping.name) {
            match clean_name(&value) {
                Ok(value) => {
                    if let Some(anchor_name) = &name
                        && normalize_text(&value) != normalize_text(anchor_name)
                    {
                        errors.push(issue(
                            row,
                            Some("name"),
                            "conflicting_debt_field",
                            "This row's customer name does not match the first row of its debt key.",
                        ));
                    }
                }
                Err(error) => errors.push(error_issue(row, "name", error)),
            }
        }
        if let Some((_, digits)) = clean_phone_cell(row, mapping.phone, &mut errors)
            && normalized_phone.as_deref() != Some(digits.as_str())
        {
            errors.push(issue(
                row,
                Some("phone"),
                "conflicting_debt_field",
                "This row's phone does not match the first row of its debt key.",
            ));
        }
        if let Some(value) = cell_text(row, mapping.guarantor) {
            let matches_anchor = guarantor
                .as_deref()
                .is_some_and(|anchor| normalize_text(anchor) == normalize_text(&value));
            if !matches_anchor {
                errors.push(issue(
                    row,
                    Some("guarantor"),
                    "conflicting_debt_field",
                    "This row's guarantor does not match the first row of its debt key.",
                ));
            }
        }
        if let Some(value) =
            cell_amount_optional(row, mapping.original_amount, "originalAmount", &mut errors)
            && Some(value) != original
        {
            errors.push(issue(
                row,
                Some("originalAmount"),
                "conflicting_debt_field",
                "This row's original amount does not match the first row of its debt key.",
            ));
        }
        if let Some(value) = cell_date_optional(
            row,
            mapping.debt_date,
            "debtDate",
            request.date_format,
            today,
            &mut errors,
        ) && Some(&value) != debt_date.as_ref()
        {
            errors.push(issue(
                row,
                Some("debtDate"),
                "conflicting_debt_field",
                "This row's debt date does not match the first row of its debt key.",
            ));
        }
        if let Some(value) = cell_text(row, mapping.description) {
            if !value.trim().is_empty()
                && let Some(existing) = &description
                && existing != value.trim()
            {
                errors.push(issue(
                    row,
                    Some("description"),
                    "conflicting_debt_field",
                    "This row's description does not match the first row of its debt key.",
                ));
            } else if description.is_none() && !value.trim().is_empty() {
                description = Some(value.trim().to_string());
            }
        }
        if let Some(value) = cell_text(row, mapping.notes) {
            if !value.trim().is_empty()
                && let Some(existing) = &notes
                && existing != value.trim()
            {
                errors.push(issue(
                    row,
                    Some("notes"),
                    "conflicting_debt_field",
                    "This row's notes do not match the first row of its debt key.",
                ));
            } else if notes.is_none() && !value.trim().is_empty() {
                notes = Some(value.trim().to_string());
            }
        }

        let has_payment = has_payment_fields(row, request);
        if !has_payment {
            errors.push(issue(
                row,
                None,
                "missing_payment",
                "This row repeats a debt key but has no payment details.",
            ));
            continue;
        }
        if let Some(payment) =
            extract_payment(row, request, debt_date.as_deref(), today, &mut errors)
        {
            payments.push(payment);
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }
    let (Some(name), Some(original), Some(debt_date)) = (name, original, debt_date) else {
        return Err(vec![issue(
            anchor,
            None,
            "incomplete_record",
            "The first row of a debt key needs a customer name, original amount, and debt date.",
        )]);
    };

    payments.sort_by(|left, right| {
        left.payment_date
            .cmp(&right.payment_date)
            .then(left.row_number.cmp(&right.row_number))
    });
    let mut balance = original;
    for payment in &mut payments {
        if payment.amount_cents > balance {
            errors.push(RowIssue {
                row_number: payment.row_number,
                field: Some("paymentAmount".to_string()),
                code: "over_allocated".to_string(),
                message: format!(
                    "The payment is more than the remaining balance of {}.",
                    format_cents(balance)
                ),
                raw_row: String::new(),
            });
            continue;
        }
        payment.balance_before = balance;
        balance -= payment.amount_cents;
        payment.balance_after = balance;
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let debt_fields = [
        normalize_text(&name),
        normalized_phone.clone().unwrap_or_default(),
        original.to_string(),
        debt_date.clone(),
        normalize_text(&key),
    ];
    let mut row_drafts = Vec::new();
    for row in group {
        let payment_index = payments
            .iter()
            .position(|payment| payment.row_number == row.row_number);
        let hash = if let Some(index) = payment_index {
            let payment = &payments[index];
            let fields = debt_identity_with_payment(&debt_fields, payment);
            let kind = if row.row_number == anchor.row_number {
                "v1-debt-payment"
            } else {
                "v1-payment"
            };
            hash_row(kind, &fields)
        } else {
            hash_row("v1-debt", &debt_fields)
        };
        row_drafts.push(RowDraft {
            row_number: row.row_number,
            row_hash: hash,
            payment_index,
        });
    }

    Ok(RecordDraft {
        anchor_row: anchor.row_number,
        rows: row_drafts,
        name,
        phone,
        phone_normalized: normalized_phone,
        guarantor,
        description,
        notes,
        original_amount_cents: original,
        debt_date,
        source_type: "imported".to_string(),
        payments,
    })
}

fn build_single_history_row(
    row: &RawRow,
    request: &PreviewRequest,
    today: NaiveDate,
) -> Result<RecordDraft, Vec<RowIssue>> {
    let mapping = &request.mapping;
    let mut errors = Vec::new();
    let name = push_result(
        cell_text(row, mapping.name)
            .map(|value| clean_name(&value))
            .unwrap_or_else(|| Err(AppError::Validation("Enter a name.".to_string()))),
        row,
        "name",
        &mut errors,
    );
    let phone = clean_phone_cell(row, mapping.phone, &mut errors);
    let guarantor = clean_optional_cell(
        row,
        mapping.guarantor,
        MAX_NAME_LENGTH,
        "guarantor name",
        "guarantor",
        &mut errors,
    );
    let description = clean_optional_cell(
        row,
        mapping.description,
        MAX_DESCRIPTION_LENGTH,
        "description",
        "description",
        &mut errors,
    );
    let notes = clean_optional_cell(
        row,
        mapping.notes,
        MAX_NOTES_LENGTH,
        "notes",
        "notes",
        &mut errors,
    );
    let original = cell_amount(row, mapping.original_amount, "originalAmount", &mut errors);
    let debt_date = cell_date(
        row,
        mapping.debt_date,
        "debtDate",
        request.date_format,
        today,
        &mut errors,
    );

    let normalized_phone = phone.as_ref().map(|(_, normalized)| normalized.clone());
    let phone = phone.map(|(stored, _)| stored);

    let mut payments = Vec::new();
    if has_payment_fields(row, request)
        && let Some(payment) =
            extract_payment(row, request, debt_date.as_deref(), today, &mut errors)
    {
        payments.push(payment);
    }

    if !errors.is_empty() {
        return Err(errors);
    }
    let (Some(name), Some(original), Some(debt_date)) = (name, original, debt_date) else {
        return Err(vec![issue(
            row,
            None,
            "incomplete_record",
            "Each row needs a customer name, original amount, and debt date.",
        )]);
    };

    let debt_fields = [
        normalize_text(&name),
        normalized_phone.clone().unwrap_or_default(),
        original.to_string(),
        debt_date.clone(),
        String::new(),
    ];
    let mut row_drafts = vec![RowDraft {
        row_number: row.row_number,
        row_hash: String::new(),
        payment_index: None,
    }];
    if let Some(payment) = payments.first_mut() {
        if payment.amount_cents > original {
            return Err(vec![RowIssue {
                row_number: payment.row_number,
                field: Some("paymentAmount".to_string()),
                code: "over_allocated".to_string(),
                message: format!(
                    "The payment is more than the remaining balance of {}.",
                    format_cents(original)
                ),
                raw_row: String::new(),
            }]);
        }
        payment.balance_before = original;
        payment.balance_after = original - payment.amount_cents;
        row_drafts[0].row_hash = hash_row(
            "v1-debt-payment",
            &debt_identity_with_payment(&debt_fields, payment),
        );
        row_drafts[0].payment_index = Some(0);
    } else {
        row_drafts[0].row_hash = hash_row("v1-debt", &debt_fields);
    }

    Ok(RecordDraft {
        anchor_row: row.row_number,
        rows: row_drafts,
        name,
        phone,
        phone_normalized: normalized_phone,
        guarantor,
        description,
        notes,
        original_amount_cents: original,
        debt_date,
        source_type: "imported".to_string(),
        payments,
    })
}

fn debt_identity_with_payment(debt_fields: &[String; 5], payment: &PaymentDraft) -> Vec<String> {
    let mut fields = debt_fields.to_vec();
    fields.push(payment.payment_date.clone());
    fields.push(payment.amount_cents.to_string());
    fields.push(payment.method.clone());
    fields.push(normalize_text(payment.reference.as_deref().unwrap_or("")));
    fields
}

fn extract_payment(
    row: &RawRow,
    request: &PreviewRequest,
    debt_date: Option<&str>,
    today: NaiveDate,
    errors: &mut Vec<RowIssue>,
) -> Option<PaymentDraft> {
    let mapping = &request.mapping;
    let amount = cell_amount(row, mapping.payment_amount, "paymentAmount", errors);
    let date = cell_date(
        row,
        mapping.payment_date,
        "paymentDate",
        request.date_format,
        today,
        errors,
    );
    let method_text = cell_text(row, mapping.payment_method);
    let method = match method_text {
        Some(value) => match parse_payment_method(&value) {
            Ok(method) => Some(method),
            Err(error) => {
                errors.push(error_issue(row, "paymentMethod", error));
                None
            }
        },
        None => match &request.default_payment_method {
            Some(method) => parse_payment_method(method).ok(),
            None => {
                errors.push(issue(
                    row,
                    Some("paymentMethod"),
                    "missing_payment_method",
                    "This payment needs a method or an import default method.",
                ));
                None
            }
        },
    };
    let reference = match clean_optional_text(
        cell_text(row, mapping.payment_reference).as_deref(),
        MAX_REFERENCE_LENGTH,
        "payment reference",
    ) {
        Ok(value) => value,
        Err(error) => {
            errors.push(error_issue(row, "paymentReference", error));
            None
        }
    };

    if method.as_deref() == Some("other") && reference.is_none() {
        errors.push(issue(
            row,
            Some("paymentReference"),
            "missing_reference",
            "The other payment method needs a reference.",
        ));
    }
    if let (Some(date), Some(debt_date)) = (date.as_deref(), debt_date)
        && let (Ok(date), Ok(debt_date)) = (
            NaiveDate::parse_from_str(date, "%Y-%m-%d"),
            NaiveDate::parse_from_str(debt_date, "%Y-%m-%d"),
        )
        && date < debt_date
    {
        errors.push(issue(
            row,
            Some("paymentDate"),
            "payment_before_debt",
            "The payment date cannot be before the debt date.",
        ));
    }

    match (amount, date, method) {
        (Some(amount), Some(payment_date), Some(method)) => Some(PaymentDraft {
            row_number: row.row_number,
            amount_cents: amount,
            payment_date,
            method,
            reference,
            balance_before: 0,
            balance_after: 0,
        }),
        _ => None,
    }
}

fn has_payment_fields(row: &RawRow, request: &PreviewRequest) -> bool {
    let mapping = &request.mapping;
    [
        mapping.payment_amount,
        mapping.payment_date,
        mapping.payment_method,
        mapping.payment_reference,
    ]
    .into_iter()
    .flatten()
    .any(|index| {
        row.cells
            .get(index)
            .map(|cell| !cell.is_blank())
            .unwrap_or(false)
    })
}

fn opening_date(
    row: &RawRow,
    request: &PreviewRequest,
    mapping: Option<usize>,
    today: NaiveDate,
    errors: &mut Vec<RowIssue>,
) -> Option<String> {
    if let Some(index) = mapping
        && let Some(cell) = row.cells.get(index)
        && !cell.is_blank()
    {
        return cell_date_of(row, cell, "openingDate", request.date_format, today, errors);
    }
    match request.opening_balance_date.as_deref() {
        Some(value) => match parse_date(value, DateFormat::Iso, today) {
            Ok(date) => Some(date),
            Err(error) => {
                errors.push(error_issue(row, "openingDate", error));
                None
            }
        },
        None => {
            errors.push(issue(
                row,
                Some("openingDate"),
                "missing_date",
                "Enter an opening date.",
            ));
            None
        }
    }
}

fn cell_text(row: &RawRow, mapping: Option<usize>) -> Option<String> {
    mapping
        .and_then(|index| row.cells.get(index))
        .and_then(|cell| cell.text())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn cell_amount(
    row: &RawRow,
    mapping: Option<usize>,
    field: &str,
    errors: &mut Vec<RowIssue>,
) -> Option<i64> {
    let cell = mapping.and_then(|index| row.cells.get(index));
    match cell {
        Some(Cell::Number(value)) => match parse_number_cents(*value) {
            Ok(cents) => Some(cents),
            Err(error) => {
                errors.push(error_issue(row, field, error));
                None
            }
        },
        Some(Cell::Text(value)) if !value.trim().is_empty() => match parse_amount_cents(value) {
            Ok(cents) => Some(cents),
            Err(error) => {
                errors.push(error_issue(row, field, error));
                None
            }
        },
        Some(Cell::Error(error)) => {
            errors.push(issue(
                row,
                Some(field),
                "excel_error_cell",
                &format!("The cell contains an Excel error: {error}."),
            ));
            None
        }
        _ => {
            errors.push(issue(
                row,
                Some(field),
                "missing_amount",
                "Enter an amount.",
            ));
            None
        }
    }
}

fn cell_amount_optional(
    row: &RawRow,
    mapping: Option<usize>,
    field: &str,
    errors: &mut Vec<RowIssue>,
) -> Option<i64> {
    let cell = mapping.and_then(|index| row.cells.get(index));
    if cell.map(Cell::is_blank).unwrap_or(true) {
        return None;
    }
    cell_amount(row, mapping, field, errors)
}

fn cell_date(
    row: &RawRow,
    mapping: Option<usize>,
    field: &str,
    format: DateFormat,
    today: NaiveDate,
    errors: &mut Vec<RowIssue>,
) -> Option<String> {
    let cell = mapping.and_then(|index| row.cells.get(index));
    match cell {
        Some(cell) => cell_date_of(row, cell, field, format, today, errors),
        None => {
            errors.push(issue(row, Some(field), "missing_date", "Enter a date."));
            None
        }
    }
}

fn cell_date_optional(
    row: &RawRow,
    mapping: Option<usize>,
    field: &str,
    format: DateFormat,
    today: NaiveDate,
    errors: &mut Vec<RowIssue>,
) -> Option<String> {
    let cell = mapping.and_then(|index| row.cells.get(index));
    if cell.map(Cell::is_blank).unwrap_or(true) {
        return None;
    }
    cell.and_then(|cell| cell_date_of(row, cell, field, format, today, errors))
}

fn cell_date_of(
    row: &RawRow,
    cell: &Cell,
    field: &str,
    format: DateFormat,
    today: NaiveDate,
    errors: &mut Vec<RowIssue>,
) -> Option<String> {
    match cell {
        Cell::Date(value) => match check_date_range(*value, today) {
            Ok(()) => Some(value.format("%Y-%m-%d").to_string()),
            Err(error) => {
                errors.push(error_issue(row, field, error));
                None
            }
        },
        Cell::Text(value) if !value.trim().is_empty() => match parse_date(value, format, today) {
            Ok(date) => Some(date),
            Err(error) => {
                errors.push(error_issue(row, field, error));
                None
            }
        },
        Cell::Error(error) => {
            errors.push(issue(
                row,
                Some(field),
                "excel_error_cell",
                &format!("The cell contains an Excel error: {error}."),
            ));
            None
        }
        _ => {
            errors.push(issue(row, Some(field), "missing_date", "Enter a date."));
            None
        }
    }
}

fn clean_phone_cell(
    row: &RawRow,
    mapping: Option<usize>,
    errors: &mut Vec<RowIssue>,
) -> Option<(String, String)> {
    let value = cell_text(row, mapping)?;
    match contacts::clean_phone(Some(value)) {
        Ok((Some(stored), Some(normalized))) => Some((stored, normalized)),
        Ok(_) => None,
        Err(error) => {
            errors.push(error_issue(row, "phone", error));
            None
        }
    }
}

fn clean_optional_cell(
    row: &RawRow,
    mapping: Option<usize>,
    max: usize,
    label: &str,
    field: &str,
    errors: &mut Vec<RowIssue>,
) -> Option<String> {
    let value = cell_text(row, mapping)?;
    match clean_optional_text(Some(&value), max, label) {
        Ok(value) => value,
        Err(error) => {
            errors.push(error_issue(row, field, error));
            None
        }
    }
}

fn blank_row_issues<'a>(parsed: &'a ParsedFile, errors: &mut Vec<RowIssue>) -> Vec<&'a RawRow> {
    let last_non_blank = parsed.rows.iter().rposition(|row| !row.is_blank());
    let mut rows = Vec::new();
    for (index, row) in parsed.rows.iter().enumerate() {
        if row.is_blank() {
            if Some(index) < last_non_blank {
                errors.push(issue(
                    row,
                    None,
                    "empty_row",
                    "This row is empty but appears before the last data row.",
                ));
            }
            continue;
        }
        rows.push(row);
    }
    rows
}

fn push_result<T>(
    result: AppResult<T>,
    row: &RawRow,
    field: &str,
    errors: &mut Vec<RowIssue>,
) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            errors.push(error_issue(row, field, error));
            None
        }
    }
}

fn error_issue(row: &RawRow, field: &str, error: AppError) -> RowIssue {
    let message = match error {
        AppError::Validation(message) => message,
        other => other.to_string(),
    };
    issue(row, Some(field), "invalid_value", &message)
}

fn issue(row: &RawRow, field: Option<&str>, code: &str, message: &str) -> RowIssue {
    RowIssue {
        row_number: row.row_number,
        field: field.map(str::to_string),
        code: code.to_string(),
        message: message.to_string(),
        raw_row: row.raw_text(),
    }
}

pub(crate) fn preview_payment(payment: &PaymentDraft) -> PreviewPayment {
    PreviewPayment {
        row_number: payment.row_number,
        payment_date: payment.payment_date.clone(),
        amount_cents: payment.amount_cents,
        method: payment.method.clone(),
        reference: payment.reference.clone(),
    }
}

pub(crate) fn preview_record(
    record: &RecordDraft,
    customer_match: CustomerMatch,
    warning_keys: Vec<String>,
) -> PreviewRecord {
    PreviewRecord {
        row_number: record.anchor_row,
        row_numbers: record.rows.iter().map(|row| row.row_number).collect(),
        name: record.name.clone(),
        phone: record.phone.clone(),
        guarantor: record.guarantor.clone(),
        description: record.description.clone(),
        notes: record.notes.clone(),
        original_amount_cents: record.original_amount_cents,
        debt_date: record.debt_date.clone(),
        outstanding_cents: record.original_amount_cents
            - record
                .payments
                .iter()
                .map(|payment| payment.amount_cents)
                .sum::<i64>(),
        payments: record.payments.iter().map(preview_payment).collect(),
        customer_match,
        warning_keys,
    }
}

pub(crate) fn format_cents(cents: i64) -> String {
    let dollars = cents / 100;
    let cents = cents.abs() % 100;
    format!("${dollars}.{cents:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 15).expect("date")
    }

    #[test]
    fn amount_accepts_currency_and_up_to_two_decimals() {
        assert_eq!(parse_amount_cents("752").unwrap(), 75_200);
        assert_eq!(parse_amount_cents("$1,493.00").unwrap(), 149_300);
        assert_eq!(parse_amount_cents("1493.5").unwrap(), 149_350);
    }

    #[test]
    fn amount_rejects_zero_negative_malformed_and_excess_decimals() {
        for value in ["0", "-5", "1.234", "1,49,3", "abc", "", "100000000.01"] {
            assert!(parse_amount_cents(value).is_err(), "{value}");
        }
    }

    #[test]
    fn dates_use_the_selected_format_and_reject_invalid_or_future() {
        let today = today();
        assert_eq!(
            parse_date("2024-01-15", DateFormat::Iso, today).unwrap(),
            "2024-01-15"
        );
        assert_eq!(
            parse_date("15/01/2024", DateFormat::Dmy, today).unwrap(),
            "2024-01-15"
        );
        assert_eq!(
            parse_date("01/15/2024", DateFormat::Mdy, today).unwrap(),
            "2024-01-15"
        );
        assert!(parse_date("2025-02-30", DateFormat::Iso, today).is_err());
        assert!(parse_date("2026-12-16", DateFormat::Iso, today).is_err());
        assert!(parse_date("1899-12-31", DateFormat::Iso, today).is_err());
    }

    #[test]
    fn payment_methods_normalize_labels_and_reject_unknown() {
        assert_eq!(parse_payment_method("EVC Plus").unwrap(), "evc_plus");
        assert_eq!(
            parse_payment_method("bank transfer").unwrap(),
            "bank_transfer"
        );
        assert_eq!(
            parse_payment_method("Premier-Wallet").unwrap(),
            "premier_wallet"
        );
        assert!(parse_payment_method("cheque").is_err());
    }

    #[test]
    fn hashes_are_stable_across_case_spacing_and_phone_formatting() {
        let left = hash_row("v1-debt", &["Test A", "610000001", "100", "2024-01-15", ""]);
        let right = hash_row(
            "v1-debt",
            &["  test   a ", "610000001", "100", "2024-01-15", ""],
        );
        assert_eq!(left, right);
    }

    #[test]
    fn hashes_change_with_amount_or_date() {
        let base = hash_row("v1-debt", &["Test A", "", "100", "2024-01-15", ""]);
        let amount = hash_row("v1-debt", &["Test A", "", "101", "2024-01-15", ""]);
        let date = hash_row("v1-debt", &["Test A", "", "100", "2024-01-16", ""]);
        assert_ne!(base, amount);
        assert_ne!(base, date);
    }
}
