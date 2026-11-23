//! Privacy notice, imprint and read-access logging configuration.
//!
//! Operators supply Markdown files; without them Tamara serves built-in German
//! templates whose placeholders must be completed before production use.
use crate::markdown;
use sha2::{Digest, Sha256};

const DEFAULT_PRIVACY: &str = include_str!("../assets/privacy-default.md");
const DEFAULT_IMPRINT: &str = include_str!("../assets/imprint-default.md");

pub(crate) struct LegalDocument {
    /// SHA-256 of the effective Markdown text; changes whenever the text does.
    pub(crate) version: String,
    /// Sanitized HTML rendered from the Markdown subset.
    pub(crate) html: String,
    /// True when the built-in template is shown instead of an operator file.
    pub(crate) is_default: bool,
}

impl LegalDocument {
    fn new(markdown_text: Option<String>, fallback: &str) -> Self {
        let is_default = markdown_text.is_none();
        let text = markdown_text.unwrap_or_else(|| fallback.to_owned());
        Self {
            version: format!("{:x}", Sha256::digest(text.as_bytes())),
            html: markdown::render(&text),
            is_default,
        }
    }
}

pub(crate) struct Privacy {
    pub(crate) notice: LegalDocument,
    pub(crate) imprint: LegalDocument,
    /// Emit `pupil_data_read` security events (TAMARA_LOG_READS, default on).
    pub(crate) log_reads: bool,
}

impl Privacy {
    pub(crate) fn new(notice: Option<String>, imprint: Option<String>, log_reads: bool) -> Self {
        Self {
            notice: LegalDocument::new(notice, DEFAULT_PRIVACY),
            imprint: LegalDocument::new(imprint, DEFAULT_IMPRINT),
            log_reads,
        }
    }

    /// Reads TAMARA_PRIVACY_FILE, TAMARA_IMPRINT_FILE and TAMARA_LOG_READS.
    /// A configured but unreadable file stops startup instead of silently
    /// falling back to the template.
    pub(crate) fn from_env() -> std::result::Result<Self, Box<dyn std::error::Error>> {
        fn file(variable: &str) -> std::result::Result<Option<String>, Box<dyn std::error::Error>> {
            match std::env::var(variable) {
                Ok(path) if !path.trim().is_empty() => std::fs::read_to_string(&path)
                    .map(Some)
                    .map_err(|e| format!("{variable} ({path}) cannot be read: {e}").into()),
                _ => Ok(None),
            }
        }
        let privacy = Self::new(
            file("TAMARA_PRIVACY_FILE")?,
            file("TAMARA_IMPRINT_FILE")?,
            log_reads(std::env::var("TAMARA_LOG_READS").ok().as_deref())?,
        );
        if privacy.notice.is_default {
            tracing::warn!(
                "TAMARA_PRIVACY_FILE is not set; serving the built-in privacy notice template with placeholders"
            );
        }
        if privacy.imprint.is_default {
            tracing::warn!(
                "TAMARA_IMPRINT_FILE is not set; serving the built-in imprint template with placeholders"
            );
        }
        Ok(privacy)
    }
}

impl Default for Privacy {
    fn default() -> Self {
        Self::new(None, None, true)
    }
}

fn log_reads(value: Option<&str>) -> std::result::Result<bool, Box<dyn std::error::Error>> {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") | Some("1" | "true" | "on" | "yes") => Ok(true),
        Some("0" | "false" | "off" | "no") => Ok(false),
        Some(other) => Err(format!("TAMARA_LOG_READS must be on or off, not {other:?}").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_follow_the_effective_text() {
        let template = Privacy::default();
        assert!(template.notice.is_default && template.imprint.is_default);
        assert_eq!(template.notice.version.len(), 64);
        assert!(template.notice.html.contains("<h1>"));
        let custom = Privacy::new(Some("# Hinweise\n\nText".into()), None, true);
        assert!(!custom.notice.is_default);
        assert_ne!(custom.notice.version, template.notice.version);
        let same = Privacy::new(Some("# Hinweise\n\nText".into()), None, false);
        assert_eq!(custom.notice.version, same.notice.version);
    }

    #[test]
    fn read_logging_defaults_on_and_rejects_typos() {
        assert!(log_reads(None).unwrap());
        assert!(log_reads(Some("ON")).unwrap());
        assert!(!log_reads(Some("off")).unwrap());
        assert!(!log_reads(Some("0")).unwrap());
        assert!(log_reads(Some("maybe")).is_err());
    }
}
