//! Authentication and authorization policy, independent of Axum and cookies.
use crate::{
    db::Database,
    error::{Error, ErrorKind, Result, bad, internal},
    models::{Registration, Teacher},
    totp::{self, SecretKey},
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

/// Pending-login challenges expire after five minutes.
const CHALLENGE_SECONDS: u64 = 300;
/// Code attempts per challenge before it is discarded.
const CHALLENGE_ATTEMPTS: u32 = 5;

#[derive(Clone)]
pub(crate) struct Auth {
    setup_hash: Option<String>,
    attempts: Arc<Mutex<HashMap<String, (u32, u64)>>>,
    /// Keyed by the SHA-256 hash of the challenge token handed to the client.
    challenges: Arc<Mutex<HashMap<String, Challenge>>>,
    secret_key: SecretKey,
    require_two_factor: bool,
    /// Tests freeze the TOTP clock (seconds; 0 uses the system clock).
    #[cfg(test)]
    totp_clock: Arc<std::sync::atomic::AtomicU64>,
}

struct Challenge {
    teacher: Teacher,
    /// The password hash that was verified; the session is only created while
    /// it is still current, so a concurrent password reset wins.
    password_hash: String,
    expires_at: u64,
    attempts: u32,
}

pub(crate) struct Session {
    pub(crate) teacher: Teacher,
    pub(crate) token: String,
}

pub(crate) enum Login {
    Session(Session),
    /// The password was correct; a second factor must follow with this token.
    SecondFactor {
        challenge: String,
    },
}

/// A signed-in teacher before the 2FA requirement is enforced.
#[derive(serde::Serialize)]
pub(crate) struct Identity {
    #[serde(flatten)]
    pub(crate) teacher: Teacher,
    pub(crate) two_factor_enabled: bool,
    pub(crate) two_factor_setup_required: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SecondFactor {
    Totp,
    RecoveryCode,
}

#[derive(serde::Serialize)]
pub(crate) struct Enrollment {
    pub(crate) secret: String,
    pub(crate) otpauth_uri: String,
    pub(crate) qr_svg: String,
}

#[derive(serde::Serialize)]
pub(crate) struct TwoFactorPolicy {
    /// The administrator setting stored in the database.
    pub(crate) required: bool,
    /// `TAMARA_REQUIRE_2FA=1` requires 2FA regardless of the setting.
    pub(crate) required_by_environment: bool,
}

#[derive(Deserialize)]
pub(crate) struct Credentials {
    pub(crate) email: String,
    pub(crate) password: String,
    pub(crate) name: Option<String>,
    pub(crate) registration_token: Option<String>,
}

impl Auth {
    /// For tests: a random secret key and no environment override.
    #[cfg(test)]
    pub(crate) fn new(setup_hash: Option<String>) -> Self {
        Self::with_secret_key(setup_hash, SecretKey::random(), false)
    }
    pub(crate) fn with_secret_key(
        setup_hash: Option<String>,
        secret_key: SecretKey,
        require_two_factor: bool,
    ) -> Self {
        Self {
            setup_hash,
            attempts: Arc::new(Mutex::new(HashMap::new())),
            challenges: Arc::new(Mutex::new(HashMap::new())),
            secret_key,
            require_two_factor,
            #[cfg(test)]
            totp_clock: Arc::default(),
        }
    }
    #[cfg(test)]
    pub(crate) fn freeze_totp_clock(&self, unix_time: u64) {
        self.totp_clock
            .store(unix_time, std::sync::atomic::Ordering::Relaxed);
    }
    fn totp_time(&self) -> u64 {
        #[cfg(test)]
        {
            let frozen = self.totp_clock.load(std::sync::atomic::Ordering::Relaxed);
            if frozen != 0 {
                return frozen;
            }
        }
        now()
    }
    /// The signed-in teacher, without enforcing the 2FA requirement. Only the
    /// account status, enrollment and logout use this directly.
    pub(crate) async fn identify(&self, db: &Database, token: Option<&str>) -> Result<Identity> {
        let token =
            token.ok_or_else(|| Error(ErrorKind::Unauthorized, "Bitte anmelden.".into()))?;
        let account = db
            .session_teacher(&hash(token))
            .await?
            .ok_or_else(|| Error(ErrorKind::Unauthorized, "Bitte erneut anmelden.".into()))?;
        // Usage statistics must never block a request; a missed count is acceptable.
        if !account.active_today
            && let Err(error) = db.mark_active(&account.teacher.id).await
        {
            tracing::warn!(%error, "Could not record daily activity");
        }
        Ok(Identity {
            two_factor_setup_required: !account.two_factor_enabled
                && (self.require_two_factor || account.two_factor_required),
            two_factor_enabled: account.two_factor_enabled,
            teacher: account.teacher,
        })
    }
    /// The signed-in teacher; fails while required 2FA has not been set up.
    pub(crate) async fn authenticate(&self, db: &Database, token: Option<&str>) -> Result<Teacher> {
        let identity = self.identify(db, token).await?;
        if identity.two_factor_setup_required {
            return Err(Error(
                ErrorKind::TwoFactorSetupRequired,
                "Bitte richte zuerst die Zwei-Faktor-Anmeldung ein.".into(),
            ));
        }
        Ok(identity.teacher)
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

    pub(crate) async fn login(&self, db: &Database, c: Credentials) -> Result<Login> {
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
        if db.totp_enabled(&account.teacher.id).await? {
            // No session yet: only a hashed, short-lived, single-use challenge.
            let challenge = token();
            let mut challenges = self.challenges.lock().map_err(internal)?;
            challenges.retain(|_, c| c.expires_at > now());
            if challenges.len() > 10000 {
                return Err(Error(
                    ErrorKind::TooManyRequests,
                    "Bitte später erneut versuchen.".into(),
                ));
            }
            challenges.insert(
                hash(&challenge),
                Challenge {
                    teacher: account.teacher,
                    password_hash: account.password_hash,
                    expires_at: now() + CHALLENGE_SECONDS,
                    attempts: 0,
                },
            );
            return Ok(Login::SecondFactor { challenge });
        }
        Ok(Login::Session(
            self.session(db, account.teacher, &account.password_hash)
                .await?,
        ))
    }

    /// Second login step: a TOTP code or an unused recovery code for the
    /// challenge issued after the password. Returns the factor that was used.
    pub(crate) async fn complete_login(
        &self,
        db: &Database,
        challenge: &str,
        code: &str,
    ) -> Result<(Session, SecondFactor)> {
        let expired = || {
            Error(
                ErrorKind::Unauthorized,
                "Die Anmeldung ist abgelaufen. Bitte erneut anmelden.".into(),
            )
        };
        if challenge.len() != 64 || !challenge.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(expired());
        }
        let key = hash(challenge);
        let teacher_id = {
            let mut challenges = self.challenges.lock().map_err(internal)?;
            challenges.retain(|_, c| c.expires_at > now());
            let entry = challenges.get_mut(&key).ok_or_else(expired)?;
            entry.attempts += 1;
            if entry.attempts > CHALLENGE_ATTEMPTS {
                challenges.remove(&key);
                return Err(Error(
                    ErrorKind::TooManyRequests,
                    "Zu viele Versuche. Bitte erneut anmelden.".into(),
                ));
            }
            entry.teacher.id.clone()
        };
        let account_key = format!("second-factor:{teacher_id}");
        self.throttle(&account_key)?;
        let Some(factor) = self
            .verify_second_factor(db, &teacher_id, code, true)
            .await?
        else {
            return Err(Error(
                ErrorKind::Unauthorized,
                "Der Code ist nicht gültig.".into(),
            ));
        };
        // Single use: only the request that removes the challenge continues.
        let challenge = self
            .challenges
            .lock()
            .map_err(internal)?
            .remove(&key)
            .ok_or_else(expired)?;
        self.attempts.lock().map_err(internal)?.remove(&account_key);
        let session = self
            .session(db, challenge.teacher, &challenge.password_hash)
            .await?;
        Ok((session, factor))
    }

    /// Checks a TOTP code (one step of drift, each step once per account) or,
    /// if allowed, consumes a recovery code. `None` means the code is invalid.
    async fn verify_second_factor(
        &self,
        db: &Database,
        teacher: &str,
        code: &str,
        allow_recovery: bool,
    ) -> Result<Option<SecondFactor>> {
        let code = totp::normalize_code(code);
        let factor = if totp::is_totp_code(&code) {
            match db.totp_secret(teacher).await? {
                Some(stored) if stored.enabled => {
                    let secret = self.decrypt(teacher, &stored.ciphertext)?;
                    match totp::matching_step(&secret, &code, self.totp_time()) {
                        Some(step) if db.use_totp_step(teacher, step).await? => {
                            Some(SecondFactor::Totp)
                        }
                        _ => None,
                    }
                }
                _ => None,
            }
        } else if allow_recovery
            && code.len() <= 64
            && db.use_recovery_code(teacher, &hash(&code)).await?
        {
            tracing::info!(target: "tamara::security", event="recovery_code_used", account_id=%teacher);
            Some(SecondFactor::RecoveryCode)
        } else {
            None
        };
        if factor.is_none() {
            tracing::warn!(target: "tamara::security", event="second_factor_failed", account_id=%teacher);
        }
        Ok(factor)
    }

    fn decrypt(&self, teacher: &str, ciphertext: &[u8]) -> Result<Vec<u8>> {
        self.secret_key.decrypt(teacher, ciphertext).ok_or_else(|| {
            internal("TOTP secret cannot be decrypted; is TAMARA_SECRET_KEY correct?")
        })
    }

    fn invalid_code() -> Error {
        Error(ErrorKind::Forbidden, "Der Code ist nicht gültig.".into())
    }

    /// Starts enrollment with a fresh 160-bit secret; it stays inactive until
    /// a code generated from it is confirmed.
    pub(crate) async fn begin_totp_enrollment(
        &self,
        db: &Database,
        teacher: &Teacher,
        password: String,
    ) -> Result<Enrollment> {
        let proof = self.confirm_password(db, teacher, password).await?;
        let secret: [u8; totp::SECRET_BYTES] = totp::random_bytes().map_err(internal)?;
        let stored = self
            .secret_key
            .encrypt(&teacher.id, &secret)
            .map_err(internal)?;
        db.begin_totp_enrollment(&teacher.id, &proof, &stored)
            .await?;
        let otpauth_uri = totp::otpauth_uri(&secret, &teacher.email);
        Ok(Enrollment {
            secret: totp::base32(&secret),
            qr_svg: totp::qr_svg(&otpauth_uri).map_err(internal)?,
            otpauth_uri,
        })
    }

    /// Activates 2FA and returns the new recovery codes, shown only once.
    pub(crate) async fn confirm_totp_enrollment(
        &self,
        db: &Database,
        teacher: &Teacher,
        code: &str,
    ) -> Result<Vec<String>> {
        let account_key = format!("second-factor:{}", teacher.id);
        self.throttle(&account_key)?;
        let stored = db
            .totp_secret(&teacher.id)
            .await?
            .filter(|stored| !stored.enabled)
            .ok_or_else(|| bad("Bitte die Einrichtung zuerst starten."))?;
        let secret = self.decrypt(&teacher.id, &stored.ciphertext)?;
        let Some(step) =
            totp::matching_step(&secret, &totp::normalize_code(code), self.totp_time())
        else {
            tracing::warn!(target: "tamara::security", event="second_factor_failed", account_id=%teacher.id);
            return Err(Self::invalid_code());
        };
        let (codes, hashes) = recovery_codes()?;
        db.confirm_totp_enrollment(&teacher.id, &stored.ciphertext, step, &hashes)
            .await?;
        self.attempts.lock().map_err(internal)?.remove(&account_key);
        Ok(codes)
    }

    /// Replaces all recovery codes; requires the password and a current TOTP code.
    pub(crate) async fn regenerate_recovery_codes(
        &self,
        db: &Database,
        teacher: &Teacher,
        password: String,
        code: &str,
    ) -> Result<Vec<String>> {
        let proof = self.confirm_password(db, teacher, password).await?;
        self.throttle(&format!("second-factor:{}", teacher.id))?;
        if self
            .verify_second_factor(db, &teacher.id, code, false)
            .await?
            .is_none()
        {
            return Err(Self::invalid_code());
        }
        let (codes, hashes) = recovery_codes()?;
        db.replace_recovery_codes(&teacher.id, &proof, &hashes)
            .await?;
        Ok(codes)
    }

    /// Turns off the caller's 2FA; requires the password and a TOTP or recovery code.
    pub(crate) async fn disable_totp(
        &self,
        db: &Database,
        teacher: &Teacher,
        password: String,
        code: &str,
    ) -> Result<()> {
        if self.two_factor_policy(db).await?.is_required() {
            return Err(Error(
                ErrorKind::Forbidden,
                "Die Zwei-Faktor-Anmeldung ist für alle Konten verpflichtend.".into(),
            ));
        }
        let proof = self.confirm_password(db, teacher, password).await?;
        self.throttle(&format!("second-factor:{}", teacher.id))?;
        if self
            .verify_second_factor(db, &teacher.id, code, true)
            .await?
            .is_none()
        {
            return Err(Self::invalid_code());
        }
        db.disable_totp(&teacher.id, &proof).await
    }

    /// An administrator removes another teacher's 2FA after confirming their
    /// own password. A password reset link never does this.
    pub(crate) async fn reset_totp(
        &self,
        db: &Database,
        admin: &Teacher,
        target: &str,
        password: String,
    ) -> Result<()> {
        Self::require_admin(admin)?;
        if admin.id == target {
            return Err(Error(
                ErrorKind::Forbidden,
                "Die eigene Zwei-Faktor-Anmeldung wird unter „Mein Konto“ verwaltet.".into(),
            ));
        }
        let proof = self.confirm_password(db, admin, password).await?;
        db.reset_totp(&admin.id, &proof, target).await
    }

    pub(crate) async fn two_factor_policy(&self, db: &Database) -> Result<TwoFactorPolicy> {
        Ok(TwoFactorPolicy {
            required: db.two_factor_required_setting().await?,
            required_by_environment: self.require_two_factor,
        })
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

impl TwoFactorPolicy {
    pub(crate) fn is_required(&self) -> bool {
        self.required || self.required_by_environment
    }
}

/// Ten recovery codes and their SHA-256 hashes; the codes carry 80 random bits.
fn recovery_codes() -> Result<(Vec<String>, Vec<String>)> {
    let codes = (0..totp::RECOVERY_CODES)
        .map(|_| totp::recovery_code().map_err(internal))
        .collect::<Result<Vec<_>>>()?;
    let hashes = codes
        .iter()
        .map(|code| hash(&totp::normalize_code(code)))
        .collect();
    Ok((codes, hashes))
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

    #[tokio::test]
    async fn expired_login_challenges_are_rejected_and_removed() {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        let db = Database::new(pool);
        let auth = Auth::new(None);
        let challenge = token();
        auth.challenges.lock().unwrap().insert(
            hash(&challenge),
            Challenge {
                teacher: Teacher {
                    id: "teacher".into(),
                    name: "T".into(),
                    email: "t@example.test".into(),
                    is_admin: false,
                },
                password_hash: "hash".into(),
                expires_at: now() - 1,
                attempts: 0,
            },
        );
        assert!(matches!(
            auth.complete_login(&db, &challenge, "123456").await,
            Err(Error(ErrorKind::Unauthorized, _))
        ));
        assert!(auth.challenges.lock().unwrap().is_empty());
    }
}
