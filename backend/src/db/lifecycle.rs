//! Storage limitation: automatic classroom retention and removal of expired
//! credentials. The schedule runs beside the HTTP server, like backups.
use super::{Database, classrooms::remove_classroom};
use crate::{
    error::Result,
    models::{RetentionCandidate, RetentionEntry, RetentionOverview},
    retention::{Day, Status, WARNING_DAYS},
};
use std::time::Duration;
use tokio::sync::watch;

/// Unused invitations are kept this long after expiry so administrators can
/// still see that they lapsed. Used invitations are kept for attribution.
const INVITATION_GRACE: i64 = 30 * 86_400;
const INTERVAL: Duration = Duration::from_secs(3_600);

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Report {
    pub(crate) sessions: u64,
    pub(crate) password_resets: u64,
    pub(crate) invitations: u64,
    /// Opaque ids of classrooms deleted because their retention period ended.
    pub(crate) classrooms: Vec<String>,
}

impl Database {
    async fn retention_candidates(&self) -> Result<Vec<RetentionCandidate>> {
        Ok(sqlx::query_as(
            "SELECT c.id, c.name, c.school_year, c.created_at,
             COALESCE((SELECT retention_since FROM data_lifecycle), c.created_at) retention_since,
             (SELECT COUNT(*) FROM students WHERE classroom_id=c.id) student_count,
             (SELECT t.name FROM classroom_teachers m JOIN teachers t ON t.id=m.teacher_id
              WHERE m.classroom_id=c.id AND m.role='owner') owner_name
             FROM classrooms c
             ORDER BY c.created_at, c.id",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// Classes due for deletion soon and classes with unrecognized school years.
    pub(crate) async fn retention_overview(&self, now: i64) -> Result<RetentionOverview> {
        let today = Day::from_unix(now);
        let mut upcoming = Vec::new();
        let mut unrecognized = Vec::new();
        for c in self.retention_candidates().await? {
            let status =
                self.retention
                    .status(&c.school_year, c.created_at, c.retention_since, today);
            let entry = |deletion_on: Option<String>| RetentionEntry {
                id: c.id.clone(),
                name: c.name.clone(),
                school_year: c.school_year.clone(),
                owner_name: c.owner_name.clone(),
                student_count: c.student_count,
                deletion_on,
            };
            match status {
                Status::Scheduled {
                    deletion_on,
                    warning: true,
                    ..
                } => upcoming.push(entry(Some(deletion_on.to_string()))),
                Status::Unrecognized => unrecognized.push(entry(None)),
                _ => {}
            }
        }
        upcoming.sort_by(|a, b| a.deletion_on.cmp(&b.deletion_on).then(a.id.cmp(&b.id)));
        Ok(RetentionOverview {
            enabled: self.retention.enabled(),
            months: self.retention.months,
            warning_days: WARNING_DAYS,
            upcoming,
            unrecognized,
        })
    }

    /// Deletes expired credentials and classrooms whose retention ended.
    pub(crate) async fn run_lifecycle(&self, now: i64) -> Result<Report> {
        let mut report = Report {
            sessions: sqlx::query("DELETE FROM sessions WHERE expires_at<=?")
                .bind(now)
                .execute(&self.pool)
                .await?
                .rows_affected(),
            // Used reset tokens are deleted on use; only expired ones remain.
            password_resets: sqlx::query("DELETE FROM password_resets WHERE expires_at<=?")
                .bind(now)
                .execute(&self.pool)
                .await?
                .rows_affected(),
            invitations: sqlx::query(
                // Codes with redemptions stay: they record who joined with which code.
                "DELETE FROM registration_tokens
                 WHERE NOT EXISTS (SELECT 1 FROM registration_redemptions r
                                   WHERE r.token_id=registration_tokens.id)
                   AND (expires_at<=?1 OR (revoked_at IS NOT NULL AND revoked_at<=?1))",
            )
            .bind(now - INVITATION_GRACE)
            .execute(&self.pool)
            .await?
            .rows_affected(),
            classrooms: Vec::new(),
        };
        let today = Day::from_unix(now);
        for c in self.retention_candidates().await? {
            if !matches!(
                self.retention
                    .status(&c.school_year, c.created_at, c.retention_since, today),
                Status::Scheduled { due: true, .. }
            ) {
                continue;
            }
            // One transaction per class, so a failure leaves other classes intact.
            // The school year is checked again so a concurrent change cannot
            // delete a class that is no longer due.
            let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
            let unchanged: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM classrooms WHERE id=? AND school_year=?)",
            )
            .bind(&c.id)
            .bind(&c.school_year)
            .fetch_one(&mut *tx)
            .await?;
            if unchanged && remove_classroom(&mut tx, &c.id).await? {
                tx.commit().await?;
                tracing::info!(target: "tamara::security", event="classroom_deleted", reason="retention", classroom_id=%c.id);
                report.classrooms.push(c.id);
            }
        }
        if report.sessions + report.password_resets + report.invitations > 0 {
            tracing::info!(
                target: "tamara::security",
                event="expired_credentials_deleted",
                sessions=report.sessions,
                password_resets=report.password_resets,
                invitations=report.invitations
            );
        }
        Ok(report)
    }
}

/// Runs the lifecycle tasks on startup and then hourly until shutdown. A run
/// in progress finishes before shutdown completes.
pub(crate) fn start(
    db: Database,
    mut shutdown: watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            if *shutdown.borrow() {
                break;
            }
            if let Err(error) = db.run_lifecycle(crate::util::now() as i64).await {
                tracing::error!(%error, "Data lifecycle run failed; retrying in one hour");
            }
            tokio::select! {
                _ = tokio::time::sleep(INTERVAL) => {},
                _ = shutdown.changed() => break,
            }
        }
    })
}
