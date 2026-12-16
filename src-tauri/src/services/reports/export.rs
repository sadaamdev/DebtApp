use std::path::Path;

use rust_xlsxwriter::{Format, Workbook, XlsxError};

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::auth::{self, SecurityState};

use super::{ReportData, ReportRequest, get, money_label};

const MAX_PDF_BYTES: usize = 10 * 1024 * 1024;
const EXCEL_MONEY_FORMAT: &str = "#,##0.00";

pub async fn export_csv(
    db: &Database,
    state: &SecurityState,
    request: &ReportRequest,
    path: &str,
) -> AppResult<usize> {
    require_extension(path, "csv", "Choose a .csv file for the export.")?;
    let report = get(db, state, request).await?;
    let mut output = Vec::new();
    output.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    {
        let mut writer = csv::WriterBuilder::new()
            .flexible(true)
            .from_writer(&mut output);
        writer.write_record([report.title]).map_err(csv_error)?;
        writer
            .write_record(filter_cells(&report))
            .map_err(csv_error)?;
        writer
            .write_record(report.columns.iter().map(|column| column.label))
            .map_err(csv_error)?;
        for row in &report.rows {
            writer
                .write_record(row.iter().map(|cell| cell.text.as_str()))
                .map_err(csv_error)?;
        }
        writer
            .write_record(totals_cells(&report))
            .map_err(csv_error)?;
        if let Some(header) = &report.statement {
            writer
                .write_record(Vec::<String>::new())
                .map_err(csv_error)?;
            writer
                .write_record(["Opening", money_label(header.opening_cents).as_str()])
                .map_err(csv_error)?;
            writer
                .write_record(["Closing", money_label(header.closing_cents).as_str()])
                .map_err(csv_error)?;
        }
        writer
            .flush()
            .map_err(|error| AppError::Internal(format!("Unable to write the export: {error}")))?;
    }
    std::fs::write(path, &output)
        .map_err(|error| AppError::Internal(format!("Unable to save the export: {error}")))?;
    Ok(report.rows.len())
}

pub async fn export_excel(
    db: &Database,
    state: &SecurityState,
    request: &ReportRequest,
    path: &str,
) -> AppResult<usize> {
    require_extension(path, "xlsx", "Choose a .xlsx file for the export.")?;
    let report = get(db, state, request).await?;
    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    worksheet
        .set_name(sheet_name(report.title))
        .map_err(excel_error)?;
    let money_format = Format::new().set_num_format(EXCEL_MONEY_FORMAT);

    worksheet
        .write_string(0, 0, report.title)
        .map_err(excel_error)?;
    for (index, value) in filter_cells(&report).iter().enumerate() {
        if !value.is_empty() {
            worksheet
                .write_string(1, index as u16, value)
                .map_err(excel_error)?;
        }
    }
    for (index, column) in report.columns.iter().enumerate() {
        worksheet
            .write_string(2, index as u16, column.label)
            .map_err(excel_error)?;
    }
    for (row_index, row) in report.rows.iter().enumerate() {
        let excel_row = (row_index + 3) as u32;
        for (column_index, cell) in row.iter().enumerate() {
            let excel_column = column_index as u16;
            match cell.money_cents {
                Some(cents) => {
                    worksheet
                        .write_number_with_format(
                            excel_row,
                            excel_column,
                            cents as f64 / 100.0,
                            &money_format,
                        )
                        .map_err(excel_error)?;
                }
                None => {
                    worksheet
                        .write_string(excel_row, excel_column, &cell.text)
                        .map_err(excel_error)?;
                }
            }
        }
    }

    let totals_row = (report.rows.len() + 3) as u32;
    worksheet
        .write_string(totals_row, 0, "Totals")
        .map_err(excel_error)?;
    for (index, total) in report.totals.iter().enumerate() {
        if index == 0 {
            continue;
        }
        if let Some(value) = total {
            let excel_column = index as u16;
            if report.columns[index].money {
                worksheet
                    .write_number_with_format(
                        totals_row,
                        excel_column,
                        *value as f64 / 100.0,
                        &money_format,
                    )
                    .map_err(excel_error)?;
            } else {
                worksheet
                    .write_number(totals_row, excel_column, *value as f64)
                    .map_err(excel_error)?;
            }
        }
    }

    if let Some(header) = &report.statement {
        let opening_row = totals_row + 2;
        worksheet
            .write_string(opening_row, 0, "Opening")
            .map_err(excel_error)?;
        worksheet
            .write_number_with_format(
                opening_row,
                1,
                header.opening_cents as f64 / 100.0,
                &money_format,
            )
            .map_err(excel_error)?;
        worksheet
            .write_string(opening_row + 1, 0, "Closing")
            .map_err(excel_error)?;
        worksheet
            .write_number_with_format(
                opening_row + 1,
                1,
                header.closing_cents as f64 / 100.0,
                &money_format,
            )
            .map_err(excel_error)?;
    }

    workbook
        .save(path)
        .map_err(|error| AppError::Internal(format!("Unable to save the export: {error}")))?;
    Ok(report.rows.len())
}

pub async fn save_pdf(
    db: &Database,
    state: &SecurityState,
    path: &str,
    pdf_base64: &str,
) -> AppResult<String> {
    require_extension(path, "pdf", "Choose a .pdf file for the report.")?;
    auth::require_session(db, state).await?;
    let bytes = crate::services::crypto::base64_decode(pdf_base64)
        .map_err(|_| AppError::Validation("The report PDF is invalid.".to_string()))?;
    if !bytes.starts_with(b"%PDF-") || bytes.len() > MAX_PDF_BYTES {
        return Err(AppError::Validation(
            "The report PDF is invalid.".to_string(),
        ));
    }
    std::fs::write(path, &bytes)
        .map_err(|error| AppError::Internal(format!("Unable to save the PDF: {error}")))?;
    Ok(path.to_string())
}

fn filter_cells(report: &ReportData) -> Vec<String> {
    let mut cells = Vec::new();
    if let Some(from) = &report.filters.from {
        cells.push("From".to_string());
        cells.push(from.clone());
    }
    if let Some(to) = &report.filters.to {
        cells.push("To".to_string());
        cells.push(to.clone());
    }
    cells
}

fn totals_cells(report: &ReportData) -> Vec<String> {
    let mut cells = vec!["Totals".to_string()];
    for (index, column) in report.columns.iter().enumerate() {
        if index == 0 {
            continue;
        }
        match report.totals[index] {
            Some(value) if column.money => cells.push(money_label(value)),
            Some(value) => cells.push(value.to_string()),
            None => cells.push(String::new()),
        }
    }
    cells
}

fn require_extension(path: &str, extension: &str, message: &str) -> AppResult<()> {
    let matches = Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case(extension));
    if matches {
        Ok(())
    } else {
        Err(AppError::Validation(message.to_string()))
    }
}

fn sheet_name(title: &str) -> String {
    title
        .chars()
        .take(31)
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn csv_error(error: csv::Error) -> AppError {
    AppError::Internal(format!("Unable to write the export: {error}"))
}

fn excel_error(error: XlsxError) -> AppError {
    AppError::Internal(format!("Unable to write the export: {error}"))
}
