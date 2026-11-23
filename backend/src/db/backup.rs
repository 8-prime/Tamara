use age::x25519;
use serde::Serialize;
use sqlx::SqlitePool;
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    str::FromStr,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, UNIX_EPOCH},
};
use tokio::sync::{Mutex, watch};
use zip::{ZipWriter, write::SimpleFileOptions};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const DAY: u64 = 86_400;
const NIGHT: u64 = 2 * 3_600; // 02:00 UTC, independent of the host's timezone/DST.
/// Upper bound for retention settings, to keep the arithmetic well-defined.
const MAX_RETENTION_DAYS: u64 = 3_650;
pub const DEFAULT_RETENTION_DAYS: u64 = 7;
pub const DEFAULT_MANUAL_RETENTION_DAYS: u64 = 30;
const ENCRYPTED: &str = ".zip.age";
const UNENCRYPTED: &str = ".zip";

/// How backup archives are protected. Without age recipients, backups are
/// disabled unless plaintext archives were explicitly allowed.
#[derive(Clone)]
pub enum Protection {
    /// Archives are encrypted to these public keys; the server holds no
    /// identity and cannot decrypt its own backups.
    Encrypted(Vec<x25519::Recipient>),
    /// Development-only opt-out (`TAMARA_BACKUP_ALLOW_UNENCRYPTED=1`).
    Unencrypted,
    Disabled,
}

#[derive(Clone)]
pub struct BackupConfig {
    pub protection: Protection,
    /// Days to keep nightly archives (at least 1).
    pub retention_days: u64,
    /// Days to keep manual archives (at least 1).
    pub manual_retention_days: u64,
}

impl BackupConfig {
    /// Builds the configuration from raw setting values. `recipients` holds
    /// age X25519 recipients separated by commas or newlines; empty entries
    /// and `#` comments (as in age recipient files) are ignored.
    pub fn new(
        recipients: Option<&str>,
        allow_unencrypted: Option<&str>,
        retention_days: Option<&str>,
        manual_retention_days: Option<&str>,
    ) -> Result<Self> {
        let recipients = parse_recipients(recipients.unwrap_or_default())?;
        let allow_unencrypted = match allow_unencrypted.map(str::trim).unwrap_or_default() {
            "" | "0" | "false" => false,
            "1" | "true" => true,
            other => {
                return Err(format!(
                    "TAMARA_BACKUP_ALLOW_UNENCRYPTED must be 1 or 0, not {other:?}"
                )
                .into());
            }
        };
        Ok(Self {
            protection: if !recipients.is_empty() {
                Protection::Encrypted(recipients)
            } else if allow_unencrypted {
                Protection::Unencrypted
            } else {
                Protection::Disabled
            },
            retention_days: days(
                "TAMARA_BACKUP_RETENTION_DAYS",
                retention_days,
                DEFAULT_RETENTION_DAYS,
            )?,
            manual_retention_days: days(
                "TAMARA_MANUAL_BACKUP_RETENTION_DAYS",
                manual_retention_days,
                DEFAULT_MANUAL_RETENTION_DAYS,
            )?,
        })
    }

    fn extension(&self) -> Option<&'static str> {
        match self.protection {
            Protection::Encrypted(_) => Some(ENCRYPTED),
            Protection::Unencrypted => Some(UNENCRYPTED),
            Protection::Disabled => None,
        }
    }
}

fn parse_recipients(text: &str) -> Result<Vec<x25519::Recipient>> {
    text.split([',', '\n'])
        .map(str::trim)
        .filter(|entry| !entry.is_empty() && !entry.starts_with('#'))
        .enumerate()
        .map(|(index, entry)| {
            // The value is never echoed: a mistakenly configured private key
            // must not end up in the logs.
            let position = index + 1;
            if entry.to_ascii_uppercase().starts_with("AGE-SECRET-KEY-") {
                return Err(format!(
                    "Backup recipient {position} is a private key; configure only the public key (age1…) and keep the private key offline"
                )
                .into());
            }
            x25519::Recipient::from_str(entry).map_err(|_| {
                format!("Backup recipient {position} is not a valid age X25519 public key (age1…)")
                    .into()
            })
        })
        .collect()
}

fn days(name: &str, value: Option<&str>, default: u64) -> Result<u64> {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(default);
    };
    match value.parse::<u64>() {
        Ok(days) if (1..=MAX_RETENTION_DAYS).contains(&days) => Ok(days),
        _ => Err(
            format!("{name} must be a whole number of days from 1 to {MAX_RETENTION_DAYS}").into(),
        ),
    }
}

/// Returned when a backup is requested while no encryption key is configured.
#[derive(Debug)]
pub struct BackupsDisabled;
impl std::fmt::Display for BackupsDisabled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Backups are disabled: no TAMARA_BACKUP_RECIPIENTS configured")
    }
}
impl std::error::Error for BackupsDisabled {}

/// Backup settings and state visible to administrators. Contains no paths,
/// filenames or keys.
#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct BackupStatus {
    pub enabled: bool,
    pub encrypted: bool,
    pub recipients: usize,
    pub retention_days: u64,
    pub manual_retention_days: u64,
    /// Unix seconds when the newest automatic archive was written.
    pub last_automatic_backup: Option<u64>,
}

pub struct Backups {
    db: SqlitePool,
    directory: PathBuf,
    config: BackupConfig,
    lock: Mutex<()>,
    /// Nightly slot for which the "disabled" warning was last logged.
    warned_slot: AtomicU64,
}

impl Backups {
    pub fn new(db: super::Database, database: &Path, config: BackupConfig) -> Self {
        let mut directory = database.as_os_str().to_owned();
        directory.push(".backups");
        Self {
            db: db.pool,
            directory: directory.into(),
            config,
            lock: Mutex::new(()),
            warned_slot: AtomicU64::new(u64::MAX),
        }
    }

    pub fn enabled(&self) -> bool {
        self.config.extension().is_some()
    }

    pub async fn status(&self) -> Result<BackupStatus> {
        let directory = self.directory.join("automatic");
        let last_automatic_backup =
            tokio::task::spawn_blocking(move || last_modified(&directory)).await??;
        Ok(BackupStatus {
            enabled: self.enabled(),
            encrypted: matches!(self.config.protection, Protection::Encrypted(_)),
            recipients: match &self.config.protection {
                Protection::Encrypted(recipients) => recipients.len(),
                _ => 0,
            },
            retention_days: self.config.retention_days,
            manual_retention_days: self.config.manual_retention_days,
            last_automatic_backup,
        })
    }

    pub async fn manual(&self) -> Result<()> {
        let extension = self.config.extension().ok_or(BackupsDisabled)?;
        let _guard = self.lock.lock().await;
        let destination = self.directory.join("manual").join(format!(
            "manual-{}-{}{extension}",
            crate::util::now(),
            crate::util::id()
        ));
        self.create(&destination).await
    }

    async fn automatic(&self, now: u64) -> Result<()> {
        let _guard = self.lock.lock().await;
        // Before 02:00, the previous night's backup is the latest one due.
        // Its stable name also prevents duplicates after a server restart.
        let scheduled = (now.saturating_sub(NIGHT) / DAY) * DAY + NIGHT;
        let directory = self.directory.join("automatic");
        let retention = self.config.retention_days;
        match self.config.extension() {
            Some(extension) => {
                let destination = directory.join(format!("automatic-{scheduled:010}{extension}"));
                if !destination.try_exists()? {
                    self.create(&destination).await?;
                    tracing::info!("Automatic database backup created");
                }
            }
            None => {
                if self.warned_slot.swap(scheduled, Ordering::Relaxed) != scheduled {
                    tracing::warn!(
                        "Automatic database backup skipped: set TAMARA_BACKUP_RECIPIENTS to enable encrypted backups"
                    );
                }
            }
        }
        // Prune only after a complete backup exists (or when backups are
        // disabled, so that existing archives still expire). Unrelated files
        // are never candidates for retention.
        let manual = self.directory.join("manual");
        let manual_retention = self.config.manual_retention_days;
        tokio::task::spawn_blocking(move || -> Result<()> {
            prune(
                &directory,
                now,
                retention,
                automatic_timestamp,
                Some(retention),
            )?;
            prune(&manual, now, manual_retention, manual_timestamp, None)
        })
        .await??;
        Ok(())
    }

    /// Prunes manual archives without creating a backup. Used when the
    /// nightly backup fails, so manual retention does not depend on it.
    async fn prune_manual(&self, now: u64) -> Result<()> {
        let manual = self.directory.join("manual");
        let retention = self.config.manual_retention_days;
        tokio::task::spawn_blocking(move || prune(&manual, now, retention, manual_timestamp, None))
            .await?
    }

    async fn create(&self, destination: &Path) -> Result<()> {
        let protection = self.config.protection.clone();
        if matches!(protection, Protection::Disabled) {
            return Err(BackupsDisabled.into());
        }
        private_directory(&self.directory)?;
        private_directory(destination.parent().ok_or("Missing backup directory")?)?;
        let staging = Staging(
            self.directory
                .join(format!(".pending-{}", crate::util::id())),
        );
        private_directory(&staging.0)?;
        let snapshot = staging.0.join("database.sqlite");
        // VACUUM INTO takes a consistent live SQLite snapshot, including
        // committed WAL contents, without copying the live database/WAL files.
        sqlx::query("VACUUM INTO ?")
            .bind(snapshot.to_str().ok_or("Invalid backup path")?)
            .execute(&self.db)
            .await?;
        let destination = destination.to_owned();
        tokio::task::spawn_blocking(move || -> Result<()> {
            // Plaintext (snapshot and ZIP) only ever exists inside the private
            // staging directory, which is removed on success and on error.
            let archive_path = staging.0.join("backup.zip");
            let mut archive = ZipWriter::new(File::create(&archive_path)?);
            archive.start_file(
                "database.sqlite",
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )?;
            io::copy(&mut File::open(&snapshot)?, &mut archive)?;
            archive.finish()?.sync_all()?;
            fs::remove_file(&snapshot)?;
            let published = match protection {
                Protection::Encrypted(recipients) => {
                    let encrypted_path = staging.0.join("backup.zip.age");
                    encrypt(&archive_path, &encrypted_path, &recipients)?;
                    fs::remove_file(&archive_path)?;
                    encrypted_path
                }
                Protection::Unencrypted => archive_path,
                Protection::Disabled => return Err(BackupsDisabled.into()),
            };
            // Publish atomically: a partial archive is never a finished backup.
            fs::rename(published, destination)?;
            drop(staging);
            Ok(())
        })
        .await??;
        Ok(())
    }

    pub fn start(
        self: Arc<Self>,
        mut shutdown: watch::Receiver<bool>,
    ) -> tokio::task::JoinHandle<()> {
        match &self.config.protection {
            Protection::Encrypted(recipients) => tracing::info!(
                recipients = recipients.len(),
                "Database backups are encrypted with age"
            ),
            Protection::Unencrypted => tracing::warn!(
                "TAMARA_BACKUP_ALLOW_UNENCRYPTED is set: database backups are written WITHOUT encryption. Do not use this in production"
            ),
            Protection::Disabled => tracing::warn!(
                "Database backups are disabled: no TAMARA_BACKUP_RECIPIENTS configured"
            ),
        }
        tokio::spawn(async move {
            loop {
                if *shutdown.borrow() {
                    break;
                }
                let now = crate::util::now();
                if let Err(error) = self.automatic(now).await {
                    tracing::error!(%error, "Automatic database backup failed; retrying in one minute");
                    if let Err(error) = self.prune_manual(now).await {
                        tracing::error!(%error, "Could not remove expired manual backups");
                    }
                }
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(60)) => {},
                    _ = shutdown.changed() => break,
                }
            }
        })
    }
}

/// Streams `source` through age encryption into `destination`.
fn encrypt(source: &Path, destination: &Path, recipients: &[x25519::Recipient]) -> Result<()> {
    let encryptor =
        age::Encryptor::with_recipients(recipients.iter().map(|r| r as &dyn age::Recipient))?;
    let mut output = encryptor.wrap_output(BufWriter::new(File::create(destination)?))?;
    io::copy(&mut File::open(source)?, &mut output)?;
    let mut file = output.finish()?;
    file.flush()?;
    file.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    Ok(())
}

pub(crate) fn private_directory(path: &Path) -> io::Result<()> {
    let builder = &mut fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        Err(error) => Err(error),
    }
}

struct Staging(PathBuf);
impl Drop for Staging {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "Could not remove temporary backup files");
        }
    }
}

/// Strips a known archive extension (encrypted, or legacy/opt-out plaintext).
fn archive_stem(name: &str) -> Option<&str> {
    name.strip_suffix(ENCRYPTED)
        .or_else(|| name.strip_suffix(UNENCRYPTED))
}

fn digits(value: &str) -> Option<u64> {
    (!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()))
        .then(|| value.parse().ok())
        .flatten()
}

/// `automatic-<10-digit scheduled time>.zip[.age]`
fn automatic_timestamp(name: &str) -> Option<u64> {
    archive_stem(name)?
        .strip_prefix("automatic-")
        .filter(|n| n.len() == 10)
        .and_then(digits)
}

/// `manual-<creation time>-<uuid>.zip[.age]`
fn manual_timestamp(name: &str) -> Option<u64> {
    let (timestamp, id) = archive_stem(name)?
        .strip_prefix("manual-")?
        .split_once('-')?;
    uuid::Uuid::try_parse(id).ok()?;
    digits(timestamp)
}

fn archives(directory: &Path, timestamp: fn(&str) -> Option<u64>) -> Result<Vec<(u64, PathBuf)>> {
    let mut archives = Vec::new();
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(archives),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        if let Some(time) = entry.file_name().to_str().and_then(timestamp) {
            archives.push((time, entry.path()));
        }
    }
    Ok(archives)
}

/// Removes archives whose name time is at least `days` old, and archives
/// beyond the newest `keep` ones.
fn prune(
    directory: &Path,
    now: u64,
    days: u64,
    timestamp: fn(&str) -> Option<u64>,
    keep: Option<u64>,
) -> Result<()> {
    let mut archives = archives(directory, timestamp)?;
    archives.sort_by_key(|a| std::cmp::Reverse(a.0));
    let cutoff = now.saturating_sub(days.saturating_mul(DAY));
    for (index, (time, path)) in archives.into_iter().enumerate() {
        if keep.is_some_and(|keep| index as u64 >= keep) || time <= cutoff {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

fn last_modified(directory: &Path) -> Result<Option<u64>> {
    let mut last = None;
    for (_, path) in archives(directory, automatic_timestamp)? {
        let modified = fs::metadata(path)?
            .modified()?
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or_default();
        last = last.max(Some(modified));
    }
    Ok(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

    fn encrypted(identity: &x25519::Identity) -> BackupConfig {
        BackupConfig::new(Some(&identity.to_public().to_string()), None, None, None).unwrap()
    }

    async fn fixture_with(config: BackupConfig) -> (Staging, Backups) {
        let root =
            Staging(std::env::temp_dir().join(format!("tamara-backup-{}", crate::util::id())));
        private_directory(&root.0).unwrap();
        let database = root.0.join("teacher's database.sqlite");
        let db = SqlitePoolOptions::new()
            .max_connections(2)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(&database)
                    .create_if_missing(true)
                    .journal_mode(SqliteJournalMode::Wal)
                    .pragma("wal_autocheckpoint", "0"),
            )
            .await
            .unwrap();
        sqlx::query("CREATE TABLE records (value TEXT NOT NULL)")
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO records VALUES ('committed WAL data')")
            .execute(&db)
            .await
            .unwrap();
        (
            root,
            Backups::new(crate::db::Database::new(db), &database, config),
        )
    }

    async fn fixture() -> (Staging, Backups, x25519::Identity) {
        let identity = x25519::Identity::generate();
        let (root, backups) = fixture_with(encrypted(&identity)).await;
        (root, backups, identity)
    }

    fn files(path: &Path) -> Vec<PathBuf> {
        let mut files: Vec<_> = fs::read_dir(path)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        files.sort();
        files
    }

    fn name(path: &Path) -> &str {
        path.file_name().unwrap().to_str().unwrap()
    }

    /// Decrypts an archive with the test identity and returns the ZIP bytes.
    fn decrypt(path: &Path, identity: &x25519::Identity) -> Vec<u8> {
        let decryptor = age::Decryptor::new(File::open(path).unwrap()).unwrap();
        let mut reader = decryptor
            .decrypt(std::iter::once(identity as &dyn age::Identity))
            .unwrap();
        let mut zip = Vec::new();
        io::copy(&mut reader, &mut zip).unwrap();
        zip
    }

    #[tokio::test]
    async fn archive_is_an_encrypted_standalone_snapshot_of_committed_wal_data() {
        let (root, backups, identity) = fixture().await;
        assert!(
            fs::metadata(root.0.join("teacher's database.sqlite-wal"))
                .unwrap()
                .len()
                > 0
        );
        backups.manual().await.unwrap();
        let archives = files(&backups.directory.join("manual"));
        assert_eq!(archives.len(), 1);
        assert!(name(&archives[0]).ends_with(".zip.age"));
        assert!(manual_timestamp(name(&archives[0])).is_some());
        let ciphertext = fs::read(&archives[0]).unwrap();
        assert!(ciphertext.starts_with(b"age-encryption.org/v1\n"));
        // Neither the ZIP signature nor the SQLite header are visible.
        assert!(!ciphertext.windows(4).any(|w| w == b"PK\x03\x04"));
        assert!(!ciphertext.windows(15).any(|w| w == b"SQLite format 3"));
        // A different identity cannot decrypt the archive.
        let other = x25519::Identity::generate();
        assert!(
            age::Decryptor::new(&ciphertext[..])
                .unwrap()
                .decrypt(std::iter::once(&other as &dyn age::Identity))
                .is_err()
        );

        let zip = decrypt(&archives[0], &identity);
        let mut archive = zip::ZipArchive::new(io::Cursor::new(zip)).unwrap();
        assert_eq!(archive.len(), 1);
        let snapshot = root.0.join("extracted.sqlite");
        io::copy(
            &mut archive.by_name("database.sqlite").unwrap(),
            &mut File::create(&snapshot).unwrap(),
        )
        .unwrap();
        sqlx::query("UPDATE records SET value='changed after backup'")
            .execute(&backups.db)
            .await
            .unwrap();
        let restored = SqlitePoolOptions::new()
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(snapshot)
                    .read_only(true),
            )
            .await
            .unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, String>("PRAGMA integrity_check")
                .fetch_one(&restored)
                .await
                .unwrap(),
            "ok"
        );
        assert_eq!(
            sqlx::query_scalar::<_, String>("SELECT value FROM records")
                .fetch_one(&restored)
                .await
                .unwrap(),
            "committed WAL data"
        );
        // No plaintext staging files remain.
        assert_eq!(
            files(&backups.directory),
            vec![backups.directory.join("manual")]
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for directory in [&backups.directory, &backups.directory.join("manual")] {
                assert_eq!(
                    fs::metadata(directory).unwrap().permissions().mode() & 0o777,
                    0o700
                );
            }
        }
        restored.close().await;
        backups.db.close().await;
    }

    #[tokio::test]
    async fn archives_can_be_decrypted_by_every_configured_recipient() {
        let first = x25519::Identity::generate();
        let second = x25519::Identity::generate();
        let config = BackupConfig::new(
            Some(&format!(
                "# office key\n{},\n  {}  \n",
                first.to_public(),
                second.to_public()
            )),
            None,
            None,
            None,
        )
        .unwrap();
        let (_root, backups) = fixture_with(config).await;
        backups.manual().await.unwrap();
        let archive = &files(&backups.directory.join("manual"))[0];
        for identity in [&first, &second] {
            let zip = decrypt(archive, identity);
            assert!(
                zip::ZipArchive::new(io::Cursor::new(zip))
                    .unwrap()
                    .by_name("database.sqlite")
                    .unwrap()
                    .size()
                    > 0
            );
        }
        let status = backups.status().await.unwrap();
        assert!(status.enabled && status.encrypted);
        assert_eq!(status.recipients, 2);
        backups.db.close().await;
    }

    #[test]
    fn configuration_is_validated() {
        let config = BackupConfig::new(None, None, None, None).unwrap();
        assert!(matches!(config.protection, Protection::Disabled));
        assert_eq!(config.retention_days, 7);
        assert_eq!(config.manual_retention_days, 30);
        let config =
            BackupConfig::new(Some(" \n# none\n"), Some("0"), Some(" 3 "), Some("90")).unwrap();
        assert!(matches!(config.protection, Protection::Disabled));
        assert_eq!(
            (config.retention_days, config.manual_retention_days),
            (3, 90)
        );
        let secret = "AGE-SECRET-KEY-1QQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQ";
        let error = BackupConfig::new(Some(secret), None, None, None)
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("private key") && !error.contains(secret));
        for invalid in [
            (Some("not-a-key"), None, None, None),
            // Private keys are rejected, so they are never configured by mistake.
            (
                Some("AGE-SECRET-KEY-1QQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQ"),
                None,
                None,
                None,
            ),
            (None, Some("yes"), None, None),
            (None, None, Some("0"), None),
            (None, None, Some("-1"), None),
            (None, None, None, Some("0")),
            (None, None, None, Some("forever")),
            (None, None, None, Some("3651")),
        ] {
            assert!(
                BackupConfig::new(invalid.0, invalid.1, invalid.2, invalid.3).is_err(),
                "{invalid:?}"
            );
        }
        let identity = x25519::Identity::generate();
        let config = BackupConfig::new(
            Some(&identity.to_public().to_string()),
            Some("1"),
            None,
            None,
        )
        .unwrap();
        assert!(matches!(config.protection, Protection::Encrypted(ref r) if r.len() == 1));
    }

    #[tokio::test]
    async fn backups_are_refused_without_recipients() {
        let config = BackupConfig::new(None, None, None, None).unwrap();
        let (_root, backups) = fixture_with(config).await;
        let error = backups.manual().await.unwrap_err();
        assert!(error.is::<BackupsDisabled>());
        let night = 1_800_000_000 / DAY * DAY + NIGHT;
        backups.automatic(night).await.unwrap();
        // Nothing, not even the backup directory, was written.
        assert!(!backups.directory.exists());
        assert_eq!(
            backups.status().await.unwrap(),
            BackupStatus {
                enabled: false,
                encrypted: false,
                recipients: 0,
                retention_days: 7,
                manual_retention_days: 30,
                last_automatic_backup: None,
            }
        );
        backups.db.close().await;
    }

    #[tokio::test]
    async fn explicit_opt_out_writes_plain_zip_archives() {
        let config = BackupConfig::new(None, Some("1"), None, None).unwrap();
        let (_root, backups) = fixture_with(config).await;
        let night = 1_800_000_000 / DAY * DAY + NIGHT;
        backups.automatic(night).await.unwrap();
        backups.manual().await.unwrap();
        let manual = files(&backups.directory.join("manual"));
        assert!(name(&manual[0]).ends_with(".zip") && !name(&manual[0]).ends_with(".age"));
        let automatic = backups.directory.join("automatic");
        assert_eq!(
            files(&automatic),
            vec![automatic.join(format!("automatic-{night:010}.zip"))]
        );
        let mut archive = zip::ZipArchive::new(File::open(&manual[0]).unwrap()).unwrap();
        assert!(archive.by_name("database.sqlite").unwrap().size() > 0);
        let status = backups.status().await.unwrap();
        assert!(status.enabled && !status.encrypted);
        assert!(status.last_automatic_backup.is_some());
        backups.db.close().await;
    }

    #[tokio::test]
    async fn nightly_backups_deduplicate_catch_up_and_retain_only_one_week() {
        let (root, backups, identity) = fixture().await;
        let night = 1_800_000_000 / DAY * DAY + NIGHT;
        let automatic = backups.directory.join("automatic");
        backups.automatic(night - 1).await.unwrap();
        assert!(
            automatic
                .join(format!("automatic-{:010}.zip.age", night - DAY))
                .exists()
        );
        backups.automatic(night).await.unwrap();
        let first = automatic.join(format!("automatic-{night:010}.zip.age"));
        let first_bytes = fs::read(&first).unwrap();
        assert!(decrypt(&first, &identity).starts_with(b"PK"));
        sqlx::query("DELETE FROM records")
            .execute(&backups.db)
            .await
            .unwrap();
        // A reconstructed service represents a process restart: no in-memory
        // last-run marker is needed to avoid replacing the existing snapshot.
        let restarted = Backups::new(
            crate::db::Database::new(backups.db.clone()),
            &root.0.join("teacher's database.sqlite"),
            encrypted(&identity),
        );
        restarted.automatic(night + DAY - 1).await.unwrap();
        assert_eq!(fs::read(first).unwrap(), first_bytes);
        let unrelated = automatic.join("keep-me.zip");
        fs::write(&unrelated, b"unrelated file").unwrap();
        for day in 1..=10 {
            backups.automatic(night + day * DAY).await.unwrap();
        }
        let retained: Vec<_> = files(&automatic)
            .into_iter()
            .filter(|p| p != &unrelated)
            .collect();
        assert_eq!(retained.len(), 7);
        for day in 4..=10 {
            assert!(
                automatic
                    .join(format!("automatic-{:010}.zip.age", night + day * DAY))
                    .exists()
            );
        }
        // A long outage creates just the latest due backup and removes stale
        // nightly archives, preserving other files.
        backups.automatic(night + 30 * DAY + 300).await.unwrap();
        assert_eq!(files(&automatic).len(), 2);
        assert_eq!(fs::read(unrelated).unwrap(), b"unrelated file");
        backups.db.close().await;
    }

    #[tokio::test]
    async fn retention_prunes_manual_and_automatic_archives_with_configured_durations() {
        let identity = x25519::Identity::generate();
        let config = BackupConfig::new(
            Some(&identity.to_public().to_string()),
            None,
            Some("2"),
            Some("5"),
        )
        .unwrap();
        let (_root, backups) = fixture_with(config).await;
        let night = 1_800_000_000 / DAY * DAY + NIGHT;
        let manual = backups.directory.join("manual");
        let automatic = backups.directory.join("automatic");
        private_directory(&backups.directory).unwrap();
        private_directory(&manual).unwrap();
        private_directory(&automatic).unwrap();
        let id = crate::util::id();
        let manual_name =
            |age: u64, extension: &str| format!("manual-{}-{id}{extension}", night - age);
        // Expired and current archives, legacy plaintext names included.
        for (age, extension) in [
            (5 * DAY, ".zip.age"),
            (6 * DAY, ".zip"),
            (5 * DAY - 1, ".zip.age"),
            (DAY, ".zip"),
        ] {
            fs::write(manual.join(manual_name(age, extension)), b"archive").unwrap();
        }
        for days in [1, 2, 3] {
            fs::write(
                automatic.join(format!("automatic-{:010}.zip", night - days * DAY)),
                b"archive",
            )
            .unwrap();
        }
        // Files outside the naming patterns are never removed.
        let unrelated = [
            manual.join("notes.txt"),
            manual.join("manual-1.zip.age"),
            manual.join(format!("manual-1-{id}.zip.bak")),
            manual.join(format!("manual-x-{id}.zip")),
            manual.join("manual-1-not-a-uuid.zip"),
            automatic.join("automatic-1.zip"),
            automatic.join("automatic-0000000001.zip.age.tmp"),
            backups.directory.join(format!("manual-1-{id}.zip")),
        ];
        for path in &unrelated {
            fs::write(path, b"keep").unwrap();
        }
        let directory = manual.join(format!("manual-1-{id}.zip.age"));
        fs::create_dir(&directory).unwrap();

        backups.automatic(night).await.unwrap();

        let mut expected_manual: Vec<_> = [(5 * DAY - 1, ".zip.age"), (DAY, ".zip")]
            .into_iter()
            .map(|(age, extension)| manual.join(manual_name(age, extension)))
            .chain(unrelated[..5].iter().cloned())
            .chain([directory])
            .collect();
        expected_manual.sort();
        assert_eq!(files(&manual), expected_manual);
        let mut expected_automatic = vec![
            automatic.join(format!("automatic-{:010}.zip", night - DAY)),
            automatic.join(format!("automatic-{night:010}.zip.age")),
            unrelated[5].clone(),
            unrelated[6].clone(),
        ];
        expected_automatic.sort();
        assert_eq!(files(&automatic), expected_automatic);
        for path in &unrelated {
            assert_eq!(fs::read(path).unwrap(), b"keep");
        }

        // Manual retention also applies when the nightly backup fails.
        backups.db.close().await;
        assert!(backups.automatic(night + 30 * DAY).await.is_err());
        backups.prune_manual(night + 30 * DAY).await.unwrap();
        let mut expected_manual: Vec<_> = unrelated[..5].to_vec();
        expected_manual.push(manual.join(format!("manual-1-{id}.zip.age")));
        expected_manual.sort();
        assert_eq!(files(&manual), expected_manual);
    }

    #[tokio::test]
    async fn disabled_backups_still_expire_existing_archives() {
        let config = BackupConfig::new(None, None, None, None).unwrap();
        let (_root, backups) = fixture_with(config).await;
        let night = 1_800_000_000 / DAY * DAY + NIGHT;
        let manual = backups.directory.join("manual");
        let automatic = backups.directory.join("automatic");
        fs::create_dir_all(&manual).unwrap();
        fs::create_dir_all(&automatic).unwrap();
        let old_manual = manual.join(format!(
            "manual-{}-{}.zip",
            night - 31 * DAY,
            crate::util::id()
        ));
        let old_automatic = automatic.join(format!("automatic-{:010}.zip", night - 8 * DAY));
        let recent = automatic.join(format!("automatic-{:010}.zip", night - DAY));
        for path in [&old_manual, &old_automatic, &recent] {
            fs::write(path, b"legacy plaintext").unwrap();
        }
        backups.automatic(night).await.unwrap();
        assert!(!old_manual.exists() && !old_automatic.exists());
        assert_eq!(files(&automatic), vec![recent]);
        backups.db.close().await;
    }

    #[tokio::test]
    async fn failed_snapshot_publishes_nothing_and_preserves_old_archives() {
        let (_root, backups, _identity) = fixture().await;
        let night = 1_800_000_000 / DAY * DAY + NIGHT;
        backups.automatic(night).await.unwrap();
        let automatic = backups.directory.join("automatic");
        let previous = files(&automatic);
        backups.db.close().await;
        assert!(backups.automatic(night + 30 * DAY).await.is_err());
        assert_eq!(files(&automatic), previous);
        assert_eq!(files(&backups.directory), vec![automatic]);
    }
}
