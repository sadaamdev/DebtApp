use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{SqliteConnection, SqlitePool};
use tokio::sync::Mutex;

use crate::error::{AppError, AppResult};

pub struct Database {
    pool: SqlitePool,
    write_gate: Mutex<()>,
}

impl Database {
    pub async fn connect(path: &Path) -> AppResult<Self> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_millis(5000))
            .synchronous(SqliteSynchronous::Full);

        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await
            .map_err(AppError::from)?;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .map_err(|error| AppError::Internal(format!("database migration failed: {error}")))?;

        Ok(Self {
            pool,
            write_gate: Mutex::new(()),
        })
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub async fn write_session<T, F>(&self, operation: F) -> AppResult<T>
    where
        F: for<'a> FnOnce(
            &'a mut SqliteConnection,
        ) -> Pin<Box<dyn Future<Output = AppResult<T>> + Send + 'a>>,
    {
        let _guard = self.write_gate.lock().await;
        let mut connection = self.pool.acquire().await.map_err(AppError::from)?;

        sqlx::query("BEGIN IMMEDIATE")
            .execute(&mut *connection)
            .await
            .map_err(AppError::from)?;

        match operation(&mut connection).await {
            Ok(value) => {
                if let Err(error) = verify_invariant_on(&mut connection).await {
                    let _ = sqlx::query("ROLLBACK").execute(&mut *connection).await;
                    return Err(error);
                }

                sqlx::query("COMMIT")
                    .execute(&mut *connection)
                    .await
                    .map_err(AppError::from)?;
                Ok(value)
            }
            Err(error) => {
                let _ = sqlx::query("ROLLBACK").execute(&mut *connection).await;
                Err(error)
            }
        }
    }

    pub async fn verify_invariant(&self) -> AppResult<()> {
        let mut connection = self.pool.acquire().await.map_err(AppError::from)?;
        verify_invariant_on(&mut connection).await
    }
}

pub async fn verify_invariant_on(connection: &mut SqliteConnection) -> AppResult<()> {
    // Original-amount correction rows are history only: debts.original_amount_cents
    // already holds the corrected value, so they contribute zero to the charged sum.
    let mismatched: i64 = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM debts AS d WHERE d.current_balance_cents <> (
            d.original_amount_cents
            + COALESCE((
                SELECT SUM(CASE fa.type
                             WHEN 'increase' THEN fa.amount_cents
                             WHEN 'decrease' THEN -fa.amount_cents
                             ELSE 0
                           END)
                FROM financial_adjustments AS fa
                WHERE fa.debt_id = d.id
            ), 0)
            - COALESCE((
                SELECT SUM(pa.amount_cents)
                FROM payment_allocations AS pa
                JOIN payments AS p ON p.id = pa.payment_id
                WHERE pa.debt_id = d.id AND p.status = 'valid'
            ), 0)
        )",
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(AppError::from)?;

    if mismatched > 0 {
        return Err(AppError::Internal(
            "financial invariant violated: debt balances do not match charged minus paid"
                .to_string(),
        ));
    }

    let inconsistent: i64 = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM debts
         WHERE status <> 'cancelled'
           AND ((status = 'paid' AND current_balance_cents <> 0)
             OR (status = 'active' AND current_balance_cents = 0))",
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(AppError::from)?;

    if inconsistent > 0 {
        return Err(AppError::Internal(
            "financial invariant violated: debt status does not match balance".to_string(),
        ));
    }

    Ok(())
}
