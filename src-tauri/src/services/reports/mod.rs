mod export;
pub(crate) mod queries;
mod statement;

pub use export::{export_csv, export_excel, save_pdf};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::auth::{self, SecurityState};
use crate::services::crypto;

use self::queries::{DebtReport, DebtRow};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    Outstanding,
    Collections,
    PaymentMethods,
    Overdue,
    Partial,
    Paid,
    ImportBatches,
    Statement,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportRequest {
    pub kind: ReportKind,
    pub from: Option<String>,
    pub to: Option<String>,
    pub customer_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportCell {
    pub text: String,
    pub money_cents: Option<i64>,
    pub href: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReportColumn {
    pub key: &'static str,
    pub label: &'static str,
    pub money: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementHeader {
    pub customer_name: String,
    pub opening_cents: i64,
    pub closing_cents: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportFilters {
    pub from: Option<String>,
    pub to: Option<String>,
    pub customer_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportData {
    pub kind: ReportKind,
    pub title: &'static str,
    pub columns: Vec<ReportColumn>,
    pub rows: Vec<Vec<ReportCell>>,
    pub totals: Vec<Option<i64>>,
    pub filters: ReportFilters,
    pub statement: Option<StatementHeader>,
}

pub fn money_label(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let absolute = cents.unsigned_abs();
    let dollars = (absolute / 100).to_string();
    let remainder = absolute % 100;
    let mut grouped = String::with_capacity(dollars.len() + dollars.len() / 3);
    for (index, digit) in dollars.chars().enumerate() {
        if index > 0 && (dollars.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{sign}${grouped}.{remainder:02}")
}

pub(crate) fn text_cell(text: impl Into<String>) -> ReportCell {
    ReportCell {
        text: text.into(),
        money_cents: None,
        href: None,
    }
}

pub(crate) fn linked_text_cell(text: impl Into<String>, href: String) -> ReportCell {
    ReportCell {
        text: text.into(),
        money_cents: None,
        href: Some(href),
    }
}

pub(crate) fn money_cell(cents: i64) -> ReportCell {
    ReportCell {
        text: money_label(cents),
        money_cents: Some(cents),
        href: None,
    }
}

pub(crate) fn totals_for(columns: &[ReportColumn], rows: &[Vec<ReportCell>]) -> Vec<Option<i64>> {
    columns
        .iter()
        .enumerate()
        .map(|(index, column)| {
            column.money.then(|| {
                rows.iter()
                    .map(|row| row[index].money_cents.unwrap_or(0))
                    .sum()
            })
        })
        .collect()
}

pub(crate) fn filters_from(request: &ReportRequest) -> ReportFilters {
    ReportFilters {
        from: request.from.clone(),
        to: request.to.clone(),
        customer_id: request.customer_id.clone(),
    }
}

pub async fn get(
    db: &Database,
    state: &SecurityState,
    request: &ReportRequest,
) -> AppResult<ReportData> {
    auth::require_session(db, state).await?;
    let (from, to) = parse_date_range(request.from.as_deref(), request.to.as_deref())?;
    match request.kind {
        ReportKind::Outstanding | ReportKind::Partial | ReportKind::Paid => {
            let (report, rows) = match request.kind {
                ReportKind::Outstanding => (
                    DebtReport::Outstanding,
                    queries::debt_rows(db, DebtReport::Outstanding, from, to).await?,
                ),
                ReportKind::Partial => (
                    DebtReport::Partial,
                    queries::debt_rows(db, DebtReport::Partial, from, to).await?,
                ),
                _ => (
                    DebtReport::Paid,
                    queries::debt_rows(db, DebtReport::Paid, from, to).await?,
                ),
            };
            Ok(debt_report(report, rows, filters_from(request)))
        }
        ReportKind::Collections => {
            let rows = queries::collection_rows(db, from, to).await?;
            Ok(collections_report(rows, filters_from(request)))
        }
        ReportKind::PaymentMethods => {
            let rows = queries::method_rows(db, from, to).await?;
            Ok(payment_methods_report(rows, filters_from(request)))
        }
        ReportKind::Overdue => {
            let today = crypto::business_date();
            let rows = queries::overdue_rows(db, &today, from, to).await?;
            Ok(overdue_report(rows, &today, filters_from(request)))
        }
        ReportKind::ImportBatches => {
            let rows = queries::import_batch_rows(db).await?;
            Ok(import_batches_report(rows, filters_from(request)))
        }
        ReportKind::Statement => statement::statement(db, request, from, to).await,
    }
}

fn collections_report(rows: Vec<queries::CollectionRow>, filters: ReportFilters) -> ReportData {
    let columns = vec![
        text_column("payment_date", "Date"),
        text_column("customer", "Customer"),
        text_column("method", "Method"),
        text_column("reference", "Reference"),
        text_column("receipt", "Receipt"),
        text_column("source", "Source"),
        money_column("amount", "Amount"),
    ];
    let rows = rows
        .iter()
        .map(|row| {
            vec![
                text_cell(row.payment_date.clone()),
                linked_text_cell(row.customer_name.clone(), format!("#/payments/{}", row.id)),
                text_cell(queries::method_label(&row.method)),
                text_cell(row.reference.clone().unwrap_or_default()),
                text_cell(row.receipt_number.clone().unwrap_or_default()),
                text_cell(if row.source_type == "new" {
                    String::new()
                } else {
                    "Imported".to_string()
                }),
                money_cell(row.amount_cents),
            ]
        })
        .collect::<Vec<_>>();
    let totals = totals_for(&columns, &rows);
    ReportData {
        kind: ReportKind::Collections,
        title: "Collections",
        columns,
        rows,
        totals,
        filters,
        statement: None,
    }
}

fn payment_methods_report(rows: Vec<queries::MethodRow>, filters: ReportFilters) -> ReportData {
    let columns = vec![
        text_column("method", "Method"),
        text_column("payments", "Payments"),
        money_column("amount", "Amount"),
    ];
    let rows = rows
        .iter()
        .map(|row| {
            vec![
                text_cell(queries::method_label(&row.method)),
                text_cell(row.count.to_string()),
                money_cell(row.amount_cents),
            ]
        })
        .collect::<Vec<_>>();
    let total_count: i64 = rows
        .iter()
        .map(|row| row[1].text.parse::<i64>().unwrap_or(0))
        .sum();
    let total_amount: i64 = rows.iter().map(|row| row[2].money_cents.unwrap_or(0)).sum();
    ReportData {
        kind: ReportKind::PaymentMethods,
        title: "Payment methods",
        columns,
        rows,
        totals: vec![None, Some(total_count), Some(total_amount)],
        filters,
        statement: None,
    }
}

fn overdue_report(rows: Vec<DebtRow>, today: &str, filters: ReportFilters) -> ReportData {
    let columns = vec![
        text_column("customer", "Customer"),
        text_column("debt_date", "Debt date"),
        text_column("due_date", "Due date"),
        text_column("days_overdue", "Days overdue"),
        money_column("outstanding", "Outstanding"),
    ];
    let rows = rows
        .iter()
        .map(|row| {
            vec![
                linked_text_cell(
                    row.customer_name.clone(),
                    format!("#/customers/{}", row.customer_id),
                ),
                text_cell(row.debt_date.clone()),
                text_cell(row.due_date.clone().unwrap_or_default()),
                text_cell(
                    days_between(today, row.due_date.as_deref().unwrap_or_default()).to_string(),
                ),
                money_cell(row.outstanding_cents),
            ]
        })
        .collect::<Vec<_>>();
    let totals = totals_for(&columns, &rows);
    ReportData {
        kind: ReportKind::Overdue,
        title: "Overdue debts",
        columns,
        rows,
        totals,
        filters,
        statement: None,
    }
}

fn days_between(today: &str, due: &str) -> i64 {
    match (
        NaiveDate::parse_from_str(today, "%Y-%m-%d"),
        NaiveDate::parse_from_str(due, "%Y-%m-%d"),
    ) {
        (Ok(today), Ok(due)) => (today - due).num_days(),
        _ => 0,
    }
}

fn import_batches_report(rows: Vec<queries::ImportBatchRow>, filters: ReportFilters) -> ReportData {
    let columns = vec![
        text_column("import_date", "Import date"),
        text_column("file", "File"),
        text_column("method", "Method"),
        text_column("rows", "Rows"),
        money_column("original", "Original"),
        money_column("payments", "Payments"),
        money_column("outstanding", "Outstanding"),
    ];
    let rows = rows
        .iter()
        .map(|row| {
            vec![
                text_cell(row.import_date.clone()),
                text_cell(row.file_name.clone()),
                text_cell(queries::import_method_label(&row.method)),
                text_cell(row.rows_imported.to_string()),
                money_cell(row.original_cents),
                money_cell(row.payment_cents),
                money_cell(row.outstanding_cents),
            ]
        })
        .collect::<Vec<_>>();
    let total_rows: i64 = rows
        .iter()
        .map(|row| row[3].text.parse::<i64>().unwrap_or(0))
        .sum();
    let total_original: i64 = rows.iter().map(|row| row[4].money_cents.unwrap_or(0)).sum();
    let total_payments: i64 = rows.iter().map(|row| row[5].money_cents.unwrap_or(0)).sum();
    let total_outstanding: i64 = rows.iter().map(|row| row[6].money_cents.unwrap_or(0)).sum();
    ReportData {
        kind: ReportKind::ImportBatches,
        title: "Import batches (imported records)",
        columns,
        rows,
        totals: vec![
            None,
            None,
            None,
            Some(total_rows),
            Some(total_original),
            Some(total_payments),
            Some(total_outstanding),
        ],
        filters,
        statement: None,
    }
}

fn debt_report(kind: DebtReport, rows: Vec<DebtRow>, filters: ReportFilters) -> ReportData {
    let (title, columns, rows) = match kind {
        DebtReport::Outstanding => (
            "Outstanding balances",
            vec![
                text_column("customer", "Customer"),
                text_column("debt_date", "Debt date"),
                text_column("due_date", "Due date"),
                text_column("description", "Description"),
                money_column("charged", "Charged"),
                money_column("paid", "Paid"),
                money_column("outstanding", "Outstanding"),
                text_column("status", "Status"),
            ],
            rows.iter()
                .map(|row| {
                    vec![
                        linked_text_cell(
                            row.customer_name.clone(),
                            format!("#/customers/{}", row.customer_id),
                        ),
                        text_cell(row.debt_date.clone()),
                        text_cell(row.due_date.clone().unwrap_or_default()),
                        text_cell(row.description.clone().unwrap_or_default()),
                        money_cell(row.charged_cents),
                        money_cell(row.paid_cents),
                        money_cell(row.outstanding_cents),
                        text_cell(status_label(row.status.as_str(), row.outstanding_cents)),
                    ]
                })
                .collect::<Vec<_>>(),
        ),
        DebtReport::Partial | DebtReport::Paid => (
            if kind == DebtReport::Partial {
                "Partial debts"
            } else {
                "Paid debts"
            },
            vec![
                text_column("customer", "Customer"),
                text_column("debt_date", "Debt date"),
                text_column("description", "Description"),
                money_column("charged", "Charged"),
                money_column("paid", "Paid"),
                money_column("outstanding", "Outstanding"),
            ],
            rows.iter()
                .map(|row| {
                    vec![
                        linked_text_cell(
                            row.customer_name.clone(),
                            format!("#/customers/{}", row.customer_id),
                        ),
                        text_cell(row.debt_date.clone()),
                        text_cell(row.description.clone().unwrap_or_default()),
                        money_cell(row.charged_cents),
                        money_cell(row.paid_cents),
                        money_cell(row.outstanding_cents),
                    ]
                })
                .collect::<Vec<_>>(),
        ),
    };
    let totals = totals_for(&columns, &rows);
    ReportData {
        kind: match kind {
            DebtReport::Outstanding => ReportKind::Outstanding,
            DebtReport::Partial => ReportKind::Partial,
            DebtReport::Paid => ReportKind::Paid,
        },
        title,
        columns,
        rows,
        totals,
        filters,
        statement: None,
    }
}

fn text_column(key: &'static str, label: &'static str) -> ReportColumn {
    ReportColumn {
        key,
        label,
        money: false,
    }
}

fn money_column(key: &'static str, label: &'static str) -> ReportColumn {
    ReportColumn {
        key,
        label,
        money: true,
    }
}

fn status_label(status: &str, outstanding_cents: i64) -> &'static str {
    match status {
        "paid" => "Paid",
        "cancelled" => "Cancelled",
        "active" if outstanding_cents == 0 => "Paid",
        "active" => "Active",
        _ => "Unknown",
    }
}

pub(crate) fn parse_date_range(
    from: Option<&str>,
    to: Option<&str>,
) -> AppResult<(Option<NaiveDate>, Option<NaiveDate>)> {
    let from = from.map(parse_date).transpose()?;
    let to = to.map(parse_date).transpose()?;
    if let (Some(from), Some(to)) = (from, to) {
        if from > to {
            return Err(AppError::Validation(
                "The start date must be on or before the end date.".to_string(),
            ));
        }
    }
    Ok((from, to))
}

fn parse_date(value: &str) -> AppResult<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| AppError::Validation("Enter dates as YYYY-MM-DD.".to_string()))
}
