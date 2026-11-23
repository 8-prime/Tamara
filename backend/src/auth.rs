//! Authentication and authorization policy, independent of Axum and cookies.
use crate::{
    db::Database,
    error::{Error, ErrorKind, Result, bad, internal},
    models::{Registration, Teacher},
    util::now,
    validation::{email, text},
};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use uuid::Uuid;

#[derive(Clone)]
pub(crate) struct Auth {
    setup_hash: Option<String>,
    attempts: Arc<Mutex<HashMap<String, (u32, u64)>>>,
}

pub(crate) struct Session {
    pub(crate) teacher: Teacher,
    pub(crate) token: String,
}

#[derive(Deserialize)]
pub(crate) struct Credentials {
    pub(crate) email: String,
    pub(crate) password: String,
    pub(crate) name: Option<String>,
    pub(crate) registration_token: Option<String>,
}

impl Auth {
    pub(crate) fn new(setup_hash: Option<String>) -> Self {
        Self {
            setup_hash,
            attempts: Arc::new(Mutex::new(HashMap::new())),
        }
    }
    pub(crate) async fn authenticate(&self, db: &Database, token: Option<&str>) -> Result<Teacher> {
        let token =
            token.ok_or_else(|| Error(ErrorKind::Unauthorized, "Bitte anmelden.".into()))?;
        let (teacher, active_today) = db
            .session_teacher(&hash(token))
            .await?
            .ok_or_else(|| Error(ErrorKind::Unauthorized, "Bitte erneut anmelden.".into()))?;
        // Usage statistics must never block a request; a missed count is acceptable.
        if !active_today && let Err(error) = db.mark_active(&teacher.id).await {
            tracing::warn!(%error, "Could not record daily activity");
        }
        Ok(teacher)
    }

    fn throttle(&self, key: &str) -> Result<()> {
        self.throttle_limit(key, 10)
    }

    /// Counts an attempt for `key`, allowing `limit` attempts per ten minutes.
    fn throttle_limit(&self, key: &str, limit: u32) -> Result<()> {
        let mut a = self.attempts.lock().map_err(internal)?;
        a.retain(|_, (_, t)| now().saturating_sub(*t) < 600);
        if a.len() > 10000 {
            return Err(Error(
                ErrorKind::TooManyRequests,
                "Bitte später erneut versuchen.".into(),
            ));
        }
        let entry = a.entry(key.into()).or_insert((0, now()));
        if entry.0 >= limit {
            return Err(Error(
                ErrorKind::TooManyRequests,
                "Zu viele Versuche. Bitte in zehn Minuten erneut versuchen.".into(),
            ));
        }
        entry.0 += 1;
        Ok(())
    }

    /// Gives back one counted attempt, e.g. after a successful registration.
    fn release(&self, key: &str) -> Result<()> {
        let mut a = self.attempts.lock().map_err(internal)?;
        if let Some(entry) = a.get_mut(key) {
            entry.0 = entry.0.saturating_sub(1);
        }
        Ok(())
    }

    /// Registers an account. `client` identifies the requesting network
    /// address (see the API's client IP extraction); it is only used as a
    /// throttling key and never stored.
    pub(crate) async fn register(
        &self,
        db: &Database,
        c: Credentials,
        client: &str,
    ) -> Result<Session> {
        let e = email(&c.email)?;
        let n = text(c.name.as_deref().unwrap_or(""), "Name", 120)?;
        Self::password_policy(&c.password)?;
        let token = c.registration_token.as_deref().unwrap_or("").trim();
        if token.is_empty() || token.len() > 256 {
            return Err(bad("Bitte einen gültigen Registrierungscode eingeben."));
        }
        let code_hash = invitation_hash(token);
        let client_key = format!("register-ip:{client}");
        let throttled = self
            .throttle_limit(&client_key, REGISTRATIONS_PER_CLIENT)
            .and_then(|()| {
                self.throttle_limit(
                    &format!("register-code:{code_hash}"),
                    REGISTRATIONS_PER_CODE,
                )
            })
            .and_then(|()| self.throttle(&format!("register:{e}")));
        if let Err(error) = throttled {
            tracing::warn!(target: "tamara::security", event="registration_rejected", reason="throttled");
            return Err(error);
        }
        // Fail fast without hashing the password; the transaction re-checks.
        if db.teacher_count().await? != 0 {
            match db.invitation_state(&code_hash).await? {
                Some((_, status)) if status == "active" => {}
                state => {
                    let invitation = state.map(|(id, _)| id);
                    tracing::warn!(target: "tamara::security", event="registration_rejected", reason="invalid_code", invitation_id=invitation.as_deref());
                    return Err(invalid_code());
                }
            }
        }
        let ph = Self::password_hash(c.password).await?;
        match db
            .register_teacher(
                n,
                e,
                ph.clone(),
                &hash(token),
                &code_hash,
                self.setup_hash.as_deref(),
            )
            .await?
        {
            Registration::Registered {
                teacher,
                invitation,
            } => {
                self.release(&client_key)?;
                if let Some(invitation) = invitation {
                    tracing::info!(target: "tamara::security", event="invitation_redeemed", invitation_id=%invitation, account_id=%teacher.id);
                }
                self.session(db, teacher, &ph).await
            }
            Registration::Rejected { invitation, reason } => {
                tracing::warn!(target: "tamara::security", event="registration_rejected", reason, invitation_id=invitation.as_deref());
                Err(invalid_code())
            }
        }
    }

    pub(crate) async fn login(&self, db: &Database, c: Credentials) -> Result<Session> {
        let e = email(&c.email)?;
        if c.password.len() > 256 {
            return Err(bad("Ungültige Zugangsdaten."));
        }
        self.throttle(&format!("login:{e}"))?;
        let account = db.login_account(&e).await?;
        // Verify a dummy hash as well, so unknown emails follow the expensive path.
        const DUMMY_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHRzb21lc2FsdA$EUPjH8QwGhB2Dlmtj1OTpk7+re9ffj+pRYmPo20RUD0";
        let ph = account
            .as_ref()
            .map(|account| account.password_hash.clone())
            .unwrap_or_else(|| DUMMY_HASH.into());
        let ok = tokio::task::spawn_blocking(move || {
            PasswordHash::new(&ph).is_ok_and(|h| {
                Argon2::default()
                    .verify_password(c.password.as_bytes(), &h)
                    .is_ok()
            })
        })
        .await
        .map_err(internal)?;
        if !ok {
            return Err(Error(
                ErrorKind::Unauthorized,
                "E-Mail oder Passwort ist nicht richtig.".into(),
            ));
        }
        let account = account.ok_or_else(|| {
            Error(
                ErrorKind::Unauthorized,
                "E-Mail oder Passwort ist nicht richtig.".into(),
            )
        })?;
        self.attempts
            .lock()
            .map_err(internal)?
            .remove(&format!("login:{e}"));
        self.session(db, account.teacher, &account.password_hash)
            .await
    }

    fn password_policy(password: &str) -> Result<()> {
        if password.chars().count() < 12 || password.len() > 256 {
            return Err(bad(
                "Das Passwort muss mindestens 12 Zeichen lang sein (höchstens 256 Bytes).",
            ));
        }
        Ok(())
    }
    pub(crate) async fn password_hash(password: String) -> Result<String> {
        Self::password_policy(&password)?;
        tokio::task::spawn_blocking(move || {
            let salt = SaltString::encode_b64(Uuid::new_v4().as_bytes()).map_err(internal)?;
            Argon2::default()
                .hash_password(password.as_bytes(), &salt)
                .map(|h| h.to_string())
                .map_err(internal)
        })
        .await
        .map_err(internal)?
    }
    pub(crate) async fn confirm_password(
        &self,
        db: &Database,
        teacher: &Teacher,
        password: String,
    ) -> Result<String> {
        if password.len() > 256 {
            return Err(bad("Ungültiges Passwort."));
        }
        self.throttle(&format!("confirm:{}", teacher.id))?;
        let account = db
            .login_account(&teacher.email)
            .await?
            .ok_or_else(crate::error::missing)?;
        let ph = account.password_hash.clone();
        let valid = tokio::task::spawn_blocking(move || {
            PasswordHash::new(&ph).is_ok_and(|h| {
                Argon2::default()
                    .verify_password(password.as_bytes(), &h)
                    .is_ok()
            })
        })
        .await
        .map_err(internal)?;
        if !valid {
            return Err(Error(
                ErrorKind::Forbidden,
                "Das Passwort ist nicht richtig.".into(),
            ));
        }
        Ok(account.password_hash)
    }
    pub(crate) async fn reset_password(
        &self,
        db: &Database,
        token: &str,
        password: String,
    ) -> Result<String> {
        if token.len() != 64 || !token.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(bad("Ungültiger Link."));
        }
        let token_hash = hash(token);
        if !db.valid_password_reset(&token_hash).await? {
            return Err(bad("Der Link ist ungültig oder abgelaufen."));
        }
        self.throttle(&format!("password-reset:{token_hash}"))?;
        let ph = Self::password_hash(password).await?;
        let teacher = db.reset_password(&hash(token), &ph).await?;
        Ok(teacher)
    }
    /// Changes the caller's password and keeps only the session making the request.
    pub(crate) async fn change_password(
        &self,
        db: &Database,
        teacher: &Teacher,
        current: String,
        new: String,
        session_token: &str,
    ) -> Result<()> {
        Self::password_policy(&new)?;
        let proof = self.confirm_password(db, teacher, current).await?;
        let ph = Self::password_hash(new).await?;
        db.change_password(&teacher.id, &proof, &ph, &hash(session_token))
            .await
    }
    async fn session(
        &self,
        db: &Database,
        teacher: Teacher,
        password_hash: &str,
    ) -> Result<Session> {
        let token = token();
        db.create_session(&teacher.id, &hash(&token), password_hash)
            .await?;
        Ok(Session { teacher, token })
    }
    pub(crate) async fn logout(&self, db: &Database, token: Option<&str>) -> Result<()> {
        if let Some(token) = token {
            db.delete_session(&hash(token)).await?;
        }
        Ok(())
    }
    pub(crate) fn require_admin(teacher: &Teacher) -> Result<()> {
        if !teacher.is_admin {
            return Err(Error(
                ErrorKind::Forbidden,
                "Diese Funktion ist nur für Administratoren verfügbar.".into(),
            ));
        }
        Ok(())
    }
    pub(crate) async fn member(&self, db: &Database, class: &str, teacher: &str) -> Result<String> {
        db.classroom_role(class, teacher).await
    }
    pub(crate) async fn owner(&self, db: &Database, class: &str, teacher: &str) -> Result<()> {
        if self.member(db, class, teacher).await? != "owner" {
            return Err(Error(
                ErrorKind::Forbidden,
                "Nur die Klassenleitung kann Freigaben verwalten.".into(),
            ));
        }
        Ok(())
    }
}

pub(crate) fn hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}

pub(crate) fn token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

/// Registration attempts per client address in ten minutes. Successful
/// registrations are given back, so a school behind one address can onboard
/// many teachers while failed guesses stay limited.
pub(crate) const REGISTRATIONS_PER_CLIENT: u32 = 20;
/// Registration attempts per code (valid or not) in ten minutes, across all clients.
pub(crate) const REGISTRATIONS_PER_CODE: u32 = 60;

/// The single, generic rejection for codes that are unknown, not yet valid,
/// expired, revoked or used up, so callers cannot tell these apart.
fn invalid_code() -> Error {
    bad("Der Registrierungscode ist ungültig, abgelaufen oder bereits verwendet.")
}

/// Crockford base32: no I, L, O or U, so codes read aloud or typed are unambiguous.
const CODE_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const CODE_LENGTH: usize = 28;

/// A reusable join code: 28 base32 characters (140 bits from the system
/// random generator) in groups of four, e.g. `7KQ3-…`. Reusable codes live up
/// to 90 days, so they carry far more entropy than online guessing could test.
pub(crate) fn join_code() -> String {
    // Two v4 UUIDs supply 244 random bits; SHA-256 spreads them over 256 bits.
    let bytes = Sha256::digest(token().as_bytes());
    let mut code = String::with_capacity(CODE_LENGTH + CODE_LENGTH / 4);
    for i in 0..CODE_LENGTH {
        let bit = i * 5;
        let pair = u16::from(bytes[bit / 8]) << 8 | u16::from(bytes[bit / 8 + 1]);
        let value = (pair >> (11 - bit % 8)) & 0x1f;
        if i > 0 && i % 4 == 0 {
            code.push('-');
        }
        code.push(CODE_ALPHABET[usize::from(value)] as char);
    }
    code
}

/// Codes are compared case-insensitively, without spaces or dashes, and with
/// the Crockford look-alikes O→0 and I/L→1. Hexadecimal single-use tokens
/// are unchanged by this, so their stored hashes keep matching.
pub(crate) fn canonical_code(code: &str) -> String {
    code.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| match c.to_ascii_lowercase() {
            'o' => '0',
            'i' | 'l' => '1',
            c => c,
        })
        .collect()
}

/// The stored hash of a registration code.
pub(crate) fn invitation_hash(code: &str) -> String {
    hash(&canonical_code(code))
}

pub(crate) async fn setup_hash(
    db: &Database,
) -> std::result::Result<Option<String>, Box<dyn std::error::Error>> {
    if db.teacher_count().await? != 0 {
        return Ok(None);
    }
    let token = std::env::var("TAMARA_SETUP_TOKEN").unwrap_or_else(|_| token());
    if token.len() < 24 {
        return Err("TAMARA_SETUP_TOKEN must contain at least 24 characters".into());
    }
    eprintln!("\nTamara first-run setup token (creates the first administrator):\n{token}\n");
    Ok(Some(hash(&token)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloned_services_share_throttling_and_expired_attempts_are_cleared() {
        let auth = Auth::new(None);
        let clone = auth.clone();
        for _ in 0..10 {
            auth.throttle("login:teacher@example.test").unwrap();
        }
        assert!(matches!(
            clone.throttle("login:teacher@example.test"),
            Err(Error(ErrorKind::TooManyRequests, _))
        ));
        clone.throttle("login:other@example.test").unwrap();
        clone.throttle("register:teacher@example.test").unwrap();
        auth.attempts
            .lock()
            .unwrap()
            .insert("login:teacher@example.test".into(), (10, now() - 600));
        clone.throttle("login:teacher@example.test").unwrap();
    }
}
