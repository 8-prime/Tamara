//! Privacy-notice acknowledgements and notices about administrator actions.
use super::Database;
use crate::{
    error::{Result, missing},
    models::{AccountNotice, NoticeKind},
};
use sqlx::SqliteConnection;

/// Records an administrator action for the affected teacher. Called inside the
/// action's own transaction so the notice and the change commit together.
/// Changes an administrator makes to their own account need no notice.
pub(super) async fn notify(
    tx: &mut SqliteConnection,
    actor: &str,
    teacher: &str,
    kind: NoticeKind,
) -> Result<()> {
    if actor == teacher {
        return Ok(());
    }
    sqlx::query("INSERT INTO account_notices(id, teacher_id, kind) VALUES(?, ?, ?)")
        .bind(crate::util::id())
        .bind(teacher)
        .bind(kind.as_str())
        .execute(tx)
        .await?;
    Ok(())
}

impl Database {
    /// When the teacher acknowledged `version`, if ever, and whether they
    /// acknowledged any earlier version.
    pub(crate) async fn privacy_acknowledgement(
        &self,
        teacher: &str,
        version: &str,
    ) -> Result<(Option<i64>, bool)> {
        Ok(sqlx::query_as(
            "SELECT
             (SELECT acknowledged_at FROM privacy_acknowledgements WHERE teacher_id=?1 AND version=?2),
             EXISTS(SELECT 1 FROM privacy_acknowledgements WHERE teacher_id=?1 AND version<>?2)",
        )
        .bind(teacher)
        .bind(version)
        .fetch_one(&self.pool)
        .await?)
    }

    pub(crate) async fn acknowledge_privacy(&self, teacher: &str, version: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO privacy_acknowledgements(teacher_id, version)
             VALUES(?, ?)
             ON CONFLICT(teacher_id, version) DO NOTHING",
        )
        .bind(teacher)
        .bind(version)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Notices the teacher has not dismissed yet, oldest first.
    pub(crate) async fn account_notices(&self, teacher: &str) -> Result<Vec<AccountNotice>> {
        Ok(sqlx::query_as(
            "SELECT id, kind, created_at
             FROM account_notices
             WHERE teacher_id=? AND dismissed_at IS NULL
             ORDER BY created_at, rowid",
        )
        .bind(teacher)
        .fetch_all(&self.pool)
        .await?)
    }

    pub(crate) async fn dismiss_account_notice(&self, teacher: &str, id: &str) -> Result<()> {
        let dismissed = sqlx::query(
            "UPDATE account_notices
             SET dismissed_at=unixepoch()
             WHERE id=? AND teacher_id=? AND dismissed_at IS NULL",
        )
        .bind(id)
        .bind(teacher)
        .execute(&self.pool)
        .await?;
        if dismissed.rows_affected() != 1 {
            return Err(missing());
        }
        Ok(())
    }
}
