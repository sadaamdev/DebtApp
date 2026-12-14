use std::fmt::Write as _;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::password_hash::rand_core::{OsRng, RngCore};
use chrono::{Local, SecondsFormat, Utc};

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::{dpapi, settings_store};

pub const MASTER_KEY_SETTING: &str = "master_key.dpapi";
pub const INACTIVITY_SETTING: &str = "session.inactivity_minutes";
pub const DEFAULT_INACTIVITY_MINUTES: u32 = 15;

const RECOVERY_CODE_LENGTH: usize = 26;
const MASTER_KEY_LENGTH: usize = 32;
const NONCE_LENGTH: usize = 12;
const TAG_LENGTH: usize = 16;
const ENCRYPTED_PREFIX: &str = "enc:v1:";
const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const CROCKFORD_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

pub async fn initialize_security(db: &Database) -> AppResult<Vec<u8>> {
    let key = match settings_store::get_raw(db, MASTER_KEY_SETTING).await? {
        Some(stored) => {
            let protected = base64_decode(&stored)?;
            let key = dpapi::unprotect(&protected)?;
            if key.len() != MASTER_KEY_LENGTH {
                return Err(corrupted());
            }
            key
        }
        None => {
            let key = random_bytes::<MASTER_KEY_LENGTH>()?.to_vec();
            let protected = dpapi::protect(&key)?;
            let encoded = base64_encode(&protected);
            settings_store::set_raw(db, MASTER_KEY_SETTING, &encoded).await?;
            key
        }
    };
    ensure_default_inactivity(db, &key).await?;
    Ok(key)
}

async fn ensure_default_inactivity(db: &Database, master_key: &[u8]) -> AppResult<()> {
    if settings_store::get_raw(db, INACTIVITY_SETTING)
        .await?
        .is_none()
    {
        let value = DEFAULT_INACTIVITY_MINUTES.to_string();
        settings_store::set_encrypted(db, master_key, INACTIVITY_SETTING, &value).await?;
    }
    Ok(())
}

pub fn encrypt_setting(master_key: &[u8], plaintext: &str) -> AppResult<String> {
    let cipher = cipher(master_key)?;
    let nonce_bytes = random_bytes::<NONCE_LENGTH>()?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext.as_bytes(),
                aad: master_key,
            },
        )
        .map_err(|_| AppError::Internal("Unable to encrypt the settings value.".to_string()))?;
    let mut envelope = Vec::with_capacity(NONCE_LENGTH + ciphertext.len());
    envelope.extend_from_slice(&nonce_bytes);
    envelope.extend_from_slice(&ciphertext);
    Ok(format!("{ENCRYPTED_PREFIX}{}", base64_encode(&envelope)))
}

pub fn decrypt_setting(master_key: &[u8], stored: &str) -> AppResult<String> {
    let encoded = stored
        .strip_prefix(ENCRYPTED_PREFIX)
        .ok_or_else(corrupted)?;
    let envelope = base64_decode(encoded)?;
    if envelope.len() < NONCE_LENGTH + TAG_LENGTH {
        return Err(corrupted());
    }
    let (nonce_bytes, ciphertext) = envelope.split_at(NONCE_LENGTH);
    let cipher = cipher(master_key)?;
    let plaintext = cipher
        .decrypt(
            Nonce::from_slice(nonce_bytes),
            Payload {
                msg: ciphertext,
                aad: master_key,
            },
        )
        .map_err(|_| corrupted())?;
    String::from_utf8(plaintext).map_err(|_| corrupted())
}

fn cipher(master_key: &[u8]) -> AppResult<Aes256Gcm> {
    if master_key.len() != MASTER_KEY_LENGTH {
        return Err(corrupted());
    }
    Aes256Gcm::new_from_slice(master_key)
        .map_err(|_| AppError::Internal("Unable to initialize encryption.".to_string()))
}

pub(crate) fn base64_encode(input: &[u8]) -> String {
    let mut output = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).copied().map(u32::from).unwrap_or(0);
        let b2 = chunk.get(2).copied().map(u32::from).unwrap_or(0);
        let value = (b0 << 16) | (b1 << 8) | b2;
        output.push(BASE64_ALPHABET[((value >> 18) & 0x3f) as usize] as char);
        output.push(BASE64_ALPHABET[((value >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            output.push(BASE64_ALPHABET[((value >> 6) & 0x3f) as usize] as char);
        } else {
            output.push('=');
        }
        if chunk.len() > 2 {
            output.push(BASE64_ALPHABET[(value & 0x3f) as usize] as char);
        } else {
            output.push('=');
        }
    }
    output
}

pub(crate) fn base64_decode(input: &str) -> AppResult<Vec<u8>> {
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err(corrupted());
    }
    let chunk_count = bytes.len() / 4;
    let mut output = Vec::with_capacity(chunk_count * 3);
    for (index, chunk) in bytes.chunks(4).enumerate() {
        let last = index + 1 == chunk_count;
        let a = decode_symbol(chunk[0])?;
        let b = decode_symbol(chunk[1])?;
        output.push(((a << 2) | (b >> 4)) as u8);
        if chunk[2] == b'=' {
            if !last || chunk[3] != b'=' || b & 0x0f != 0 {
                return Err(corrupted());
            }
            continue;
        }
        let c = decode_symbol(chunk[2])?;
        output.push((((b & 0x0f) << 4) | (c >> 2)) as u8);
        if chunk[3] == b'=' {
            if !last || c & 0x03 != 0 {
                return Err(corrupted());
            }
            continue;
        }
        let d = decode_symbol(chunk[3])?;
        output.push((((c & 0x03) << 6) | d) as u8);
    }
    Ok(output)
}

fn decode_symbol(byte: u8) -> AppResult<u32> {
    match byte {
        b'A'..=b'Z' => Ok(u32::from(byte - b'A')),
        b'a'..=b'z' => Ok(u32::from(byte - b'a') + 26),
        b'0'..=b'9' => Ok(u32::from(byte - b'0') + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(corrupted()),
    }
}

fn random_bytes<const N: usize>() -> AppResult<[u8; N]> {
    let mut bytes = [0u8; N];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| AppError::Internal("Unable to generate secure random data.".to_string()))?;
    Ok(bytes)
}

pub fn new_uuid() -> AppResult<String> {
    let mut bytes = random_bytes::<16>()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let mut output = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            output.push('-');
        }
        let _ = write!(output, "{byte:02x}");
    }
    Ok(output)
}

pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn business_date() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub fn generate_recovery_code() -> AppResult<String> {
    let bits = u128::from_be_bytes(random_bytes::<16>()?);
    let mut code = String::with_capacity(31);
    for index in 0..RECOVERY_CODE_LENGTH {
        if index > 0 && index % 5 == 0 {
            code.push('-');
        }
        let shift = (RECOVERY_CODE_LENGTH - 1 - index) * 5;
        let value = ((bits >> shift) & 0x1f) as usize;
        code.push(CROCKFORD_ALPHABET[value] as char);
    }
    Ok(code)
}

pub fn normalize_recovery_code(input: &str) -> Option<String> {
    let mut normalized = String::with_capacity(RECOVERY_CODE_LENGTH);
    for character in input.chars() {
        if character == '-' || character.is_whitespace() {
            continue;
        }
        let upper = character.to_ascii_uppercase();
        if !upper.is_ascii() {
            return None;
        }
        let mapped = match upper {
            'I' | 'L' => '1',
            'O' => '0',
            other => other,
        };
        if !CROCKFORD_ALPHABET.contains(&(mapped as u8)) {
            return None;
        }
        normalized.push(mapped);
    }
    if normalized.len() == RECOVERY_CODE_LENGTH {
        Some(normalized)
    } else {
        None
    }
}

fn corrupted() -> AppError {
    AppError::Internal("Stored data is corrupted.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_lengths() {
        let samples: [&[u8]; 6] = [b"", b"a", b"ab", b"abc", b"abcde", b"abcdef"];
        for sample in samples {
            let encoded = base64_encode(sample);
            assert_eq!(base64_decode(&encoded).unwrap(), sample);
        }
    }

    #[test]
    fn generated_codes_are_normalized() {
        let code = generate_recovery_code().unwrap();
        let normalized = normalize_recovery_code(&code).unwrap();
        assert_eq!(normalized.len(), RECOVERY_CODE_LENGTH);
        assert!(
            normalized
                .chars()
                .all(|character| character.is_ascii_uppercase() || character.is_ascii_digit())
        );
        let lowered = code.to_lowercase();
        assert_eq!(
            normalize_recovery_code(&lowered).as_deref(),
            Some(normalized.as_str())
        );
    }

    #[test]
    fn normalizer_rejects_invalid_input() {
        assert!(normalize_recovery_code(&"U".repeat(RECOVERY_CODE_LENGTH)).is_none());
        assert!(normalize_recovery_code("SHORT").is_none());
    }
}
