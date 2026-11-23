//! Process configuration, lifecycle and dependency wiring.
use crate::{api, auth, db, privacy, state::AppState, totp};
use std::sync::Arc;

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .expect("install SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {},
            _ = terminate.recv() => {},
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

fn setting(name: &str) -> std::result::Result<Option<String>, Box<dyn std::error::Error>> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(format!("{name}: {error}").into()),
    }
}

/// Reads the backup settings. Invalid values stop startup instead of
/// silently falling back to unencrypted or unbounded backups.
fn backup_config() -> std::result::Result<db::backup::BackupConfig, Box<dyn std::error::Error>> {
    let recipients = match (
        setting("TAMARA_BACKUP_RECIPIENTS")?,
        setting("TAMARA_BACKUP_RECIPIENTS_FILE")?,
    ) {
        (Some(_), Some(_)) => {
            return Err(
                "Set either TAMARA_BACKUP_RECIPIENTS or TAMARA_BACKUP_RECIPIENTS_FILE, not both"
                    .into(),
            );
        }
        (Some(recipients), None) => Some(recipients),
        (None, Some(path)) => Some(
            std::fs::read_to_string(&path)
                .map_err(|error| format!("TAMARA_BACKUP_RECIPIENTS_FILE {path:?}: {error}"))?,
        ),
        (None, None) => None,
    };
    db::backup::BackupConfig::new(
        recipients.as_deref(),
        setting("TAMARA_BACKUP_ALLOW_UNENCRYPTED")?.as_deref(),
        setting("TAMARA_BACKUP_RETENTION_DAYS")?.as_deref(),
        setting("TAMARA_MANUAL_BACKUP_RETENTION_DAYS")?.as_deref(),
    )
    .map_err(|error| error.to_string().into())
}

pub(crate) async fn run() -> std::result::Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "tamara=info,tower_http=info".into()),
        )
        .init();
    let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite:data/tamara.sqlite".into());
    let retention = crate::retention::Retention::from_env()?;
    let (db, database_path) = db::connect(&url, retention).await?;
    // Configuration errors stop startup before a setup token is printed.
    let privacy = Arc::new(privacy::Privacy::from_env()?);
    let setup_hash = auth::setup_hash(&db).await?;
    let secret_key = totp::SecretKey::load(&database_path)?;
    let require_two_factor = std::env::var("TAMARA_REQUIRE_2FA").is_ok_and(|v| v == "1");
    let backup_config = backup_config()?;
    let s = AppState {
        backups: Some(Arc::new(db::backup::Backups::new(
            db.clone(),
            &database_path,
            backup_config,
        ))),
        db,
        auth: auth::Auth::with_secret_key(setup_hash, secret_key, require_two_factor),
        privacy,
    };
    let addr = std::env::var("TAMARA_BIND").unwrap_or_else(|_| "127.0.0.1:3000".into());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    let (shutdown, receiver) = tokio::sync::watch::channel(false);
    let backup_task = s.backups.as_ref().unwrap().clone().start(receiver.clone());
    let lifecycle_task = db::lifecycle::start(s.db.clone(), receiver);
    tracing::info!("Tamara is ready at http://{addr}");
    let result = axum::serve(
        listener,
        api::routes(s).into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await;
    shutdown.send(true)?;
    backup_task.await?;
    lifecycle_task.await?;
    result?;
    Ok(())
}
