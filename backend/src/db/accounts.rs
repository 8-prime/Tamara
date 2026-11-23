use super::Database;
use super::privacy::notify;
use super::usage::{Metric, count};
use crate::{
    error::{Error, ErrorKind, Result, bad, missing},
    models::{Account, Invitation, NewInvitation, NoticeKind, Redemption, Registration, Teacher},
};
use std::collections::HashMap;

#[derive(sqlx::FromRow)]
pub(crate) struct SessionAccount {
    #[sqlx(flatten)]
    pub(crate) teacher: Teacher,
    pub(crate) active_today: bool,
    pub(crate) two_factor_enabled: bool,
    /// The administrator setting; the environment override is applied in auth.
    pub(crate) two_factor_required: bool,
}

impl Database {
    pub(crate) async fn teacher_count(&self) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*)
             FROM teachers",
        )
        .fetch_one(&self.pool)
        .await?)
    }

    /// The session's teacher, with daily-activity and two-factor state.
    pub(crate) async fn session_teacher(&self, token_hash: &str) -> Result<Option<SessionAccount>> {
        Ok(sqlx::query_as::<_, SessionAccount>(
            "SELECT t.id, t.name, t.email, t.is_admin,
             t.last_active_day IS date('now') AS active_today,
             EXISTS(SELECT 1 FROM totp_credentials c WHERE c.teacher_id=t.id AND c.enabled_at IS NOT NULL) AS two_factor_enabled,
             COALESCE((SELECT value='1' FROM settings WHERE key='require_two_factor'), 0) AS two_factor_required
             FROM teachers t
             JOIN sessions s ON s.teacher_id=t.id
             WHERE s.token_hash=? AND s.expires_at>unixepoch()",
        )
        .bind(token_hash)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub(crate) async fn login_account(&self, email: &str) -> Result<Option<Account>> {
        Ok(sqlx::query_as(
            "SELECT id,name,email,password_hash,is_admin FROM teachers WHERE email=?",
        )
        .bind(email)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub(crate) async fn create_session(
        &self,
        teacher: &str,
        token_hash: &str,
        password_hash: &str,
    ) -> Result<()> {
        sqlx::query(
            "DELETE
             FROM sessions
             WHERE expires_at<=unixepoch()",
        )
        .execute(&self.pool)
        .await?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let inserted = sqlx::query("INSERT INTO sessions(token_hash,teacher_id,expires_at) SELECT ?,id,unixepoch()+604800 FROM teachers WHERE id=? AND password_hash=?")
            .bind(token_hash).bind(teacher).bind(password_hash).execute(&mut *tx).await?;
        if inserted.rows_affected() != 1 {
            return Err(crate::error::Error(
                crate::error::ErrorKind::Unauthorized,
                "Zugangsdaten wurden geändert. Bitte erneut anmelden.".into(),
            ));
        }
        count(&mut *tx, Metric::SessionStarted, 1).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn delete_session(&self, token_hash: &str) -> Result<()> {
        sqlx::query(
            "DELETE
             FROM sessions
             WHERE token_hash=?",
        )
        .bind(token_hash)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Whether a code could currently be redeemed: a cheap, non-authoritative
    /// check that spares the password hash for codes that cannot succeed.
    /// `register_teacher` repeats it inside its transaction.
    pub(crate) async fn invitation_state(
        &self,
        token_hash: &str,
    ) -> Result<Option<(String, String)>> {
        Ok(sqlx::query_as(&format!(
            "SELECT id, {STATUS} AS status FROM ({CODES}) WHERE token_hash=?"
        ))
        .bind(token_hash)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Creates an account. The first account needs the setup code and becomes
    /// administrator; all later accounts redeem a registration code. Uses are
    /// counted inside the immediate transaction, so concurrent registrations
    /// cannot exceed a code's limit.
    pub(crate) async fn register_teacher(
        &self,
        name: String,
        email: String,
        password_hash: String,
        setup_token_hash: &str,
        invitation_hash: &str,
        setup_hash: Option<&str>,
    ) -> Result<Registration> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)
             FROM teachers",
        )
        .fetch_one(&mut *tx)
        .await?;
        let is_admin = count == 0;
        let invitation: Option<String> = if is_admin {
            if setup_hash != Some(setup_token_hash) {
                return Err(bad("Der Einrichtungscode ist nicht gültig."));
            }
            None
        } else {
            let state: Option<(String, String)> = sqlx::query_as(&format!(
                "SELECT id, {STATUS} AS status FROM ({CODES}) WHERE token_hash=?"
            ))
            .bind(invitation_hash)
            .fetch_optional(&mut *tx)
            .await?;
            match state {
                Some((id, status)) if status == "active" => Some(id),
                Some((id, status)) => {
                    return Ok(Registration::Rejected {
                        invitation: Some(id),
                        reason: rejection_reason(&status),
                    });
                }
                None => {
                    return Ok(Registration::Rejected {
                        invitation: None,
                        reason: "unknown",
                    });
                }
            }
        };
        let t = Teacher {
            id: crate::util::id(),
            name,
            email,
            is_admin,
        };
        sqlx::query(
            "INSERT INTO teachers(id, name, email, password_hash, is_admin)
             VALUES(?, ?, ?, ?, ?)",
        )
        .bind(&t.id)
        .bind(&t.name)
        .bind(&t.email)
        .bind(password_hash)
        .bind(is_admin)
        .execute(&mut *tx)
        .await?;
        if let Some(invitation) = &invitation {
            sqlx::query(
                "INSERT INTO registration_redemptions(token_id, teacher_id)
                 VALUES(?, ?)",
            )
            .bind(invitation)
            .bind(&t.id)
            .execute(&mut *tx)
            .await?;
        }
        super::usage::count(&mut *tx, Metric::TeacherRegistered, 1).await?;
        tx.commit().await?;
        Ok(Registration::Registered {
            teacher: t,
            invitation,
        })
    }

    pub(crate) async fn invitations(&self) -> Result<Vec<Invitation>> {
        let mut codes: Vec<Invitation> = sqlx::query_as(&format!(
            "SELECT id, label, kind, created_at, valid_from, expires_at, max_uses, uses,
                 revoked, revoked_at, {STATUS} AS status
             FROM ({CODES})
             ORDER BY created_at DESC, seq DESC"
        ))
        .fetch_all(&self.pool)
        .await?;
        let redemptions: Vec<Redemption> = sqlx::query_as(
            "SELECT r.token_id, r.teacher_id, t.name, r.redeemed_at
             FROM registration_redemptions r
             LEFT JOIN teachers t ON t.id=r.teacher_id
             ORDER BY r.redeemed_at, r.id",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut by_code: HashMap<String, Vec<Redemption>> = HashMap::new();
        for redemption in redemptions {
            by_code
                .entry(redemption.token_id.clone())
                .or_default()
                .push(redemption);
        }
        for code in &mut codes {
            code.redemptions = by_code.remove(&code.id).unwrap_or_default();
        }
        Ok(codes)
    }

    pub(crate) async fn create_invitation(
        &self,
        code: &NewInvitation,
        token_hash: &str,
        teacher: &str,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO registration_tokens(id, label, token_hash, created_by, kind,
                 valid_from, expires_at, max_uses)
             VALUES(?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&code.id)
        .bind(&code.label)
        .bind(token_hash)
        .bind(teacher)
        .bind(if code.reusable { "reusable" } else { "single" })
        .bind(code.valid_from)
        .bind(code.expires_at)
        .bind(code.max_uses)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Revokes a code that is not already revoked or used up. Previous
    /// redemptions and the accounts they created are unaffected.
    pub(crate) async fn revoke_invitation(&self, id: &str) -> Result<()> {
        if sqlx::query(
            "UPDATE registration_tokens
             SET revoked=1, revoked_at=unixepoch()
             WHERE id=? AND revoked=0
                 AND (max_uses IS NULL OR max_uses >
                     (SELECT COUNT(*) FROM registration_redemptions WHERE token_id=registration_tokens.id))",
        )
        .bind(id)
        .execute(&self.pool)
        .await?
        .rows_affected()
            != 1
        {
            return Err(missing());
        }
        Ok(())
    }
}

/// Every code with its number of redemptions (`uses`) and insertion order (`seq`).
const CODES: &str = "SELECT t.*, t.rowid AS seq,
     (SELECT COUNT(*) FROM registration_redemptions r WHERE r.token_id=t.id) AS uses
     FROM registration_tokens t";
/// A code's precise state; only `active` codes can be redeemed. The validity
/// window includes `valid_from` and excludes `expires_at`.
const STATUS: &str = "CASE
     WHEN revoked=1 THEN 'revoked'
     WHEN max_uses IS NOT NULL AND uses>=max_uses THEN 'exhausted'
     WHEN expires_at<=unixepoch() THEN 'expired'
     WHEN valid_from>unixepoch() THEN 'scheduled'
     ELSE 'active' END";

fn rejection_reason(status: &str) -> &'static str {
    match status {
        "revoked" => "revoked",
        "exhausted" => "exhausted",
        "expired" => "expired",
        "scheduled" => "not_yet_valid",
        _ => "unknown",
    }
}

impl Database {
    pub(crate) async fn accounts(&self) -> Result<Vec<crate::models::AccountSummary>> {
        Ok(sqlx::query_as("SELECT id,name,email,is_admin,created_at,(SELECT COUNT(*) FROM classroom_teachers WHERE teacher_id=teachers.id AND role='owner') owned_classrooms,EXISTS(SELECT 1 FROM totp_credentials WHERE teacher_id=teachers.id AND enabled_at IS NOT NULL) two_factor_enabled FROM teachers ORDER BY name,id").fetch_all(&self.pool).await?)
    }

    pub(crate) async fn account_deletion(
        &self,
        target: &str,
    ) -> Result<crate::models::AccountDeletion> {
        let t: Teacher = sqlx::query_as("SELECT id,name,email,is_admin FROM teachers WHERE id=?")
            .bind(target)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(missing)?;
        let owned_classrooms = sqlx::query_as("SELECT c.id,c.name,(SELECT COUNT(*) FROM students WHERE classroom_id=c.id) student_count FROM classrooms c JOIN classroom_teachers m ON m.classroom_id=c.id WHERE m.teacher_id=? AND m.role='owner' ORDER BY c.id").bind(target).fetch_all(&self.pool).await?;
        Ok(crate::models::AccountDeletion {
            id: t.id,
            name: t.name,
            email: t.email,
            owned_classrooms,
        })
    }

    pub(crate) async fn delete_account(
        &self,
        actor: &str,
        target: &str,
        password_hash: &str,
        confirmed_classes: &[String],
    ) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let allowed: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM teachers WHERE id=? AND password_hash=? AND (id=? OR is_admin=1))").bind(actor).bind(password_hash).bind(target).fetch_one(&mut *tx).await?;
        if !allowed {
            return Err(crate::error::Error(
                crate::error::ErrorKind::Forbidden,
                "Keine Berechtigung oder Zugangsdaten wurden geändert.".into(),
            ));
        }
        let admin: bool = sqlx::query_scalar("SELECT is_admin FROM teachers WHERE id=?")
            .bind(target)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(missing)?;
        if admin
            && sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM teachers WHERE is_admin=1")
                .fetch_one(&mut *tx)
                .await?
                <= 1
        {
            return Err(bad(
                "Das letzte Administrationskonto kann nicht gelöscht werden. Ernenne zuerst eine andere Administration.",
            ));
        }
        let classes: Vec<String> = sqlx::query_scalar("SELECT classroom_id FROM classroom_teachers WHERE teacher_id=? AND role='owner' ORDER BY classroom_id").bind(target).fetch_all(&mut *tx).await?;
        let mut confirmed = confirmed_classes.to_vec();
        confirmed.sort();
        if classes != confirmed {
            return Err(crate::error::Error(
                crate::error::ErrorKind::Conflict,
                "Die Klassen haben sich geändert. Bitte die Löschung erneut prüfen.".into(),
            ));
        }
        for class in classes {
            super::classrooms::remove_classroom(&mut tx, &class).await?;
        }
        // Codes issued by the deleted account stop working. Redemption records
        // stay for the audit trail; their account reference becomes null.
        sqlx::query(
            "UPDATE registration_tokens SET revoked=1, revoked_at=unixepoch()
             WHERE created_by=? AND revoked=0",
        )
        .bind(target)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM teachers WHERE id=?")
            .bind(target)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn set_account_admin(
        &self,
        actor: &str,
        target: &str,
        is_admin: bool,
    ) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let allowed: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM teachers WHERE id=? AND is_admin=1)")
                .bind(actor)
                .fetch_one(&mut *tx)
                .await?;
        if !allowed {
            return Err(crate::error::Error(
                crate::error::ErrorKind::Forbidden,
                "Nur für Administratoren.".into(),
            ));
        }
        let current: bool = sqlx::query_scalar("SELECT is_admin FROM teachers WHERE id=?")
            .bind(target)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(missing)?;
        if current
            && !is_admin
            && sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM teachers WHERE is_admin=1")
                .fetch_one(&mut *tx)
                .await?
                <= 1
        {
            return Err(bad(
                "Mindestens ein Administrationskonto muss bestehen bleiben.",
            ));
        }
        sqlx::query("UPDATE teachers SET is_admin=? WHERE id=?")
            .bind(is_admin)
            .bind(target)
            .execute(&mut *tx)
            .await?;
        if current != is_admin {
            let kind = if is_admin {
                NoticeKind::AdminGranted
            } else {
                NoticeKind::AdminRevoked
            };
            notify(&mut tx, actor, target, kind).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn issue_password_reset(
        &self,
        actor: &str,
        target: &str,
        token_hash: &str,
    ) -> Result<i64> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let allowed: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM teachers WHERE id=? AND is_admin=1)")
                .bind(actor)
                .fetch_one(&mut *tx)
                .await?;
        if !allowed {
            return Err(crate::error::Error(
                crate::error::ErrorKind::Forbidden,
                "Nur für Administratoren.".into(),
            ));
        }
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM teachers WHERE id=?)")
            .bind(target)
            .fetch_one(&mut *tx)
            .await?;
        if !exists {
            return Err(missing());
        }
        let expires: i64 = sqlx::query_scalar("INSERT INTO password_resets(token_hash,teacher_id,expires_at) VALUES(?,?,unixepoch()+3600) ON CONFLICT(teacher_id) DO UPDATE SET token_hash=excluded.token_hash,expires_at=excluded.expires_at RETURNING expires_at").bind(token_hash).bind(target).fetch_one(&mut *tx).await?;
        notify(&mut tx, actor, target, NoticeKind::PasswordResetIssued).await?;
        tx.commit().await?;
        Ok(expires)
    }

    pub(crate) async fn reset_password(
        &self,
        token_hash: &str,
        password_hash: &str,
    ) -> Result<String> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let teacher: String = sqlx::query_scalar("DELETE FROM password_resets WHERE token_hash=? AND expires_at>unixepoch() RETURNING teacher_id").bind(token_hash).fetch_optional(&mut *tx).await?.ok_or_else(|| bad("Der Link ist ungültig oder abgelaufen. Bitte einen neuen Link anfordern."))?;
        sqlx::query("UPDATE teachers SET password_hash=? WHERE id=?")
            .bind(password_hash)
            .bind(&teacher)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM sessions WHERE teacher_id=?")
            .bind(&teacher)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(teacher)
    }
}

impl Database {
    pub(crate) async fn valid_password_reset(&self, token_hash: &str) -> Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM password_resets WHERE token_hash=? AND expires_at>unixepoch())").bind(token_hash).fetch_one(&self.pool).await?)
    }
}

impl Database {
    /// Changes the login email. Users prove their identity with the password hash
    /// they just confirmed; administrators may change any account.
    pub(crate) async fn change_email(
        &self,
        actor: &str,
        target: &str,
        password_hash: Option<&str>,
        email: &str,
    ) -> Result<Teacher> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let allowed: bool =
            match password_hash {
                Some(password_hash) => sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM teachers WHERE id=? AND id=? AND password_hash=?)",
                )
                .bind(actor)
                .bind(target)
                .bind(password_hash)
                .fetch_one(&mut *tx)
                .await?,
                None => {
                    sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM teachers WHERE id=? AND is_admin=1)",
                    )
                    .bind(actor)
                    .fetch_one(&mut *tx)
                    .await?
                }
            };
        if !allowed {
            return Err(Error(
                ErrorKind::Forbidden,
                "Keine Berechtigung oder Zugangsdaten wurden geändert.".into(),
            ));
        }
        let taken: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM teachers WHERE email=? AND id<>?)")
                .bind(email)
                .bind(target)
                .fetch_one(&mut *tx)
                .await?;
        if taken {
            return Err(Error(
                ErrorKind::Conflict,
                "Diese E-Mail-Adresse wird bereits verwendet.".into(),
            ));
        }
        let previous: Option<String> = sqlx::query_scalar("SELECT email FROM teachers WHERE id=?")
            .bind(target)
            .fetch_optional(&mut *tx)
            .await?;
        let teacher: Teacher = sqlx::query_as(
            "UPDATE teachers SET email=? WHERE id=? RETURNING id,name,email,is_admin",
        )
        .bind(email)
        .bind(target)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(missing)?;
        if password_hash.is_none() && previous.as_deref() != Some(email) {
            notify(&mut tx, actor, target, NoticeKind::EmailChanged).await?;
        }
        tx.commit().await?;
        Ok(teacher)
    }

    /// Replaces the password, ends every other session and voids pending reset links.
    pub(crate) async fn change_password(
        &self,
        teacher: &str,
        current_hash: &str,
        new_hash: &str,
        keep_session: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let updated =
            sqlx::query("UPDATE teachers SET password_hash=? WHERE id=? AND password_hash=?")
                .bind(new_hash)
                .bind(teacher)
                .bind(current_hash)
                .execute(&mut *tx)
                .await?;
        if updated.rows_affected() != 1 {
            return Err(Error(
                ErrorKind::Forbidden,
                "Zugangsdaten wurden geändert. Bitte erneut anmelden.".into(),
            ));
        }
        sqlx::query("DELETE FROM sessions WHERE teacher_id=? AND token_hash<>?")
            .bind(teacher)
            .bind(keep_session)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM password_resets WHERE teacher_id=?")
            .bind(teacher)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
}
