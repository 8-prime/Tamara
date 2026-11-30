//! SQLite queries, relational invariants and aggregate transactions.
pub(crate) mod accounts;
mod assessments;
mod attendance;
pub(crate) mod backup;
mod classrooms;
mod conferences;
pub(crate) mod data_exports;
pub(crate) mod exports;
mod homework;
pub(crate) mod lifecycle;
mod notes;
mod parent_conferences;
mod privacy;
mod pupil_history;
mod teaching;
pub(crate) mod totp;
pub(crate) mod usage;

use crate::{pdf, retention::Retention};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use std::{path::PathBuf, time::Duration};

#[derive(Clone)]
pub(crate) struct Database {
    pool: SqlitePool,
    retention: Retention,
}

impl Database {
    #[cfg(test)]
    pub(crate) fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            retention: Retention::default(),
        }
    }
    #[cfg(test)]
    pub(crate) fn with_retention(mut self, retention: Retention) -> Self {
        self.retention = retention;
        self
    }
}

pub(crate) async fn connect(
    url: &str,
    retention: Retention,
) -> std::result::Result<(Database, PathBuf), Box<dyn std::error::Error>> {
    let options: SqliteConnectOptions = url
        .parse::<SqliteConnectOptions>()?
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
        .busy_timeout(Duration::from_secs(10))
        // Overwrite deleted content instead of leaving it in free pages.
        .pragma("secure_delete", "ON");
    if let Some(parent) = options
        .get_filename()
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    let database_path = options.get_filename().to_owned();
    let db = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await?;
    let db = Database {
        pool: db,
        retention,
    };
    db.initialize().await?;
    Ok((db, database_path))
}

impl Database {
    pub(crate) async fn initialize(&self) -> std::result::Result<(), Box<dyn std::error::Error>> {
        // SQLite table rebuilds must not cascade-delete referencing records. No
        // requests are served during initialize(); keep this on one connection.
        let mut connection = self.pool.acquire().await?;
        sqlx::query("PRAGMA foreign_keys=OFF")
            .execute(&mut *connection)
            .await?;
        let migration = sqlx::migrate!("./migrations").run(&mut *connection).await;
        sqlx::query("PRAGMA foreign_keys=ON")
            .execute(&mut *connection)
            .await?;
        drop(connection);
        migration?;
        let mut tx = self.pool.begin().await?;
        for c in &pdf::catalog().criteria {
            sqlx::query(
                "INSERT INTO math_criteria(id, label, domain, section, level, page, x, y)
             VALUES(?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id)
             DO UPDATE
             SET label=excluded.label, domain=excluded.domain, section=excluded.section,
             level=excluded.level, page=excluded.page, x=excluded.x, y=excluded.y",
            )
            .bind(&c.id)
            .bind(&c.label)
            .bind(&c.domain)
            .bind(&c.section)
            .bind(&c.level)
            .bind(c.page)
            .bind(c.x)
            .bind(c.y)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn connections_overwrite_deleted_content() {
        let path =
            std::env::temp_dir().join(format!("tamara-secure-delete-{}.sqlite", crate::util::id()));
        let (db, _) = super::connect(&format!("sqlite:{}", path.display()), Default::default())
            .await
            .unwrap();
        for _ in 0..3 {
            let enabled: i64 = sqlx::query_scalar("PRAGMA secure_delete")
                .fetch_one(&db.pool)
                .await
                .unwrap();
            assert_eq!(enabled, 1);
        }
        db.pool.close().await;
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }
}
