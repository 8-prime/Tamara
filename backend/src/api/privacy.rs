//! Legal pages, privacy-notice acknowledgement, administrator-action notices
//! and read-access logging.
use super::auth::Authenticated;
use crate::{
    error::{Error, ErrorKind, Result},
    privacy::LegalDocument,
    state::AppState,
};
use axum::{
    Json,
    extract::{MatchedPath, Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};

fn document(d: &LegalDocument) -> Json<Value> {
    Json(json!({"version": d.version, "html": d.html, "is_default": d.is_default}))
}

/// Public: the privacy notice is needed before registration and sign-in.
pub(super) async fn privacy_notice(State(s): State<AppState>) -> Json<Value> {
    document(&s.privacy.notice)
}

pub(super) async fn imprint(State(s): State<AppState>) -> Json<Value> {
    document(&s.privacy.imprint)
}

/// The version a client showed must still be current; otherwise the teacher
/// would confirm a text they have not seen.
pub(super) fn require_current(s: &AppState, version: Option<&str>) -> Result<()> {
    if version.is_some_and(|v| v != s.privacy.notice.version) {
        return Err(Error(
            ErrorKind::Conflict,
            "Die Datenschutzhinweise wurden inzwischen geändert. Bitte lies die aktuelle Fassung."
                .into(),
        ));
    }
    Ok(())
}

pub(super) async fn notices(
    State(s): State<AppState>,
    Authenticated(t): Authenticated,
) -> Result<Json<Value>> {
    let version = &s.privacy.notice.version;
    let (acknowledged_at, earlier) = s.db.privacy_acknowledgement(&t.id, version).await?;
    Ok(Json(json!({
        "privacy": {
            "version": version,
            "acknowledged_at": acknowledged_at,
            "previously_acknowledged": earlier,
        },
        "admin_actions": s.db.account_notices(&t.id).await?,
    })))
}

#[derive(Deserialize)]
pub(super) struct Acknowledgement {
    version: String,
}
pub(super) async fn acknowledge(
    State(s): State<AppState>,
    Authenticated(t): Authenticated,
    Json(input): Json<Acknowledgement>,
) -> Result<StatusCode> {
    require_current(&s, Some(&input.version))?;
    s.db.acknowledge_privacy(&t.id, &input.version).await?;
    tracing::info!(target: "tamara::security", event="privacy_acknowledged", actor_id=%t.id, version=%input.version);
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn dismiss(
    State(s): State<AppState>,
    Authenticated(t): Authenticated,
    Path(id): Path<String>,
) -> Result<StatusCode> {
    s.db.dismiss_account_notice(&t.id, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Records that a teacher read pupil-level data. Only opaque IDs and the
/// matched route template are logged: no names, contents or query strings.
/// `classroom` is `None` for cross-class lists such as parent conferences.
pub(super) fn log_read(s: &AppState, actor: &str, classroom: Option<&str>, route: &MatchedPath) {
    if s.privacy.log_reads {
        tracing::info!(
            target: "tamara::security",
            event = "pupil_data_read",
            actor_id = %actor,
            classroom_id = %classroom.unwrap_or("-"),
            route = %route.as_str(),
        );
    }
}
