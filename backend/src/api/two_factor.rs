//! Two-factor (TOTP) enrollment, recovery codes, administrator reset and policy.
use super::auth::{Administrator, Identified};
use crate::{
    auth::{Enrollment, TwoFactorPolicy},
    db::totp::TwoFactorStatus,
    error::Result,
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub(super) struct Password {
    password: String,
}
#[derive(Deserialize)]
pub(super) struct Code {
    code: String,
}
#[derive(Deserialize)]
pub(super) struct PasswordAndCode {
    password: String,
    code: String,
}
#[derive(Deserialize)]
pub(super) struct Policy {
    required: bool,
}

#[derive(serde::Serialize)]
pub(super) struct Status {
    #[serde(flatten)]
    status: TwoFactorStatus,
    required: bool,
}

pub(super) async fn status(
    State(s): State<AppState>,
    Identified(identity): Identified,
) -> Result<Json<Status>> {
    Ok(Json(Status {
        status: s.db.two_factor_status(&identity.teacher.id).await?,
        required: s.auth.two_factor_policy(&s.db).await?.is_required(),
    }))
}

pub(super) async fn begin_enrollment(
    State(s): State<AppState>,
    Identified(identity): Identified,
    Json(input): Json<Password>,
) -> Result<Json<Enrollment>> {
    Ok(Json(
        s.auth
            .begin_totp_enrollment(&s.db, &identity.teacher, input.password)
            .await?,
    ))
}

pub(super) async fn confirm_enrollment(
    State(s): State<AppState>,
    Identified(identity): Identified,
    Json(input): Json<Code>,
) -> Result<Json<Value>> {
    let codes = s
        .auth
        .confirm_totp_enrollment(&s.db, &identity.teacher, &input.code)
        .await?;
    tracing::info!(target: "tamara::security", event="totp_enabled", actor_id=%identity.teacher.id, account_id=%identity.teacher.id);
    Ok(Json(json!({"recovery_codes": codes})))
}

pub(super) async fn regenerate_recovery_codes(
    State(s): State<AppState>,
    Identified(identity): Identified,
    Json(input): Json<PasswordAndCode>,
) -> Result<Json<Value>> {
    let codes = s
        .auth
        .regenerate_recovery_codes(&s.db, &identity.teacher, input.password, &input.code)
        .await?;
    tracing::info!(target: "tamara::security", event="recovery_codes_regenerated", actor_id=%identity.teacher.id, account_id=%identity.teacher.id);
    Ok(Json(json!({"recovery_codes": codes})))
}

pub(super) async fn disable(
    State(s): State<AppState>,
    Identified(identity): Identified,
    Json(input): Json<PasswordAndCode>,
) -> Result<StatusCode> {
    s.auth
        .disable_totp(&s.db, &identity.teacher, input.password, &input.code)
        .await?;
    tracing::info!(target: "tamara::security", event="totp_disabled", actor_id=%identity.teacher.id, account_id=%identity.teacher.id);
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn reset(
    State(s): State<AppState>,
    Administrator(t): Administrator,
    Path(id): Path<String>,
    Json(input): Json<Password>,
) -> Result<StatusCode> {
    s.auth.reset_totp(&s.db, &t, &id, input.password).await?;
    tracing::info!(target: "tamara::security", event="totp_reset_by_admin", actor_id=%t.id, account_id=%id);
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn policy(
    State(s): State<AppState>,
    _admin: Administrator,
) -> Result<Json<TwoFactorPolicy>> {
    Ok(Json(s.auth.two_factor_policy(&s.db).await?))
}

pub(super) async fn set_policy(
    State(s): State<AppState>,
    Administrator(t): Administrator,
    Json(input): Json<Policy>,
) -> Result<Json<TwoFactorPolicy>> {
    s.db.set_two_factor_required(&t.id, input.required).await?;
    tracing::info!(target: "tamara::security", event="two_factor_policy_changed", actor_id=%t.id, required=input.required);
    Ok(Json(s.auth.two_factor_policy(&s.db).await?))
}
