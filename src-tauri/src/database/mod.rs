//! SQLite storage (SQLx) with embedded migrations.

use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;

use crate::error::AppResult;

pub async fn connect(db_path: &Path) -> AppResult<SqlitePool> {
    let url = format!("sqlite://{}", db_path.to_string_lossy().replace('\\', "/"));
    let options = SqliteConnectOptions::from_str(&url)?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(10));
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await?;
    migrate(&pool).await?;
    Ok(pool)
}

pub async fn migrate(pool: &SqlitePool) -> AppResult<()> {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .map_err(|e| crate::error::AppError::internal(format!("Migration de la base impossible : {e}")))?;
    Ok(())
}

/// In-memory database used by unit tests.
#[cfg(test)]
pub async fn memory() -> SqlitePool {
    let options = SqliteConnectOptions::from_str("sqlite::memory:").unwrap().foreign_keys(true);
    let pool = SqlitePoolOptions::new().max_connections(1).connect_with(options).await.unwrap();
    migrate(&pool).await.unwrap();
    pool
}

/// Current UNIX time in seconds.
pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Appends an entry to the activity feed. Failures are logged, never propagated.
pub async fn log_activity(pool: &SqlitePool, kind: &str, message: &str, media_id: Option<i64>) {
    let res = sqlx::query("INSERT INTO activity (ts, kind, message, media_id) VALUES (?, ?, ?, ?)")
        .bind(now())
        .bind(kind)
        .bind(message)
        .bind(media_id)
        .execute(pool)
        .await;
    if let Err(e) = res {
        tracing::warn!(error = %e, "activity insert failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn migrations_apply_and_activity_is_written() {
        let pool = memory().await;
        log_activity(&pool, "test", "hello", None).await;
        let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM activity").fetch_one(&pool).await.unwrap();
        assert_eq!(n, 1);
    }
}
