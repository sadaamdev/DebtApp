use std::path::Path;

use calamine::{Data, Reader, open_workbook_auto};
use chrono::NaiveDate;
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};

use super::{ImportFileInfo, SheetInfo};

pub(crate) const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
pub(crate) const MAX_DATA_ROWS: usize = 20_000;
pub(crate) const MAX_COLUMNS: usize = 100;
pub(crate) const MAX_SAMPLE_ROWS: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Cell {
    Text(String),
    Number(f64),
    Date(NaiveDate),
    Empty,
    Error(String),
}

impl Cell {
    pub(crate) fn text(&self) -> Option<String> {
        match self {
            Self::Text(value) => Some(value.trim().to_string()),
            Self::Number(value) => Some(render_number(*value)),
            Self::Date(value) => Some(value.format("%Y-%m-%d").to_string()),
            Self::Empty => None,
            Self::Error(_) => None,
        }
    }

    pub(crate) fn is_blank(&self) -> bool {
        match self {
            Self::Empty => true,
            Self::Text(value) => value.trim().is_empty(),
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct RawRow {
    pub row_number: u32,
    pub cells: Vec<Cell>,
}

impl RawRow {
    pub(crate) fn is_blank(&self) -> bool {
        self.cells.iter().all(Cell::is_blank)
    }

    pub(crate) fn raw_text(&self) -> String {
        self.cells
            .iter()
            .map(render_cell)
            .collect::<Vec<_>>()
            .join(",")
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedFile {
    pub file: ImportFileInfo,
    pub sheets: Vec<SheetInfo>,
    pub headers: Vec<String>,
    pub rows: Vec<RawRow>,
    pub trailing_blank_rows: usize,
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(64);
    for byte in digest {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

pub(crate) fn read_file(path: &str, sheet: Option<&str>) -> AppResult<ParsedFile> {
    let path_ref = Path::new(path);
    let name = path_ref
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .ok_or_else(|| AppError::Validation("Choose an import file.".to_string()))?;
    let extension = path_ref
        .extension()
        .map(|value| value.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !matches!(extension.as_str(), "csv" | "xlsx" | "xls") {
        return Err(AppError::Validation(
            "Choose a .csv, .xlsx, or .xls file.".to_string(),
        ));
    }

    let metadata = std::fs::metadata(path_ref)
        .map_err(|_| AppError::Validation("The file could not be read.".to_string()))?;
    if metadata.len() > MAX_FILE_BYTES {
        return Err(AppError::Validation(
            "The file is larger than the 10 MB import limit.".to_string(),
        ));
    }
    let bytes = std::fs::read(path_ref)
        .map_err(|_| AppError::Validation("The file could not be read.".to_string()))?;
    if bytes.is_empty() {
        return Err(AppError::Validation("The file is empty.".to_string()));
    }

    let file = ImportFileInfo {
        name,
        sha256: sha256_hex(&bytes),
        size_bytes: bytes.len() as i64,
        format: extension.clone(),
        sheet: sheet.map(str::to_string),
    };

    if extension == "csv" {
        read_csv(file, &bytes)
    } else {
        read_excel(file, path_ref, sheet)
    }
}

fn read_csv(mut file: ImportFileInfo, bytes: &[u8]) -> AppResult<ParsedFile> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| AppError::Validation("The CSV file is not valid UTF-8 text.".to_string()))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let delimiter = detect_delimiter(text);

    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());

    let mut records = reader.records();
    let headers = match records.next() {
        Some(Ok(record)) => clean_headers(record.iter().map(str::to_string).collect())?,
        Some(Err(_)) => {
            return Err(AppError::Validation(
                "The CSV header could not be read.".to_string(),
            ));
        }
        None => return Err(AppError::Validation("The file is empty.".to_string())),
    };
    let width = headers.len();
    if width == 0 || width > MAX_COLUMNS {
        return Err(AppError::Validation(format!(
            "The file must have between 1 and {MAX_COLUMNS} columns."
        )));
    }

    let mut rows = Vec::new();
    for (index, result) in records.enumerate() {
        let record = result.map_err(|_| {
            AppError::Validation(format!("CSV row {} could not be read.", index + 2))
        })?;
        let cells: Vec<Cell> = record
            .iter()
            .map(|value| {
                if value.trim().is_empty() {
                    Cell::Empty
                } else {
                    Cell::Text(value.to_string())
                }
            })
            .collect();
        if cells.len() != width {
            return Err(AppError::Validation(format!(
                "CSV row {} has {} fields but the header has {width}.",
                index + 2,
                cells.len()
            )));
        }
        rows.push(RawRow {
            row_number: (index + 2) as u32,
            cells,
        });
    }

    if rows.is_empty() {
        return Err(AppError::Validation(
            "The file has no data rows.".to_string(),
        ));
    }
    if rows.len() > MAX_DATA_ROWS {
        return Err(AppError::Validation(format!(
            "The file has more than {MAX_DATA_ROWS} data rows."
        )));
    }

    let trailing_blank_rows = rows.iter().rev().take_while(|row| row.is_blank()).count();
    if trailing_blank_rows == rows.len() {
        return Err(AppError::Validation(
            "The file has no data rows.".to_string(),
        ));
    }
    file.sheet = None;
    Ok(ParsedFile {
        file,
        sheets: Vec::new(),
        headers,
        rows,
        trailing_blank_rows,
    })
}

fn read_excel(file: ImportFileInfo, path: &Path, requested: Option<&str>) -> AppResult<ParsedFile> {
    let mut workbook = open_workbook_auto(path)
        .map_err(|_| AppError::Validation("The Excel workbook could not be opened.".to_string()))?;
    let names = workbook.sheet_names().to_vec();
    if names.is_empty() {
        return Err(AppError::Validation(
            "The workbook has no worksheets.".to_string(),
        ));
    }

    let mut sheets = Vec::with_capacity(names.len());
    for name in &names {
        let height = match workbook.worksheet_range(name) {
            Ok(range) => range.height() as u32,
            Err(_) => 0,
        };
        sheets.push(SheetInfo {
            name: name.clone(),
            row_count: height,
        });
    }

    let selected = match requested {
        Some(name) => {
            if !names.iter().any(|candidate| candidate == name) {
                return Err(AppError::Validation(format!(
                    "The worksheet \"{name}\" was not found."
                )));
            }
            name.to_string()
        }
        None => names
            .iter()
            .find(|name| {
                workbook
                    .worksheet_range(name)
                    .map(|range| !range.is_empty())
                    .unwrap_or(false)
            })
            .cloned()
            .ok_or_else(|| AppError::Validation("The workbook is empty.".to_string()))?,
    };

    let range = workbook.worksheet_range(&selected).map_err(|_| {
        AppError::Validation("The selected worksheet could not be read.".to_string())
    })?;
    if range.is_empty() {
        return Err(AppError::Validation(
            "The selected worksheet has no data rows.".to_string(),
        ));
    }

    let start_row = range.start().map(|(row, _)| row).unwrap_or(0);
    let start_col = range.start().map(|(_, column)| column).unwrap_or(0);
    let range_rows: Vec<Vec<Cell>> = range
        .rows()
        .map(|row| row.iter().map(map_cell).collect::<Vec<_>>())
        .collect();

    let header_cells = range_rows.first().cloned().unwrap_or_default();
    let headers = clean_headers(
        header_cells
            .iter()
            .map(|cell| cell.text().unwrap_or_default())
            .collect(),
    )?;
    let width = headers.len();
    if width == 0 || width > MAX_COLUMNS {
        return Err(AppError::Validation(format!(
            "The file must have between 1 and {MAX_COLUMNS} columns."
        )));
    }
    let _ = start_col;

    let mut rows = Vec::new();
    for (index, cells) in range_rows.iter().enumerate().skip(1) {
        let row_number = start_row + index as u32 + 1;
        if cells.len() > width && cells[width..].iter().any(|cell| !cell.is_blank()) {
            return Err(AppError::Validation(format!(
                "Excel row {row_number} has more columns than the header row."
            )));
        }
        let mut cells = cells.clone();
        cells.resize(width, Cell::Empty);
        rows.push(RawRow { row_number, cells });
    }
    if rows.is_empty() {
        return Err(AppError::Validation(
            "The file has no data rows.".to_string(),
        ));
    }
    if rows.len() > MAX_DATA_ROWS {
        return Err(AppError::Validation(format!(
            "The file has more than {MAX_DATA_ROWS} data rows."
        )));
    }

    let trailing_blank_rows = rows.iter().rev().take_while(|row| row.is_blank()).count();
    rows.truncate(rows.len() - trailing_blank_rows);
    if rows.is_empty() {
        return Err(AppError::Validation(
            "The file has no data rows.".to_string(),
        ));
    }

    Ok(ParsedFile {
        file: ImportFileInfo {
            sheet: Some(selected),
            ..file
        },
        sheets,
        headers,
        rows,
        trailing_blank_rows,
    })
}

fn clean_headers(values: Vec<String>) -> AppResult<Vec<String>> {
    let mut headers = Vec::with_capacity(values.len());
    let mut seen = std::collections::HashSet::new();
    for (index, value) in values.into_iter().enumerate() {
        let header = value.trim().to_string();
        if header.is_empty() {
            return Err(AppError::Validation(format!(
                "Column {} has an empty header. Add a header name and try again.",
                index + 1
            )));
        }
        let key = header.to_lowercase();
        if !seen.insert(key) {
            return Err(AppError::Validation(format!(
                "The header \"{header}\" appears more than once. Headers must be unique."
            )));
        }
        headers.push(header);
    }
    if headers.is_empty() {
        return Err(AppError::Validation(
            "The file has no header row.".to_string(),
        ));
    }
    Ok(headers)
}

fn detect_delimiter(text: &str) -> u8 {
    let header = text.lines().next().unwrap_or_default();
    let counts = [
        (b',', header.matches(',').count()),
        (b';', header.matches(';').count()),
        (b'\t', header.matches('\t').count()),
    ];
    let (delimiter, count) = counts
        .iter()
        .copied()
        .max_by_key(|(_, count)| *count)
        .unwrap_or((b',', 0));
    if count == 0 { b',' } else { delimiter }
}

fn map_cell(value: &Data) -> Cell {
    match value {
        Data::Empty => Cell::Empty,
        Data::String(text) => {
            if text.trim().is_empty() {
                Cell::Empty
            } else {
                Cell::Text(text.clone())
            }
        }
        Data::Int(number) => Cell::Number(*number as f64),
        Data::Float(number) => Cell::Number(*number),
        Data::Bool(value) => Cell::Text(value.to_string()),
        Data::DateTime(value) => value
            .as_datetime()
            .map(|datetime| Cell::Date(datetime.date()))
            .unwrap_or_else(|| Cell::Error("invalid date".to_string())),
        Data::DateTimeIso(value) => NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .map(Cell::Date)
            .or_else(|_| {
                chrono::DateTime::parse_from_rfc3339(value)
                    .map(|datetime| Cell::Date(datetime.date_naive()))
            })
            .unwrap_or_else(|_| Cell::Text(value.clone())),
        Data::DurationIso(value) => Cell::Text(value.clone()),
        Data::Error(error) => Cell::Error(format!("{error:?}")),
    }
}

pub(crate) fn render_cell(cell: &Cell) -> String {
    match cell {
        Cell::Text(value) => value.trim().to_string(),
        Cell::Number(value) => render_number(*value),
        Cell::Date(value) => value.format("%Y-%m-%d").to_string(),
        Cell::Empty => String::new(),
        Cell::Error(error) => format!("ERROR: {error}"),
    }
}

fn render_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < i64::MAX as f64 {
        format!("{}", value as i64)
    } else {
        let text = format!("{value:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_comma_semicolon_and_tab_from_the_header() {
        assert_eq!(detect_delimiter("a,b\nc,d"), b',');
        assert_eq!(detect_delimiter("a;b\nc;d"), b';');
        assert_eq!(detect_delimiter("a\tb\nc\td"), b'\t');
        assert_eq!(detect_delimiter("single"), b',');
    }

    #[test]
    fn sha256_matches_a_known_digest() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
