use std::time::{Duration, Instant};

use app_lib::db::Database;
use app_lib::error::AppError;
use app_lib::services::{auth, crypto, settings_store};
use sqlx::Row;
use tempfile::TempDir;

const TEST_KEY: [u8; 32] = [7u8; 32];

async fn test_database() -> (TempDir, Database) {
    let temp_dir = tempfile::tempdir().expect("create temporary directory");
    let path = temp_dir.path().join("test.db");
    let database = Database::connect(&path)
        .await
        .expect("connect test database");
    (temp_dir, database)
}

fn security_state() -> auth::SecurityState {
    auth::SecurityState::new(TEST_KEY.to_vec())
}

async fn setup_default(database: &Database, state: &auth::SecurityState) -> auth::RecoveryIssued {
    auth::setup(
        database,
        state,
        "correct-horse-battery".to_string(),
        "Owner".to_string(),
    )
    .await
    .expect("set up administrator")
}

async fn audit_actions(database: &Database) -> Vec<String> {
    sqlx::query_scalar("SELECT action FROM activity_logs ORDER BY created_at, rowid")
        .fetch_all(database.pool())
        .await
        .expect("read audit actions")
}

#[tokio::test]
async fn setup_creates_one_credential_and_requires_ten_characters() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();

    let before = auth::status(&database, &state).await.expect("read status");
    assert!(before.setup_required);
    assert!(!before.unlocked);
    assert_eq!(before.inactive_lock_minutes, 15);

    let error = auth::setup(&database, &state, "short".to_string(), String::new())
        .await
        .expect_err("short password must be rejected");
    assert!(matches!(error, AppError::Validation(_)));

    let issued = auth::setup(
        &database,
        &state,
        "correct-horse-battery".to_string(),
        String::new(),
    )
    .await
    .expect("set up administrator");

    assert!(!issued.status.setup_required);
    assert!(issued.status.unlocked);
    assert_eq!(issued.status.display_name.as_deref(), Some("Administrator"));
    assert_eq!(
        crypto::normalize_recovery_code(&issued.recovery_code)
            .expect("valid recovery code")
            .len(),
        26
    );

    let row = sqlx::query(
        "SELECT password_hash, recovery_code_hash, display_name FROM admin_credentials WHERE id = 1",
    )
    .fetch_one(database.pool())
    .await
    .expect("read credential");
    let password_hash: String = row.get("password_hash");
    let recovery_hash: String = row.get("recovery_code_hash");
    let display_name: String = row.get("display_name");

    assert!(password_hash.starts_with("$argon2id$"));
    assert!(!password_hash.contains("correct-horse-battery"));
    assert!(!recovery_hash.contains(&issued.recovery_code));
    assert_eq!(display_name, "Administrator");

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM admin_credentials")
        .fetch_one(database.pool())
        .await
        .expect("count credentials");
    assert_eq!(count, 1);

    let error = auth::setup(
        &database,
        &state,
        "another-password".to_string(),
        "Other".to_string(),
    )
    .await
    .expect_err("second setup must be rejected");
    assert!(matches!(error, AppError::Conflict(_)));

    assert!(
        audit_actions(&database)
            .await
            .contains(&"admin_setup".to_string())
    );
}

#[tokio::test]
async fn passwords_keep_leading_and_trailing_spaces() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    let password = "  spaced password  ";

    auth::setup(&database, &state, password.to_string(), "Owner".to_string())
        .await
        .expect("set up administrator");
    auth::lock(&database, &state).await.expect("lock app");

    let trimmed = auth::unlock(&database, &state, "spaced password".to_string()).await;
    assert!(matches!(trimmed, Err(AppError::Unauthorized(_))));

    let unlocked = auth::unlock(&database, &state, password.to_string())
        .await
        .expect("unlock with exact password");
    assert!(unlocked.unlocked);
}

#[tokio::test]
async fn unlock_lock_and_password_change_are_audited() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_default(&database, &state).await;

    let locked = auth::lock(&database, &state).await.expect("lock app");
    assert!(!locked.unlocked);

    let error = auth::unlock(&database, &state, "wrong-password".to_string())
        .await
        .expect_err("wrong password must fail");
    assert!(matches!(error, AppError::Unauthorized(_)));

    let failures: i64 =
        sqlx::query_scalar("SELECT failed_attempts FROM admin_credentials WHERE id = 1")
            .fetch_one(database.pool())
            .await
            .expect("read failures");
    assert_eq!(failures, 1);

    let unlocked = auth::unlock(&database, &state, "correct-horse-battery".to_string())
        .await
        .expect("unlock with correct password");
    assert!(unlocked.unlocked);

    let failures: i64 =
        sqlx::query_scalar("SELECT failed_attempts FROM admin_credentials WHERE id = 1")
            .fetch_one(database.pool())
            .await
            .expect("read failures after unlock");
    assert_eq!(failures, 0);

    let error = auth::change_password(
        &database,
        &state,
        "wrong-password".to_string(),
        "new-password-123".to_string(),
    )
    .await
    .expect_err("wrong current password must fail");
    assert!(matches!(error, AppError::Unauthorized(_)));

    auth::change_password(
        &database,
        &state,
        "correct-horse-battery".to_string(),
        "new-password-123".to_string(),
    )
    .await
    .expect("change password");

    auth::lock(&database, &state).await.expect("lock app");
    let old = auth::unlock(&database, &state, "correct-horse-battery".to_string()).await;
    assert!(matches!(old, Err(AppError::Unauthorized(_))));
    let unlocked = auth::unlock(&database, &state, "new-password-123".to_string())
        .await
        .expect("unlock with new password");
    assert!(unlocked.unlocked);

    let actions = audit_actions(&database).await;
    for expected in [
        "admin_setup",
        "admin_lock",
        "admin_unlock_failed",
        "admin_unlock",
        "admin_password_changed",
    ] {
        assert!(
            actions.contains(&expected.to_string()),
            "missing audit action {expected}: {actions:?}"
        );
    }
}

#[tokio::test]
async fn unlock_is_rate_limited_after_five_failures() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_default(&database, &state).await;
    auth::lock(&database, &state).await.expect("lock app");

    for attempt in 1..=5 {
        let result = auth::unlock(&database, &state, "wrong-password".to_string()).await;
        assert!(
            matches!(result, Err(AppError::Unauthorized(_))),
            "attempt {attempt} should be a normal unauthorized error"
        );
    }

    let result = auth::unlock(&database, &state, "wrong-password".to_string()).await;
    match result {
        Err(AppError::RateLimited {
            retry_after_seconds,
            ..
        }) => assert_eq!(retry_after_seconds, 1),
        other => panic!("expected rate limit on sixth failure, got {other:?}"),
    }

    let row =
        sqlx::query("SELECT failed_attempts, locked_until FROM admin_credentials WHERE id = 1")
            .fetch_one(database.pool())
            .await
            .expect("read attempt state");
    let failures: i64 = row.get("failed_attempts");
    let locked_until: Option<String> = row.get("locked_until");
    assert_eq!(failures, 6);
    assert!(locked_until.is_some());

    let result = auth::unlock(&database, &state, "correct-horse-battery".to_string()).await;
    assert!(matches!(result, Err(AppError::RateLimited { .. })));

    sqlx::query("UPDATE admin_credentials SET locked_until = NULL WHERE id = 1")
        .execute(database.pool())
        .await
        .expect("clear lock for schedule test");

    let result = auth::unlock(&database, &state, "wrong-password".to_string()).await;
    match result {
        Err(AppError::RateLimited {
            retry_after_seconds,
            ..
        }) => assert_eq!(retry_after_seconds, 2),
        other => panic!("expected doubling delay on seventh failure, got {other:?}"),
    }

    sqlx::query("UPDATE admin_credentials SET locked_until = NULL WHERE id = 1")
        .execute(database.pool())
        .await
        .expect("clear lock before successful unlock");

    let unlocked = auth::unlock(&database, &state, "correct-horse-battery".to_string())
        .await
        .expect("unlock after clearing lock");
    assert!(unlocked.unlocked);

    let failures: i64 =
        sqlx::query_scalar("SELECT failed_attempts FROM admin_credentials WHERE id = 1")
            .fetch_one(database.pool())
            .await
            .expect("read failures after successful unlock");
    assert_eq!(failures, 0);

    assert!(
        audit_actions(&database)
            .await
            .contains(&"admin_rate_limited".to_string())
    );
}

#[tokio::test]
async fn inactivity_expires_the_session_server_side() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_default(&database, &state).await;

    settings_store::set_encrypted(&database, &TEST_KEY, crypto::INACTIVITY_SETTING, "1")
        .await
        .expect("set inactivity minutes");

    let expired = auth::status_at(
        &database,
        &state,
        Instant::now() + Duration::from_secs(61),
        false,
    )
    .await
    .expect("read expired status");
    assert!(!expired.unlocked);
    assert_eq!(expired.inactive_lock_minutes, 1);

    let row = sqlx::query(
        "SELECT details_json FROM activity_logs WHERE action = 'admin_lock' ORDER BY rowid DESC LIMIT 1",
    )
    .fetch_one(database.pool())
    .await
    .expect("read inactivity audit");
    let details: String = row.get("details_json");
    assert!(details.contains("inactivity"));

    let after = auth::status(&database, &state).await.expect("read status");
    assert!(!after.unlocked);
}

#[tokio::test]
async fn recovery_code_is_single_use_and_replaced() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    let issued = setup_default(&database, &state).await;
    let first_code = issued.recovery_code;

    let error = auth::reset_with_recovery(
        &database,
        &state,
        "INVALID-CODE".to_string(),
        "recovered-password-1".to_string(),
    )
    .await
    .expect_err("invalid recovery code must fail");
    assert!(matches!(error, AppError::Unauthorized(_)));

    let second = auth::reset_with_recovery(
        &database,
        &state,
        first_code.clone(),
        "recovered-password-1".to_string(),
    )
    .await
    .expect("reset with recovery code");
    assert!(second.status.unlocked);
    assert_ne!(second.recovery_code, first_code);

    let reused = auth::reset_with_recovery(
        &database,
        &state,
        first_code,
        "recovered-password-2".to_string(),
    )
    .await
    .expect_err("old recovery code must be invalid");
    assert!(matches!(reused, AppError::Unauthorized(_)));

    auth::lock(&database, &state).await.expect("lock app");
    let old_password = auth::unlock(&database, &state, "correct-horse-battery".to_string()).await;
    assert!(matches!(old_password, Err(AppError::Unauthorized(_))));

    let unlocked = auth::unlock(&database, &state, "recovered-password-1".to_string())
        .await
        .expect("unlock with recovered password");
    assert!(unlocked.unlocked);

    let third = auth::reset_with_recovery(
        &database,
        &state,
        second.recovery_code.clone(),
        "recovered-password-2".to_string(),
    )
    .await
    .expect("use the replacement code once");
    assert_ne!(third.recovery_code, second.recovery_code);

    let stored: String =
        sqlx::query_scalar("SELECT recovery_code_hash FROM admin_credentials WHERE id = 1")
            .fetch_one(database.pool())
            .await
            .expect("read recovery hash");
    assert!(!stored.contains(&third.recovery_code));
    assert!(
        audit_actions(&database)
            .await
            .contains(&"admin_recovery_used".to_string())
    );
}

#[tokio::test]
async fn display_name_change_requires_a_session_and_is_audited() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_default(&database, &state).await;

    auth::lock(&database, &state).await.expect("lock app");
    let error = auth::change_display_name(&database, &state, "Boss".to_string()).await;
    assert!(matches!(error, Err(AppError::Unauthorized(_))));

    auth::unlock(&database, &state, "correct-horse-battery".to_string())
        .await
        .expect("unlock");
    let status = auth::change_display_name(&database, &state, "  Boss  ".to_string())
        .await
        .expect("change display name");
    assert_eq!(status.display_name.as_deref(), Some("Boss"));

    let stored: String =
        sqlx::query_scalar("SELECT display_name FROM admin_credentials WHERE id = 1")
            .fetch_one(database.pool())
            .await
            .expect("read display name");
    assert_eq!(stored, "Boss");

    let error = auth::change_display_name(&database, &state, "   ".to_string()).await;
    assert!(matches!(error, Err(AppError::Validation(_))));

    let row = sqlx::query(
        "SELECT details_json FROM activity_logs WHERE action = 'admin_display_name_changed' ORDER BY rowid DESC LIMIT 1",
    )
    .fetch_one(database.pool())
    .await
    .expect("read display name audit");
    let details: String = row.get("details_json");
    assert!(details.contains("Boss"));
}

#[tokio::test]
async fn encrypted_settings_do_not_store_plaintext() {
    let (_temp_dir, database) = test_database().await;
    let plaintext = "company bank account 12345";

    let encrypted = crypto::encrypt_setting(&TEST_KEY, plaintext).expect("encrypt setting");
    assert!(encrypted.starts_with("enc:v1:"));
    assert!(!encrypted.contains(plaintext));
    assert_eq!(
        crypto::decrypt_setting(&TEST_KEY, &encrypted).expect("decrypt setting"),
        plaintext
    );

    let mut tampered = encrypted.clone();
    tampered.pop();
    assert!(matches!(
        crypto::decrypt_setting(&TEST_KEY, &tampered),
        Err(AppError::Internal(_))
    ));

    settings_store::set_encrypted(&database, &TEST_KEY, "company.bank", plaintext)
        .await
        .expect("store encrypted setting");
    let raw = settings_store::get_raw(&database, "company.bank")
        .await
        .expect("read raw setting")
        .expect("setting exists");
    assert!(!raw.contains(plaintext));
    let value = settings_store::get_encrypted(&database, &TEST_KEY, "company.bank")
        .await
        .expect("read encrypted setting");
    assert_eq!(value.as_deref(), Some(plaintext));
}

#[cfg(windows)]
#[tokio::test]
async fn dpapi_protects_and_unprotects_the_master_key() {
    let key = vec![42u8; 32];

    let protected = app_lib::services::dpapi::protect(&key).expect("protect with DPAPI");
    assert_ne!(protected, key);
    let unprotected =
        app_lib::services::dpapi::unprotect(&protected).expect("unprotect with DPAPI");
    assert_eq!(unprotected, key);
}
