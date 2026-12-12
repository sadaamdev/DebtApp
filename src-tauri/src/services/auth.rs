use std::sync::Mutex;
use std::time::{Duration, Instant};

use argon2::Argon2;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use chrono::{DateTime, Duration as ChronoDuration, SecondsFormat, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{Row, SqliteConnection};

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::services::{audit, crypto, settings_store};

pub const MIN_PASSWORD_LENGTH: usize = 10;
pub const MAX_PASSWORD_LENGTH: usize = 1024;
pub const MAX_DISPLAY_NAME_LENGTH: usize = 120;
pub const DEFAULT_DISPLAY_NAME: &str = "Administrator";
const RATE_LIMIT_BASE_FAILURES: i64 = 5;
const RATE_LIMIT_MAX_SECONDS: u64 = 30;
const SYSTEM_ACTOR: &str = "system";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatus {
    pub setup_required: bool,
    pub unlocked: bool,
    pub locked: bool,
    pub locked_until: Option<String>,
    pub display_name: Option<String>,
    pub inactive_lock_minutes: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryIssued {
    pub status: AuthStatus,
    pub recovery_code: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionObservation {
    pub display_name: Option<String>,
    pub expired: bool,
}

struct Session {
    display_name: String,
    last_activity: Instant,
}

pub struct SessionState {
    inner: Mutex<Option<Session>>,
}

impl SessionState {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
        }
    }

    pub fn start(&self, display_name: String) {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(Session {
            display_name,
            last_activity: Instant::now(),
        });
    }

    pub fn end(&self) -> Option<String> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.take().map(|session| session.display_name)
    }

    pub fn current_display_name(&self) -> Option<String> {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.as_ref().map(|session| session.display_name.clone())
    }

    pub fn rename(&self, display_name: &str) -> bool {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.as_mut() {
            Some(session) => {
                session.display_name = display_name.to_string();
                true
            }
            None => false,
        }
    }

    pub fn evaluate(&self, now: Instant, inactivity: Duration, touch: bool) -> SessionObservation {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let expired = match guard.as_ref() {
            Some(session) => now.saturating_duration_since(session.last_activity) >= inactivity,
            None => false,
        };
        if expired {
            let display_name = guard.take().map(|session| session.display_name);
            return SessionObservation {
                display_name,
                expired: true,
            };
        }
        match guard.as_mut() {
            Some(session) => {
                if touch {
                    session.last_activity = now;
                }
                SessionObservation {
                    display_name: Some(session.display_name.clone()),
                    expired: false,
                }
            }
            None => SessionObservation {
                display_name: None,
                expired: false,
            },
        }
    }
}

impl Default for SessionState {
    fn default() -> Self {
        Self::new()
    }
}

pub struct SecurityState {
    pub session: SessionState,
    pub master_key: Vec<u8>,
}

impl SecurityState {
    pub fn new(master_key: Vec<u8>) -> Self {
        Self {
            session: SessionState::new(),
            master_key,
        }
    }
}

pub async fn status_at(
    db: &Database,
    state: &SecurityState,
    now: Instant,
    touch: bool,
) -> AppResult<AuthStatus> {
    let credential = load_credential(db).await?;
    let setup_required = credential.is_none();
    let minutes = inactivity_minutes(db, state).await?;
    let inactivity = Duration::from_secs(u64::from(minutes) * 60);
    let observation = state.session.evaluate(now, inactivity, touch);
    if observation.expired
        && let Err(error) = record_inactivity_lock(db).await
    {
        tracing::warn!(%error, "failed to record inactivity lock");
    }
    let unlocked = observation.display_name.is_some() && !observation.expired;
    let (locked, locked_until) = match credential
        .as_ref()
        .and_then(|value| value.locked_until.as_deref())
    {
        Some(until) => match parse_locked_until(until) {
            Some(until) if until > Utc::now() => {
                (true, Some(until.to_rfc3339_opts(SecondsFormat::Secs, true)))
            }
            _ => (false, None),
        },
        None => (false, None),
    };
    let display_name = observation
        .display_name
        .clone()
        .or_else(|| credential.as_ref().map(|value| value.display_name.clone()));
    Ok(AuthStatus {
        setup_required,
        unlocked,
        locked,
        locked_until,
        display_name,
        inactive_lock_minutes: minutes,
    })
}

pub async fn status(db: &Database, state: &SecurityState) -> AppResult<AuthStatus> {
    status_at(db, state, Instant::now(), false).await
}

pub async fn activity(db: &Database, state: &SecurityState) -> AppResult<AuthStatus> {
    status_at(db, state, Instant::now(), true).await
}

pub async fn require_session(db: &Database, state: &SecurityState) -> AppResult<String> {
    let minutes = inactivity_minutes(db, state).await?;
    let observation = state.session.evaluate(
        Instant::now(),
        Duration::from_secs(u64::from(minutes) * 60),
        true,
    );
    match observation.display_name {
        Some(name) if !observation.expired => Ok(name),
        _ => Err(AppError::Unauthorized(
            "Unlock the app to continue.".to_string(),
        )),
    }
}

struct Credential {
    password_hash: String,
    recovery_code_hash: String,
    display_name: String,
    locked_until: Option<String>,
}

async fn load_credential(db: &Database) -> AppResult<Option<Credential>> {
    let row = sqlx::query(
        "SELECT password_hash, recovery_code_hash, display_name, locked_until FROM admin_credentials WHERE id = 1",
    )
    .fetch_optional(db.pool())
    .await?;
    match row {
        Some(row) => Ok(Some(Credential {
            password_hash: row.try_get("password_hash")?,
            recovery_code_hash: row.try_get("recovery_code_hash")?,
            display_name: row.try_get("display_name")?,
            locked_until: row.try_get("locked_until")?,
        })),
        None => Ok(None),
    }
}

pub fn clean_password(password: &str) -> AppResult<String> {
    if password.trim().is_empty() {
        return Err(AppError::Validation("Enter a password.".to_string()));
    }
    let length = password.chars().count();
    if length < MIN_PASSWORD_LENGTH {
        return Err(AppError::Validation(
            "The password must be at least 10 characters.".to_string(),
        ));
    }
    if length > MAX_PASSWORD_LENGTH {
        return Err(AppError::Validation(
            "The password must be 1024 characters or fewer.".to_string(),
        ));
    }
    Ok(password.to_string())
}

pub fn clean_display_name(display_name: &str) -> AppResult<String> {
    let display_name = display_name.trim();
    if display_name.is_empty() {
        return Err(AppError::Validation("Enter a display name.".to_string()));
    }
    if display_name.chars().count() > MAX_DISPLAY_NAME_LENGTH {
        return Err(AppError::Validation(
            "The display name must be 120 characters or fewer.".to_string(),
        ));
    }
    Ok(display_name.to_string())
}

fn hash_secret(secret: &str) -> AppResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(secret.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| AppError::Internal("Unable to protect the password.".to_string()))
}

fn verify_secret(secret: &str, hash: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(secret.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

fn parse_locked_until(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|parsed| parsed.with_timezone(&Utc))
}

fn format_locked_until(now: DateTime<Utc>, seconds: u64) -> String {
    let seconds = i64::try_from(seconds).unwrap_or(i64::MAX);
    (now + ChronoDuration::seconds(seconds)).to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn rate_limited_error(seconds: u64) -> AppError {
    let message = if seconds == 1 {
        "Too many failed attempts. Try again in 1 second.".to_string()
    } else {
        format!("Too many failed attempts. Try again in {seconds} seconds.")
    };
    AppError::RateLimited {
        message,
        retry_after_seconds: seconds,
    }
}

fn rate_limit_seconds(failed_attempts: i64) -> u64 {
    if failed_attempts <= RATE_LIMIT_BASE_FAILURES {
        return 0;
    }
    let exponent = (failed_attempts - RATE_LIMIT_BASE_FAILURES - 1).clamp(0, 5) as u32;
    (1u64 << exponent).min(RATE_LIMIT_MAX_SECONDS)
}

fn ensure_available(locked_until: Option<&str>, now: DateTime<Utc>) -> AppResult<()> {
    if let Some(value) = locked_until
        && let Some(until) = parse_locked_until(value)
        && until > now
    {
        let seconds = (until - now).num_seconds().max(1) as u64;
        return Err(rate_limited_error(seconds));
    }
    Ok(())
}

async fn record_failure(
    connection: &mut SqliteConnection,
    action: &str,
    now: DateTime<Utc>,
) -> AppResult<u64> {
    let current: i64 =
        sqlx::query_scalar("SELECT failed_attempts FROM admin_credentials WHERE id = 1")
            .fetch_one(&mut *connection)
            .await?;
    let attempts = current.saturating_add(1);
    let delay = rate_limit_seconds(attempts);
    let locked_until = if delay > 0 {
        Some(format_locked_until(now, delay))
    } else {
        None
    };
    let updated_at = crypto::now_iso();
    sqlx::query(
        "UPDATE admin_credentials SET failed_attempts = ?, locked_until = ?, updated_at = ? WHERE id = 1",
    )
    .bind(attempts)
    .bind(locked_until.as_deref())
    .bind(updated_at.as_str())
    .execute(&mut *connection)
    .await?;
    audit::insert(&mut *connection, action, SYSTEM_ACTOR, None).await?;
    if delay > 0 {
        audit::insert(
            &mut *connection,
            "admin_rate_limited",
            SYSTEM_ACTOR,
            Some(json!({ "retryAfterSeconds": delay })),
        )
        .await?;
    }
    Ok(delay)
}

async fn record_failure_in_session(
    db: &Database,
    action: &str,
    now: DateTime<Utc>,
) -> AppResult<u64> {
    let action = action.to_string();
    db.write_session(move |connection| {
        Box::pin(async move { record_failure(&mut *connection, action.as_str(), now).await })
    })
    .await
}

async fn inactivity_minutes(db: &Database, state: &SecurityState) -> AppResult<u32> {
    let value =
        settings_store::get_encrypted(db, &state.master_key, crypto::INACTIVITY_SETTING).await?;
    Ok(match value {
        Some(value) => value
            .trim()
            .parse::<u32>()
            .map(|minutes| minutes.clamp(1, 240))
            .unwrap_or(crypto::DEFAULT_INACTIVITY_MINUTES),
        None => crypto::DEFAULT_INACTIVITY_MINUTES,
    })
}

async fn record_inactivity_lock(db: &Database) -> AppResult<()> {
    db.write_session(|connection| {
        Box::pin(async move {
            audit::insert(
                &mut *connection,
                "admin_lock",
                SYSTEM_ACTOR,
                Some(json!({ "reason": "inactivity" })),
            )
            .await
        })
    })
    .await
}

pub async fn setup(
    db: &Database,
    state: &SecurityState,
    password: String,
    display_name: String,
) -> AppResult<RecoveryIssued> {
    if load_credential(db).await?.is_some() {
        return Err(AppError::Conflict(
            "The administrator account is already configured.".to_string(),
        ));
    }

    clean_password(&password)?;
    let trimmed = display_name.trim();
    let display_name = if trimmed.is_empty() {
        DEFAULT_DISPLAY_NAME.to_string()
    } else {
        clean_display_name(trimmed)?
    };

    let password_hash = hash_secret(&password)?;
    let recovery_code = crypto::generate_recovery_code()?;
    let recovery_verifier = crypto::normalize_recovery_code(&recovery_code)
        .ok_or_else(|| AppError::Internal("Unable to generate a recovery code.".to_string()))?;
    let recovery_code_hash = hash_secret(&recovery_verifier)?;
    let session_name = display_name.clone();
    let actor = session_name.clone();
    let now = crypto::now_iso();

    db.write_session(move |connection| {
        Box::pin(async move {
            let existing: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM admin_credentials WHERE id = 1",
            )
            .fetch_one(&mut *connection)
            .await?;

            if existing > 0 {
                return Err(AppError::Conflict(
                    "The administrator account is already configured.".to_string(),
                ));
            }

            sqlx::query(
                "INSERT INTO admin_credentials (id, password_hash, recovery_code_hash, recovery_code_created_at, display_name, failed_attempts, locked_until, password_changed_at, created_at, updated_at) VALUES (1, ?, ?, ?, ?, 0, NULL, ?, ?, ?)",
            )
            .bind(&password_hash)
            .bind(&recovery_code_hash)
            .bind(now.as_str())
            .bind(display_name.as_str())
            .bind(now.as_str())
            .bind(now.as_str())
            .bind(now.as_str())
            .execute(&mut *connection)
            .await?;

            audit::insert(&mut *connection, "admin_setup", &actor, None).await?;
            Ok(())
        })
    })
    .await?;

    state.session.start(session_name);
    Ok(RecoveryIssued {
        status: status(db, state).await?,
        recovery_code,
    })
}

pub async fn unlock(
    db: &Database,
    state: &SecurityState,
    password: String,
) -> AppResult<AuthStatus> {
    let credential = load_credential(db).await?.ok_or_else(|| {
        AppError::Conflict("The administrator account has not been configured.".to_string())
    })?;
    ensure_available(credential.locked_until.as_deref(), Utc::now())?;

    if !verify_secret(&password, &credential.password_hash) {
        let delay = record_failure_in_session(db, "admin_unlock_failed", Utc::now()).await?;
        if delay > 0 {
            return Err(rate_limited_error(delay));
        }
        return Err(AppError::Unauthorized(
            "The password is incorrect.".to_string(),
        ));
    }

    let now = crypto::now_iso();
    let session_name = credential.display_name;
    let audited_name = session_name.clone();
    db.write_session(move |connection| {
        Box::pin(async move {
            sqlx::query(
                "UPDATE admin_credentials
                 SET failed_attempts = 0,
                     locked_until = NULL,
                     updated_at = ?
                 WHERE id = 1",
            )
            .bind(&now)
            .execute(&mut *connection)
            .await?;

            audit::insert(&mut *connection, "admin_unlock", &audited_name, None).await
        })
    })
    .await?;
    state.session.start(session_name);

    status(db, state).await
}

pub async fn lock(db: &Database, state: &SecurityState) -> AppResult<AuthStatus> {
    if let Some(actor) = state.session.current_display_name() {
        db.write_session(move |connection| {
            Box::pin(async move {
                audit::insert(
                    &mut *connection,
                    "admin_lock",
                    &actor,
                    Some(json!({ "reason": "manual" })),
                )
                .await
            })
        })
        .await?;
        state.session.end();
    }

    status(db, state).await
}

pub async fn change_display_name(
    db: &Database,
    state: &SecurityState,
    display_name: String,
) -> AppResult<AuthStatus> {
    let actor = require_session(db, state).await?;
    let display_name = clean_display_name(&display_name)?;
    let updated_name = display_name.clone();
    let now = crypto::now_iso();

    db.write_session(move |connection| {
        Box::pin(async move {
            sqlx::query(
                "UPDATE admin_credentials SET display_name = ?, updated_at = ? WHERE id = 1",
            )
            .bind(&updated_name)
            .bind(&now)
            .execute(&mut *connection)
            .await?;

            audit::insert(
                &mut *connection,
                "admin_display_name_changed",
                &actor,
                Some(json!({ "displayName": &updated_name })),
            )
            .await
        })
    })
    .await?;

    state.session.rename(&display_name);
    status(db, state).await
}

pub async fn change_password(
    db: &Database,
    state: &SecurityState,
    current_password: String,
    new_password: String,
) -> AppResult<AuthStatus> {
    let actor = require_session(db, state).await?;
    let credential = load_credential(db).await?.ok_or_else(|| {
        AppError::Conflict("The administrator account has not been configured.".to_string())
    })?;
    ensure_available(credential.locked_until.as_deref(), Utc::now())?;

    if !verify_secret(&current_password, &credential.password_hash) {
        let delay =
            record_failure_in_session(db, "admin_password_change_failed", Utc::now()).await?;
        if delay > 0 {
            return Err(rate_limited_error(delay));
        }
        return Err(AppError::Unauthorized(
            "The current password is incorrect.".to_string(),
        ));
    }

    clean_password(&new_password)?;
    let password_hash = hash_secret(&new_password)?;
    let now = crypto::now_iso();

    db.write_session(move |connection| {
        Box::pin(async move {
            sqlx::query(
                "UPDATE admin_credentials SET password_hash = ?, failed_attempts = 0, locked_until = NULL, password_changed_at = ?, updated_at = ? WHERE id = 1",
            )
            .bind(&password_hash)
            .bind(&now)
            .bind(&now)
            .execute(&mut *connection)
            .await?;

            audit::insert(&mut *connection, "admin_password_changed", &actor, None).await
        })
    })
    .await?;

    status(db, state).await
}

pub async fn reset_with_recovery(
    db: &Database,
    state: &SecurityState,
    recovery_code: String,
    new_password: String,
) -> AppResult<RecoveryIssued> {
    let credential = load_credential(db).await?.ok_or_else(|| {
        AppError::Conflict("The administrator account has not been configured.".to_string())
    })?;
    ensure_available(credential.locked_until.as_deref(), Utc::now())?;

    let normalized = crypto::normalize_recovery_code(&recovery_code)
        .ok_or_else(|| AppError::Unauthorized("The recovery code is incorrect.".to_string()))?;
    if !verify_secret(&normalized, &credential.recovery_code_hash) {
        let delay = record_failure_in_session(db, "admin_recovery_failed", Utc::now()).await?;
        if delay > 0 {
            return Err(rate_limited_error(delay));
        }
        return Err(AppError::Unauthorized(
            "The recovery code is incorrect.".to_string(),
        ));
    }

    clean_password(&new_password)?;
    let password_hash = hash_secret(&new_password)?;
    let new_code = crypto::generate_recovery_code()?;
    let new_code_verifier = crypto::normalize_recovery_code(&new_code)
        .ok_or_else(|| AppError::Internal("Unable to generate a recovery code.".to_string()))?;
    let new_code_hash = hash_secret(&new_code_verifier)?;
    let expected_hash = credential.recovery_code_hash;
    let session_name = credential.display_name;
    let actor = session_name.clone();
    let now = crypto::now_iso();

    let rows = db
        .write_session(move |connection| {
            Box::pin(async move {
                let result = sqlx::query(
                    "UPDATE admin_credentials SET password_hash = ?, recovery_code_hash = ?, recovery_code_created_at = ?, failed_attempts = 0, locked_until = NULL, password_changed_at = ?, updated_at = ? WHERE id = 1 AND recovery_code_hash = ?",
                )
                .bind(&password_hash)
                .bind(&new_code_hash)
                .bind(&now)
                .bind(&now)
                .bind(&now)
                .bind(&expected_hash)
                .execute(&mut *connection)
                .await?;

                if result.rows_affected() == 1 {
                    audit::insert(&mut *connection, "admin_recovery_used", &actor, None).await?;
                }

                Ok(result.rows_affected())
            })
        })
        .await?;

    if rows != 1 {
        return Err(AppError::Conflict(
            "The recovery code has already been used.".to_string(),
        ));
    }

    state.session.start(session_name);

    Ok(RecoveryIssued {
        status: status(db, state).await?,
        recovery_code: new_code,
    })
}

#[cfg(test)]
mod tests {
    use super::rate_limit_seconds;

    #[test]
    fn failure_delay_doubles_after_five_attempts_and_caps() {
        assert_eq!(rate_limit_seconds(1), 0);
        assert_eq!(rate_limit_seconds(5), 0);
        assert_eq!(rate_limit_seconds(6), 1);
        assert_eq!(rate_limit_seconds(7), 2);
        assert_eq!(rate_limit_seconds(8), 4);
        assert_eq!(rate_limit_seconds(9), 8);
        assert_eq!(rate_limit_seconds(10), 16);
        assert_eq!(rate_limit_seconds(11), 30);
        assert_eq!(rate_limit_seconds(12), 30);
        assert_eq!(rate_limit_seconds(100), 30);
    }
}
