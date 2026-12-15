use serde::Serialize;

use crate::error::{AppError, AppResult};

pub const MAX_NAME_LENGTH: usize = 200;
pub const MAX_PHONE_LENGTH: usize = 32;
pub const MAX_ADDRESS_LENGTH: usize = 500;
pub const MAX_NOTES_LENGTH: usize = 2000;

#[derive(Debug, Clone)]
pub struct ContactInput {
    pub name: String,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CleanContact {
    pub name: String,
    pub phone: Option<String>,
    pub phone_normalized: Option<String>,
    pub address: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactRef {
    pub id: String,
    pub name: String,
    pub phone: Option<String>,
    pub status: String,
}

pub fn clean_contact(input: ContactInput) -> AppResult<CleanContact> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::Validation("Enter a name.".to_string()));
    }
    if name.chars().count() > MAX_NAME_LENGTH {
        return Err(AppError::Validation(format!(
            "The name must be {MAX_NAME_LENGTH} characters or fewer."
        )));
    }

    let (phone, phone_normalized) = clean_phone(input.phone)?;

    let address = clean_optional(input.address, MAX_ADDRESS_LENGTH, "address")?;
    let notes = clean_optional(input.notes, MAX_NOTES_LENGTH, "notes")?;

    Ok(CleanContact {
        name: name.to_string(),
        phone,
        phone_normalized,
        address,
        notes,
    })
}

pub fn clean_phone(value: Option<String>) -> AppResult<(Option<String>, Option<String>)> {
    let phone = clean_optional(value, MAX_PHONE_LENGTH, "phone number")?;
    let phone_normalized = match phone.as_deref() {
        Some(value) => Some(validate_phone(value)?),
        None => None,
    };
    Ok((phone, phone_normalized))
}

pub fn phone_digits(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_ascii_digit())
        .collect()
}

fn clean_optional(value: Option<String>, max: usize, label: &str) -> AppResult<Option<String>> {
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

fn validate_phone(value: &str) -> AppResult<String> {
    let allowed = value.chars().all(|character| {
        character.is_ascii_digit() || matches!(character, ' ' | '+' | '-' | '(' | ')' | '.')
    });
    if !allowed {
        return Err(AppError::Validation(
            "The phone number contains unsupported characters. Use digits, spaces, +, -, parentheses, or periods."
                .to_string(),
        ));
    }

    let digits = phone_digits(value);
    if !(7..=15).contains(&digits.len()) {
        return Err(AppError::Validation(
            "The phone number must contain between 7 and 15 digits.".to_string(),
        ));
    }
    Ok(digits)
}
