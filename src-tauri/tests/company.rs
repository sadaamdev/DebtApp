use app_lib::db::Database;
use app_lib::error::AppError;
use app_lib::services::auth::{self, SecurityState};
use app_lib::services::company;
use sqlx::Row;
use tempfile::TempDir;

const TEST_KEY: [u8; 32] = [11u8; 32];
const PNG_MAGIC: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00];
const JPEG_MAGIC: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00,
];

async fn test_database() -> (TempDir, Database) {
    let temp_dir = tempfile::tempdir().expect("create temporary directory");
    let path = temp_dir.path().join("test.db");
    let database = Database::connect(&path)
        .await
        .expect("connect test database");
    (temp_dir, database)
}

fn security_state() -> SecurityState {
    SecurityState::new(TEST_KEY.to_vec())
}

async fn setup_admin(database: &Database, state: &SecurityState) {
    auth::setup(
        database,
        state,
        "correct-horse-battery".to_string(),
        "Owner".to_string(),
    )
    .await
    .expect("set up administrator");
}

#[tokio::test]
async fn company_update_persists_trimmed_values_and_audits() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let settings = company::update(
        &database,
        &state,
        "  Test Company  ".to_string(),
        Some("  1 Test Road  ".to_string()),
        Some("  555-0100  ".to_string()),
    )
    .await
    .expect("update company");

    assert_eq!(settings.name, "Test Company");
    assert_eq!(settings.address.as_deref(), Some("1 Test Road"));
    assert_eq!(settings.phone.as_deref(), Some("555-0100"));
    assert_eq!(settings.logo_data_url, None);

    let loaded = company::get(&database, &state).await.expect("load company");
    assert_eq!(loaded.name, "Test Company");
    assert_eq!(loaded.address.as_deref(), Some("1 Test Road"));
    assert_eq!(loaded.phone.as_deref(), Some("555-0100"));

    for (key, expected) in [
        ("company.name", "Test Company"),
        ("company.address", "1 Test Road"),
        ("company.phone", "555-0100"),
    ] {
        let value: String = sqlx::query_scalar("SELECT value FROM app_settings WHERE key = ?")
            .bind(key)
            .fetch_one(database.pool())
            .await
            .unwrap_or_else(|error| panic!("read {key}: {error}"));
        assert_eq!(value, expected);
    }

    let audit = sqlx::query(
        "SELECT entity_type, entity_id, administrator FROM activity_logs \
         WHERE action = 'settings_company_updated'",
    )
    .fetch_one(database.pool())
    .await
    .expect("read company audit row");
    assert_eq!(audit.get::<String, _>("entity_type"), "settings");
    assert_eq!(audit.get::<String, _>("entity_id"), "company");
    assert_eq!(audit.get::<String, _>("administrator"), "Owner");
}

#[tokio::test]
async fn company_name_is_required() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let error = company::update(
        &database,
        &state,
        "   ".to_string(),
        Some("1 Test Road".to_string()),
        None,
    )
    .await
    .expect_err("blank company name must fail");
    assert!(matches!(
        error,
        AppError::Validation(message) if message.contains("company name")
    ));

    let settings_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM app_settings WHERE key LIKE 'company.%'")
            .fetch_one(database.pool())
            .await
            .expect("count company settings");
    assert_eq!(settings_count, 0);

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM activity_logs WHERE action LIKE 'settings_company%'",
    )
    .fetch_one(database.pool())
    .await
    .expect("count company audit rows");
    assert_eq!(audit_count, 0);
}

#[tokio::test]
async fn company_logo_accepts_png_and_jpeg_and_deduplicates() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    let settings = company::set_logo(&database, &state, PNG_MAGIC)
        .await
        .expect("upload png logo");
    let png_url = settings.logo_data_url.expect("png logo data url");
    assert!(png_url.starts_with("data:image/png;base64,"));

    let first_logo_id: String =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'company.logo_id'")
            .fetch_one(database.pool())
            .await
            .expect("read company logo id");

    company::set_logo(&database, &state, PNG_MAGIC)
        .await
        .expect("upload identical png logo");
    let logo_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM company_logos")
        .fetch_one(database.pool())
        .await
        .expect("count logos");
    assert_eq!(logo_count, 1, "identical bytes are stored once");

    let duplicate_logo_id: String =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'company.logo_id'")
            .fetch_one(database.pool())
            .await
            .expect("read company logo id after duplicate");
    assert_eq!(duplicate_logo_id, first_logo_id);

    let settings = company::set_logo(&database, &state, JPEG_MAGIC)
        .await
        .expect("upload jpeg logo");
    assert!(
        settings
            .logo_data_url
            .expect("jpeg logo data url")
            .starts_with("data:image/jpeg;base64,")
    );

    let jpeg_logo_id: String =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'company.logo_id'")
            .fetch_one(database.pool())
            .await
            .expect("read company logo id after jpeg");
    assert_ne!(jpeg_logo_id, first_logo_id);

    let logo_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM company_logos")
        .fetch_one(database.pool())
        .await
        .expect("count logos after jpeg");
    assert_eq!(logo_count, 2);

    let mime_type: String = sqlx::query_scalar("SELECT mime_type FROM company_logos WHERE id = ?")
        .bind(&jpeg_logo_id)
        .fetch_one(database.pool())
        .await
        .expect("read jpeg logo mime type");
    assert_eq!(mime_type, "image/jpeg");

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM activity_logs WHERE action = 'settings_company_logo_updated'",
    )
    .fetch_one(database.pool())
    .await
    .expect("count logo audit rows");
    assert_eq!(audit_count, 3, "every upload attempt is audited");
}

#[tokio::test]
async fn company_logo_rejects_invalid_type_and_oversize() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    for (bytes, label) in [
        (b"plain text".as_slice(), "plain text"),
        (b"".as_slice(), "empty bytes"),
        (vec![0u8; 2_097_153].as_slice(), "oversized png"),
    ] {
        let error = company::set_logo(&database, &state, bytes)
            .await
            .expect_err("invalid logo must fail");
        assert!(
            matches!(error, AppError::Validation(_)),
            "{label} should be a validation error"
        );
    }

    let logo_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM company_logos")
        .fetch_one(database.pool())
        .await
        .expect("count logos");
    assert_eq!(logo_count, 0);

    let logo_setting: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM app_settings WHERE key = 'company.logo_id'")
            .fetch_one(database.pool())
            .await
            .expect("count logo setting");
    assert_eq!(logo_setting, 0);

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM activity_logs WHERE action = 'settings_company_logo_updated'",
    )
    .fetch_one(database.pool())
    .await
    .expect("count logo audit rows");
    assert_eq!(audit_count, 0);
}

#[tokio::test]
async fn company_logo_remove_clears_current_logo_but_keeps_history() {
    let (_temp_dir, database) = test_database().await;
    let state = security_state();
    setup_admin(&database, &state).await;

    company::set_logo(&database, &state, PNG_MAGIC)
        .await
        .expect("upload png logo");
    company::set_logo(&database, &state, JPEG_MAGIC)
        .await
        .expect("upload jpeg logo");

    let settings = company::remove_logo(&database, &state)
        .await
        .expect("remove logo");
    assert_eq!(settings.logo_data_url, None);

    let logo_setting: String =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'company.logo_id'")
            .fetch_one(database.pool())
            .await
            .expect("read cleared logo setting");
    assert_eq!(logo_setting, "");

    let logo_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM company_logos")
        .fetch_one(database.pool())
        .await
        .expect("count retained logos");
    assert_eq!(logo_count, 2, "historical logo versions are retained");

    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM activity_logs WHERE action = 'settings_company_logo_removed'",
    )
    .fetch_one(database.pool())
    .await
    .expect("count removal audit rows");
    assert_eq!(audit_count, 1);
}
