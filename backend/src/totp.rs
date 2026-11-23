//! TOTP (RFC 6238) primitives, recovery codes and at-rest encryption of TOTP
//! secrets. Policy (who may enroll, throttling, replay protection) lives in auth.
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use data_encoding::{BASE32_NOPAD, BASE64, HEXLOWER_PERMISSIVE};
use hmac::{Hmac, Mac};
use sha1::Sha1;
use std::path::{Path, PathBuf};
use subtle::ConstantTimeEq;

pub(crate) const ISSUER: &str = "Tamara";
pub(crate) const STEP: u64 = 30;
pub(crate) const DIGITS: u32 = 6;
/// 160-bit secrets, as recommended by RFC 4226.
pub(crate) const SECRET_BYTES: usize = 20;
pub(crate) const RECOVERY_CODES: usize = 10;
const NONCE_BYTES: usize = 24;

pub(crate) fn random_bytes<const N: usize>() -> std::io::Result<[u8; N]> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
    Ok(bytes)
}

/// HOTP value (RFC 4226) for one counter.
pub(crate) fn hotp(secret: &[u8], counter: u64, digits: u32) -> u32 {
    let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = (digest[19] & 0x0f) as usize;
    let binary = u32::from_be_bytes([
        digest[offset] & 0x7f,
        digest[offset + 1],
        digest[offset + 2],
        digest[offset + 3],
    ]);
    binary % 10u32.pow(digits)
}

/// The current code, used only by tests and documentation examples.
#[cfg(test)]
pub(crate) fn code_at(secret: &[u8], unix_time: u64) -> String {
    format!(
        "{:0width$}",
        hotp(secret, unix_time / STEP, DIGITS),
        width = DIGITS as usize
    )
}

/// Returns the time step a six-digit code matches, allowing one step of clock
/// drift either way. Every candidate is compared, in constant time.
pub(crate) fn matching_step(secret: &[u8], code: &str, unix_time: u64) -> Option<u64> {
    if code.len() != DIGITS as usize || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let current = unix_time / STEP;
    let mut found = None;
    for step in [current.saturating_sub(1), current, current + 1] {
        let expected = format!(
            "{:0width$}",
            hotp(secret, step, DIGITS),
            width = DIGITS as usize
        );
        if bool::from(expected.as_bytes().ct_eq(code.as_bytes())) && found.is_none() {
            found = Some(step);
        }
    }
    found
}

/// Strips spaces/hyphens a user may type around a code.
pub(crate) fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .flat_map(char::to_uppercase)
        .collect()
}

pub(crate) fn is_totp_code(normalized: &str) -> bool {
    normalized.len() == DIGITS as usize && normalized.bytes().all(|b| b.is_ascii_digit())
}

pub(crate) fn base32(secret: &[u8]) -> String {
    BASE32_NOPAD.encode(secret)
}

/// Key URI understood by authenticator apps.
pub(crate) fn otpauth_uri(secret: &[u8], account: &str) -> String {
    format!(
        "otpauth://totp/{issuer}:{account}?secret={secret}&issuer={issuer}&algorithm=SHA1&digits={DIGITS}&period={STEP}",
        issuer = ISSUER,
        account = percent_encode(account),
        secret = base32(secret),
    )
}

fn percent_encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'@' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A standalone SVG image of the QR code, rendered locally.
pub(crate) fn qr_svg(uri: &str) -> Result<String, qrcode::types::QrError> {
    let code = qrcode::QrCode::with_error_correction_level(uri, qrcode::EcLevel::M)?;
    Ok(code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(220, 220)
        .quiet_zone(true)
        .build())
}

/// A recovery code with 80 random bits, shown as four groups of four characters.
pub(crate) fn recovery_code() -> std::io::Result<String> {
    let encoded = BASE32_NOPAD.encode(&random_bytes::<10>()?);
    Ok(encoded
        .as_bytes()
        .chunks(4)
        .map(|chunk| std::str::from_utf8(chunk).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("-"))
}

/// The 32-byte key that encrypts TOTP secrets at rest.
#[derive(Clone)]
pub(crate) struct SecretKey([u8; 32]);

impl SecretKey {
    #[cfg(test)]
    pub(crate) fn random() -> Self {
        Self(random_bytes().expect("operating-system randomness"))
    }

    /// Parses 32 bytes given as 64 hex digits or standard base64.
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        let value = value.trim();
        let bytes = if value.len() == 64 {
            HEXLOWER_PERMISSIVE.decode(value.as_bytes()).ok()
        } else {
            BASE64.decode(value.as_bytes()).ok()
        };
        bytes
            .and_then(|b| <[u8; 32]>::try_from(b).ok())
            .map(Self)
            .ok_or_else(|| {
                "TAMARA_SECRET_KEY must contain 32 bytes as 64 hex digits or base64".into()
            })
    }

    /// Reads `TAMARA_SECRET_KEY`, or the key file beside the database, creating
    /// that file (mode 0600) on first start.
    pub(crate) fn load(database: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        Self::load_with(std::env::var("TAMARA_SECRET_KEY").ok(), database)
    }

    fn load_with(
        configured: Option<String>,
        database: &Path,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        if let Some(value) = configured {
            return Ok(Self::parse(&value)?);
        }
        let path = key_path(database);
        match std::fs::read_to_string(&path) {
            Ok(value) => {
                tracing::info!(path=%path.display(), "Using the secret key file");
                Ok(Self::parse(&value).map_err(|e| format!("{}: {e}", path.display()))?)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let key = Self(random_bytes()?);
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
                let mut file = options.open(&path)?;
                std::io::Write::write_all(
                    &mut file,
                    format!("{}\n", data_encoding::HEXLOWER.encode(&key.0)).as_bytes(),
                )?;
                file.sync_all()?;
                tracing::warn!(
                    path=%path.display(),
                    "Generated a new secret key for two-factor secrets. Back up this file separately from the database; without it, accounts with two-factor authentication cannot sign in."
                );
                Ok(key)
            }
            Err(error) => Err(format!("{}: {error}", path.display()).into()),
        }
    }

    /// Encrypts with a random nonce; the account ID is bound as associated data,
    /// so a ciphertext copied to another account does not decrypt.
    pub(crate) fn encrypt(&self, account: &str, plaintext: &[u8]) -> std::io::Result<Vec<u8>> {
        let nonce: [u8; NONCE_BYTES] = random_bytes()?;
        let cipher = XChaCha20Poly1305::new((&self.0).into());
        let ciphertext = cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: plaintext,
                    aad: account.as_bytes(),
                },
            )
            .map_err(|_| std::io::Error::other("encryption failed"))?;
        Ok([nonce.as_slice(), &ciphertext].concat())
    }

    pub(crate) fn decrypt(&self, account: &str, stored: &[u8]) -> Option<Vec<u8>> {
        if stored.len() < NONCE_BYTES {
            return None;
        }
        let (nonce, ciphertext) = stored.split_at(NONCE_BYTES);
        XChaCha20Poly1305::new((&self.0).into())
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg: ciphertext,
                    aad: account.as_bytes(),
                },
            )
            .ok()
    }
}

pub(crate) fn key_path(database: &Path) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(".secret-key");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RFC_SECRET: &[u8] = b"12345678901234567890";

    #[test]
    fn rfc_6238_sha1_test_vectors() {
        for (time, expected) in [
            (59, 94287082),
            (1111111109, 7081804),
            (1111111111, 14050471),
            (1234567890, 89005924),
            (2000000000, 69279037),
            (20000000000, 65353130),
        ] {
            assert_eq!(hotp(RFC_SECRET, time / STEP, 8), expected, "T={time}");
        }
        // Six-digit codes are the last six digits of the eight-digit values.
        assert_eq!(code_at(RFC_SECRET, 59), "287082");
        assert_eq!(code_at(RFC_SECRET, 1111111109), "081804");
    }

    #[test]
    fn rfc_4226_hotp_test_vectors() {
        let expected = [
            755224, 287082, 359152, 969429, 338314, 254676, 287922, 162583, 399871, 520489,
        ];
        for (counter, value) in expected.into_iter().enumerate() {
            assert_eq!(hotp(RFC_SECRET, counter as u64, 6), value);
        }
    }

    #[test]
    fn codes_match_one_step_of_drift_only() {
        let time = 1_700_000_000;
        let step = time / STEP;
        for (offset, accepted) in [(-2i64, false), (-1, true), (0, true), (1, true), (2, false)] {
            let other = (time as i64 + offset * STEP as i64) as u64;
            let code = code_at(RFC_SECRET, other);
            assert_eq!(
                matching_step(RFC_SECRET, &code, time),
                accepted.then_some((step as i64 + offset) as u64),
                "offset {offset}"
            );
        }
        assert_eq!(matching_step(RFC_SECRET, "12345", time), None);
        assert_eq!(matching_step(RFC_SECRET, "abcdef", time), None);
    }

    #[test]
    fn encoding_and_uri() {
        assert_eq!(base32(RFC_SECRET), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        let uri = otpauth_uri(RFC_SECRET, "a.b+c@example.test");
        assert_eq!(
            uri,
            "otpauth://totp/Tamara:a.b%2Bc@example.test?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=Tamara&algorithm=SHA1&digits=6&period=30"
        );
        assert!(qr_svg(&uri).unwrap().starts_with("<?xml"));
        assert_eq!(normalize_code(" abcd-efgh 1234 "), "ABCDEFGH1234");
        assert!(is_totp_code("012345"));
        assert!(!is_totp_code("01234A"));
        let code = recovery_code().unwrap();
        assert_eq!(code.len(), 19);
        assert_eq!(normalize_code(&code).len(), 16);
    }

    #[test]
    fn secrets_are_encrypted_and_bound_to_the_account() {
        let key = SecretKey::random();
        let stored = key.encrypt("account-1", RFC_SECRET).unwrap();
        assert!(!stored.windows(RFC_SECRET.len()).any(|w| w == RFC_SECRET));
        assert_eq!(key.decrypt("account-1", &stored).unwrap(), RFC_SECRET);
        assert!(key.decrypt("account-2", &stored).is_none());
        assert!(SecretKey::random().decrypt("account-1", &stored).is_none());
        assert_ne!(stored, key.encrypt("account-1", RFC_SECRET).unwrap());
    }

    #[test]
    fn keys_parse_from_hex_or_base64_and_are_created_privately() {
        let hex = "00".repeat(32);
        assert!(SecretKey::parse(&hex).is_ok());
        assert!(SecretKey::parse(&BASE64.encode(&[7u8; 32])).is_ok());
        assert!(SecretKey::parse("too-short").is_err());
        assert!(SecretKey::parse(&BASE64.encode(&[7u8; 16])).is_err());

        let dir = std::env::temp_dir().join(format!("tamara-key-{}", crate::util::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let database = dir.join("tamara.sqlite");
        let first = SecretKey::load_with(None, &database).unwrap();
        let path = key_path(&database);
        assert_eq!(path, dir.join("tamara.sqlite.secret-key"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let second = SecretKey::load_with(None, &database).unwrap();
        assert_eq!(first.0, second.0);
        let configured = SecretKey::load_with(Some(hex), &database).unwrap();
        assert_eq!(configured.0, [0u8; 32]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
