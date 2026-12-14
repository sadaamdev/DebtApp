use crate::db::Database;
use crate::error::AppResult;
use crate::services::crypto;
use sqlx::SqliteConnection;

pub async fn get_raw(db: &Database, key: &str) -> AppResult<Option<String>> {
    let value = sqlx::query_scalar("SELECT value FROM app_settings WHERE key = ?")
        .bind(key)
        .fetch_optional(db.pool())
        .await?;

    Ok(value)
}

pub async fn set_raw(db: &Database, key: &str, value: &str) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO app_settings (key, value, updated_at) VALUES (?, ?, ?) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(key)
    .bind(value)
    .bind(crypto::now_iso())
    .execute(db.pool())
    .await?;

    Ok(())
}

pub async fn get_raw_on(connection: &mut SqliteConnection, key: &str) -> AppResult<Option<String>> {
    let value = sqlx::query_scalar("SELECT value FROM app_settings WHERE key = ?")
        .bind(key)
        .fetch_optional(&mut *connection)
        .await?;

    Ok(value)
}

pub async fn set_raw_on(
    connection: &mut SqliteConnection,
    key: &str,
    value: &str,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO app_settings (key, value, updated_at) VALUES (?, ?, ?) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(key)
    .bind(value)
    .bind(crypto::now_iso())
    .execute(&mut *connection)
    .await?;

    Ok(())
}

pub async fn get_encrypted(
    db: &Database,
    master_key: &[u8],
    key: &str,
) -> AppResult<Option<String>> {
    match get_raw(db, key).await? {
        Some(value) => Ok(Some(crypto::decrypt_setting(master_key, &value)?)),
        None => Ok(None),
    }
}

pub async fn set_encrypted(
    db: &Database,
    master_key: &[u8],
    key: &str,
    value: &str,
) -> AppResult<()> {
    let protected = crypto::encrypt_setting(master_key, value)?;
    set_raw(db, key, &protected).await
}
