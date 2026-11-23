//! Storage for TOTP credentials, recovery codes and the school-wide 2FA policy.
//! Secrets arrive here already encrypted; this module never sees plaintext.
use super::Database;
use crate::error::{Error, ErrorKind, Result, bad, missing};

const REQUIRE_TWO_FACTOR: &str = "require_two_factor";

pub(crate) struct StoredSecret {
    pub(crate) ciphertext: Vec<u8>,
    pub(crate) enabled: bool,
}

#[derive(serde::Serialize)]
pub(crate) struct TwoFactorStatus {
    pub(crate) enabled: bool,
    pub(crate) pending: bool,
    pub(crate) recovery_codes_remaining: i64,
}

fn changed_credentials() -> Error {
    Error(
        ErrorKind::Forbidden,
        "Keine Berechtigung oder Zugangsdaten wurden geändert.".into(),
    )
}

impl Database {
    pub(crate) async fn two_factor_status(&self, teacher: &str) -> Result<TwoFactorStatus> {
        let (enabled, pending, recovery_codes_remaining): (bool, bool, i64) = sqlx::query_as(
            "SELECT
             EXISTS(SELECT 1 FROM totp_credentials WHERE teacher_id=?1 AND enabled_at IS NOT NULL),
             EXISTS(SELECT 1 FROM totp_credentials WHERE teacher_id=?1 AND enabled_at IS NULL),
             (SELECT COUNT(*) FROM totp_recovery_codes WHERE teacher_id=?1 AND used_at IS NULL)",
        )
        .bind(teacher)
        .fetch_one(&self.pool)
        .await?;
        Ok(TwoFactorStatus {
            enabled,
            pending,
            recovery_codes_remaining,
        })
    }

    pub(crate) async fn totp_enabled(&self, teacher: &str) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM totp_credentials WHERE teacher_id=? AND enabled_at IS NOT NULL)",
        )
        .bind(teacher)
        .fetch_one(&self.pool)
        .await?)
    }

    pub(crate) async fn totp_secret(&self, teacher: &str) -> Result<Option<StoredSecret>> {
        Ok(sqlx::query_as::<_, (Vec<u8>, bool)>(
            "SELECT secret_ciphertext, enabled_at IS NOT NULL
             FROM totp_credentials
             WHERE teacher_id=?",
        )
        .bind(teacher)
        .fetch_optional(&self.pool)
        .await?
        .map(|(ciphertext, enabled)| StoredSecret {
            ciphertext,
            enabled,
        }))
    }

    /// Stores a new, not yet active secret, replacing an unconfirmed one.
    pub(crate) async fn begin_totp_enrollment(
        &self,
        teacher: &str,
        password_hash: &str,
        ciphertext: &[u8],
    ) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let allowed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM teachers WHERE id=? AND password_hash=?)",
        )
        .bind(teacher)
        .bind(password_hash)
        .fetch_one(&mut *tx)
        .await?;
        if !allowed {
            return Err(changed_credentials());
        }
        let inserted = sqlx::query(
            "INSERT INTO totp_credentials(teacher_id,secret_ciphertext) VALUES(?,?)
             ON CONFLICT(teacher_id) DO UPDATE
             SET secret_ciphertext=excluded.secret_ciphertext, created_at=unixepoch(), last_used_step=NULL
             WHERE enabled_at IS NULL",
        )
        .bind(teacher)
        .bind(ciphertext)
        .execute(&mut *tx)
        .await?;
        if inserted.rows_affected() != 1 {
            return Err(Error(
                ErrorKind::Conflict,
                "Die Zwei-Faktor-Anmeldung ist bereits eingerichtet.".into(),
            ));
        }
        tx.commit().await?;
        Ok(())
    }

    /// Activates the pending secret that the confirmed code was checked against
    /// and replaces the recovery codes, in one transaction.
    pub(crate) async fn confirm_totp_enrollment(
        &self,
        teacher: &str,
        ciphertext: &[u8],
        step: u64,
        recovery_hashes: &[String],
    ) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let updated = sqlx::query(
            "UPDATE totp_credentials SET enabled_at=unixepoch(), last_used_step=?
             WHERE teacher_id=? AND secret_ciphertext=? AND enabled_at IS NULL",
        )
        .bind(step as i64)
        .bind(teacher)
        .bind(ciphertext)
        .execute(&mut *tx)
        .await?;
        if updated.rows_affected() != 1 {
            return Err(Error(
                ErrorKind::Conflict,
                "Die Einrichtung wurde zwischenzeitlich geändert. Bitte neu starten.".into(),
            ));
        }
        replace_codes(&mut tx, teacher, recovery_hashes).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Records an accepted time step. Fails for the same or an earlier step,
    /// so each code works once per account, also under concurrent requests.
    pub(crate) async fn use_totp_step(&self, teacher: &str, step: u64) -> Result<bool> {
        Ok(sqlx::query(
            "UPDATE totp_credentials SET last_used_step=?1
             WHERE teacher_id=?2 AND enabled_at IS NOT NULL
                 AND (last_used_step IS NULL OR last_used_step<?1)",
        )
        .bind(step as i64)
        .bind(teacher)
        .execute(&self.pool)
        .await?
        .rows_affected()
            == 1)
    }

    /// Consumes an unused recovery code of an account with active 2FA.
    pub(crate) async fn use_recovery_code(&self, teacher: &str, code_hash: &str) -> Result<bool> {
        Ok(sqlx::query(
            "UPDATE totp_recovery_codes SET used_at=unixepoch()
             WHERE teacher_id=? AND code_hash=? AND used_at IS NULL
                 AND EXISTS(SELECT 1 FROM totp_credentials WHERE teacher_id=totp_recovery_codes.teacher_id AND enabled_at IS NOT NULL)",
        )
        .bind(teacher)
        .bind(code_hash)
        .execute(&self.pool)
        .await?
        .rows_affected()
            == 1)
    }

    pub(crate) async fn replace_recovery_codes(
        &self,
        teacher: &str,
        password_hash: &str,
        recovery_hashes: &[String],
    ) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let allowed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM teachers t JOIN totp_credentials c ON c.teacher_id=t.id
             WHERE t.id=? AND t.password_hash=? AND c.enabled_at IS NOT NULL)",
        )
        .bind(teacher)
        .bind(password_hash)
        .fetch_one(&mut *tx)
        .await?;
        if !allowed {
            return Err(changed_credentials());
        }
        replace_codes(&mut tx, teacher, recovery_hashes).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Removes the account's own 2FA after it proved password and second factor.
    pub(crate) async fn disable_totp(&self, teacher: &str, password_hash: &str) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let allowed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM teachers WHERE id=? AND password_hash=?)",
        )
        .bind(teacher)
        .bind(password_hash)
        .fetch_one(&mut *tx)
        .await?;
        if !allowed {
            return Err(changed_credentials());
        }
        remove(&mut tx, teacher).await?;
        tx.commit().await?;
        Ok(())
    }

    /// An administrator removes another account's 2FA, e.g. after a lost device.
    pub(crate) async fn reset_totp(
        &self,
        actor: &str,
        password_hash: &str,
        target: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let allowed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM teachers WHERE id=? AND password_hash=? AND is_admin=1)",
        )
        .bind(actor)
        .bind(password_hash)
        .fetch_one(&mut *tx)
        .await?;
        if !allowed {
            return Err(changed_credentials());
        }
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM teachers WHERE id=?)")
            .bind(target)
            .fetch_one(&mut *tx)
            .await?;
        if !exists {
            return Err(missing());
        }
        if !remove(&mut tx, target).await? {
            return Err(bad(
                "Für dieses Konto ist keine Zwei-Faktor-Anmeldung eingerichtet.",
            ));
        }
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn two_factor_required_setting(&self) -> Result<bool> {
        Ok(
            sqlx::query_scalar("SELECT COALESCE((SELECT value='1' FROM settings WHERE key=?), 0)")
                .bind(REQUIRE_TWO_FACTOR)
                .fetch_one(&self.pool)
                .await?,
        )
    }

    /// Turning the requirement on needs the administrator's own 2FA first, so
    /// the setting cannot lock its author out of the administration.
    pub(crate) async fn set_two_factor_required(&self, actor: &str, required: bool) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let (admin, enrolled): (bool, bool) = sqlx::query_as(
            "SELECT
             EXISTS(SELECT 1 FROM teachers WHERE id=?1 AND is_admin=1),
             EXISTS(SELECT 1 FROM totp_credentials WHERE teacher_id=?1 AND enabled_at IS NOT NULL)",
        )
        .bind(actor)
        .fetch_one(&mut *tx)
        .await?;
        if !admin {
            return Err(Error(
                ErrorKind::Forbidden,
                "Nur für Administratoren.".into(),
            ));
        }
        if required && !enrolled {
            return Err(bad(
                "Richte zuerst die Zwei-Faktor-Anmeldung für dein eigenes Konto ein.",
            ));
        }
        sqlx::query(
            "INSERT INTO settings(key,value) VALUES(?,?)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        )
        .bind(REQUIRE_TWO_FACTOR)
        .bind(if required { "1" } else { "0" })
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

async fn replace_codes(
    tx: &mut sqlx::SqliteConnection,
    teacher: &str,
    recovery_hashes: &[String],
) -> Result<()> {
    sqlx::query("DELETE FROM totp_recovery_codes WHERE teacher_id=?")
        .bind(teacher)
        .execute(&mut *tx)
        .await?;
    for code_hash in recovery_hashes {
        sqlx::query("INSERT INTO totp_recovery_codes(teacher_id,code_hash) VALUES(?,?)")
            .bind(teacher)
            .bind(code_hash)
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}

/// Deletes credentials and recovery codes; true if 2FA was active.
async fn remove(tx: &mut sqlx::SqliteConnection, teacher: &str) -> Result<bool> {
    sqlx::query("DELETE FROM totp_recovery_codes WHERE teacher_id=?")
        .bind(teacher)
        .execute(&mut *tx)
        .await?;
    let enabled: Option<bool> = sqlx::query_scalar(
        "DELETE FROM totp_credentials WHERE teacher_id=? RETURNING enabled_at IS NOT NULL",
    )
    .bind(teacher)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(enabled == Some(true))
}
