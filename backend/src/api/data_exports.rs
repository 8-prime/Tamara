//! Exports for data subject requests and the school's data at contract end.
use super::auth::{Administrator, Authenticated};
use crate::{
    archive::safe_filename,
    data_export::{self, Staging},
    db::data_exports::ConferenceScope,
    error::{Result, internal},
    state::AppState,
};
use axum::{
    Json,
    body::Body,
    extract::{Path, State},
    http::{HeaderValue, header},
    response::Response,
};
use serde::Deserialize;
use tokio::sync::mpsc;

fn attachment(
    body: Body,
    size: Option<u64>,
    content_type: &'static str,
    name: &str,
) -> Result<Response> {
    let mut r = Response::new(body);
    let headers = r.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    if let Some(size) = size {
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    }
    // ASCII fallback plus the RFC 5987 UTF-8 name; both are already path-safe.
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!(
            "attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}"
        ))
        .map_err(internal)?,
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(r)
}

/// Art. 15/20 export of everything about one pupil. Owners and shared editors
/// may export; parent conferences of other teachers are included only for the
/// class owner, who answers the request on behalf of the school (controller).
pub(super) async fn pupil(
    State(s): State<AppState>,
    Authenticated(t): Authenticated,
    Path((class, student)): Path<(String, String)>,
) -> Result<Response> {
    let role = s.auth.member(&s.db, &class, &t.id).await?;
    let scope = if role == "owner" {
        ConferenceScope::AllTeachers
    } else {
        ConferenceScope::RequesterOnly
    };
    let export = s.db.pupil_export(&class, &student, &t.id, scope).await?;
    let foreign = export.foreign_conferences;
    let filename = format!("Datenauskunft-{}.zip", safe_filename(&export.name, "Kind"));
    let (base, dedicated) = s.db.export_base().await?;
    let staging = Staging::create(&base, dedicated).map_err(internal)?;
    let path = staging.archive();
    tokio::task::spawn_blocking(move || data_export::pupil_archive(export, &path))
        .await
        .map_err(internal)?
        .map_err(internal)?;
    let (body, size) = data_export::stream(staging).await.map_err(internal)?;
    tracing::info!(
        target: "tamara::security",
        event = "pupil_data_exported",
        actor_id = %t.id,
        classroom_id = %class,
        student_id = %student,
        role = %role,
    );
    if foreign > 0 {
        // Private notes of other teachers left their creators' control.
        tracing::warn!(
            target: "tamara::security",
            event = "parent_conferences_disclosed_in_export",
            actor_id = %t.id,
            classroom_id = %class,
            student_id = %student,
            count = foreign,
        );
    }
    attachment(body, Some(size), "application/zip", &filename)
}

/// The signed-in teacher's own account data as JSON.
pub(super) async fn account(
    State(s): State<AppState>,
    Authenticated(t): Authenticated,
) -> Result<Response> {
    let data = s.db.account_export(&t.id).await?;
    let bytes = serde_json::to_vec_pretty(&data).map_err(internal)?;
    tracing::info!(target: "tamara::security", event = "account_data_exported", actor_id = %t.id);
    let size = bytes.len() as u64;
    attachment(
        Body::from(bytes),
        Some(size),
        "application/json",
        "Tamara-Meine-Daten.json",
    )
}

#[derive(Deserialize)]
pub(super) struct Confirmation {
    password: String,
}

/// Every school record except credentials, for return at contract end.
pub(super) async fn school(
    State(s): State<AppState>,
    Administrator(t): Administrator,
    Json(input): Json<Confirmation>,
) -> Result<Response> {
    s.auth.confirm_password(&s.db, &t, input.password).await?;
    let (base, dedicated) = s.db.export_base().await?;
    let staging = Staging::create(&base, dedicated).map_err(internal)?;
    let (path, work) = (staging.archive(), staging.path().to_owned());
    // Rows flow through a small bounded channel into the blocking ZIP writer.
    let (sink, items) = mpsc::channel(16);
    let writer =
        tokio::task::spawn_blocking(move || data_export::school_archive(&path, &work, items));
    let read = s.db.school_export(sink).await;
    // A failed writer also stops the reader; report the writer's cause first.
    let summary = match (read, writer.await.map_err(internal)?) {
        (_, Err(error)) => return Err(internal(error)),
        (Err(error), _) => return Err(error),
        (Ok(()), Ok(summary)) => summary,
    };
    let (body, size) = data_export::stream(staging).await.map_err(internal)?;
    tracing::info!(
        target: "tamara::security",
        event = "school_data_exported",
        actor_id = %t.id,
        tables = summary.tables,
        rows = summary.rows,
        files = summary.files,
        bytes = size,
    );
    let date = s.db.utc_today().await?;
    attachment(
        body,
        Some(size),
        "application/zip",
        &format!("Tamara-Gesamtexport-{date}.zip"),
    )
}
