use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Row, SqliteConnection};

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::auth::{self, SecurityState};
use crate::services::settings_store;
use crate::services::{audit, crypto};

const ENTITY_TYPE: &str = "settings";
const ENTITY_ID: &str = "company";
const NAME_KEY: &str = "company.name";
const ADDRESS_KEY: &str = "company.address";
const PHONE_KEY: &str = "company.phone";
const LOGO_KEY: &str = "company.logo_id";
const AUDIT_UPDATED: &str = "settings_company_updated";
const AUDIT_LOGO_UPDATED: &str = "settings_company_logo_updated";
const AUDIT_LOGO_REMOVED: &str = "settings_company_logo_removed";
const MAX_NAME_LENGTH: usize = 120;
const MAX_ADDRESS_LENGTH: usize = 300;
const MAX_PHONE_LENGTH: usize = 50;
const MAX_LOGO_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanySettings {
    pub name: String,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub logo_data_url: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct CompanySnapshot {
    pub(crate) name: String,
    pub(crate) address: Option<String>,
    pub(crate) phone: Option<String>,
    pub(crate) logo_id: Option<String>,
}

pub async fn get(db: &Database, state: &SecurityState) -> AppResult<CompanySettings> {
    auth::require_session(db, state).await?;
    load(db).await
}

pub async fn update(
    db: &Database,
    state: &SecurityState,
    name: String,
    address: Option<String>,
    phone: Option<String>,
) -> AppResult<CompanySettings> {
    let actor = auth::require_session(db, state).await?;
    let name = clean_name(&name)?;
    let address = clean_optional(address, MAX_ADDRESS_LENGTH, "address")?;
    let phone = clean_optional(phone, MAX_PHONE_LENGTH, "phone number")?;

    let audit_name = name.clone();
    let audit_address = address.clone();
    let audit_phone = phone.clone();
    db.write_session(move |connection| {
        Box::pin(async move {
            settings_store::set_raw_on(&mut *connection, NAME_KEY, &name).await?;
            settings_store::set_raw_on(
                &mut *connection,
                ADDRESS_KEY,
                address.as_deref().unwrap_or(""),
            )
            .await?;
            settings_store::set_raw_on(&mut *connection, PHONE_KEY, phone.as_deref().unwrap_or(""))
                .await?;

            audit::insert_for_entity(
                &mut *connection,
                AUDIT_UPDATED,
                ENTITY_TYPE,
                ENTITY_ID,
                &actor,
                Some(json!({
                    "name": audit_name,
                    "address": audit_address,
                    "phone": audit_phone,
                })),
            )
            .await
        })
    })
    .await?;

    load(db).await
}

pub async fn set_logo(
    db: &Database,
    state: &SecurityState,
    bytes: &[u8],
) -> AppResult<CompanySettings> {
    let actor = auth::require_session(db, state).await?;
    if bytes.len() > MAX_LOGO_BYTES {
        return Err(AppError::Validation(
            "The logo must be 2 MiB or smaller.".to_string(),
        ));
    }
    let mime_type = sniff_logo(bytes)?;
    let sha256 = sha256_hex(bytes);
    let new_id = crypto::new_uuid()?;
    let bytes = bytes.to_vec();
    let audit_mime = mime_type.to_string();

    db.write_session(move |connection| {
        Box::pin(async move {
            let existing: Option<String> =
                sqlx::query_scalar("SELECT id FROM company_logos WHERE sha256 = ?")
                    .bind(&sha256)
                    .fetch_optional(&mut *connection)
                    .await?;
            let logo_id = match existing {
                Some(existing) => existing,
                None => {
                    sqlx::query(
                        "INSERT INTO company_logos (id, sha256, mime_type, bytes, created_at) \
                         VALUES (?, ?, ?, ?, ?)",
                    )
                    .bind(&new_id)
                    .bind(&sha256)
                    .bind(&audit_mime)
                    .bind(&bytes)
                    .bind(crypto::now_iso())
                    .execute(&mut *connection)
                    .await?;
                    new_id.clone()
                }
            };

            settings_store::set_raw_on(&mut *connection, LOGO_KEY, &logo_id).await?;
            audit::insert_for_entity(
                &mut *connection,
                AUDIT_LOGO_UPDATED,
                ENTITY_TYPE,
                ENTITY_ID,
                &actor,
                Some(json!({
                    "logoId": logo_id,
                    "mimeType": audit_mime,
                })),
            )
            .await
        })
    })
    .await?;

    load(db).await
}

pub async fn remove_logo(db: &Database, state: &SecurityState) -> AppResult<CompanySettings> {
    let actor = auth::require_session(db, state).await?;
    db.write_session(move |connection| {
        Box::pin(async move {
            settings_store::set_raw_on(&mut *connection, LOGO_KEY, "").await?;
            audit::insert_for_entity(
                &mut *connection,
                AUDIT_LOGO_REMOVED,
                ENTITY_TYPE,
                ENTITY_ID,
                &actor,
                None,
            )
            .await
        })
    })
    .await?;

    load(db).await
}

pub(crate) async fn load_snapshot(connection: &mut SqliteConnection) -> AppResult<CompanySnapshot> {
    let name = settings_store::get_raw_on(&mut *connection, NAME_KEY)
        .await?
        .unwrap_or_default();
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::Validation(
            "Set the company name in Settings before recording payments.".to_string(),
        ));
    }

    let address = clean_optional(
        settings_store::get_raw_on(&mut *connection, ADDRESS_KEY).await?,
        MAX_ADDRESS_LENGTH,
        "address",
    )?;
    let phone = clean_optional(
        settings_store::get_raw_on(&mut *connection, PHONE_KEY).await?,
        MAX_PHONE_LENGTH,
        "phone number",
    )?;
    let logo_id = settings_store::get_raw_on(&mut *connection, LOGO_KEY)
        .await?
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());

    Ok(CompanySnapshot {
        name,
        address,
        phone,
        logo_id,
    })
}

async fn load(db: &Database) -> AppResult<CompanySettings> {
    let name = settings_store::get_raw(db, NAME_KEY)
        .await?
        .unwrap_or_default();
    let address = normalize_optional(settings_store::get_raw(db, ADDRESS_KEY).await?);
    let phone = normalize_optional(settings_store::get_raw(db, PHONE_KEY).await?);
    let logo_id = normalize_optional(settings_store::get_raw(db, LOGO_KEY).await?);
    let logo_data_url = match logo_id {
        Some(logo_id) => load_logo_data_url(db, &logo_id).await?,
        None => None,
    };

    Ok(CompanySettings {
        name,
        address,
        phone,
        logo_data_url,
    })
}

async fn load_logo_data_url(db: &Database, logo_id: &str) -> AppResult<Option<String>> {
    let row = sqlx::query("SELECT mime_type, bytes FROM company_logos WHERE id = ?")
        .bind(logo_id)
        .fetch_optional(db.pool())
        .await?;

    Ok(row.map(|row| {
        let mime_type: String = row.get("mime_type");
        let bytes: Vec<u8> = row.get("bytes");
        format!("data:{mime_type};base64,{}", crypto::base64_encode(&bytes))
    }))
}

fn clean_name(name: &str) -> AppResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::Validation("Enter the company name.".to_string()));
    }
    if name.chars().count() > MAX_NAME_LENGTH {
        return Err(AppError::Validation(format!(
            "The company name must be {MAX_NAME_LENGTH} characters or fewer."
        )));
    }
    Ok(name.to_string())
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

fn normalize_optional(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn sniff_logo(bytes: &[u8]) -> AppResult<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Ok("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok("image/jpeg")
    } else {
        Err(AppError::Validation(
            "Choose a PNG or JPEG logo.".to_string(),
        ))
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
