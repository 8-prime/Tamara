//! Cookie transport and request extractors; authentication policy lives in auth.
use crate::{
    auth::{Auth, Credentials, Identity, Login, SecondFactor, Session},
    error::{Result, internal},
    models::Teacher,
    state::AppState,
    validation::email,
};
use axum::{
    Json,
    extract::{ConnectInfo, FromRequestParts, State},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr};

pub(super) struct Authenticated(pub(super) Teacher);
pub(super) struct Administrator(pub(super) Teacher);
/// Signed in, but the 2FA requirement is not enforced: only for the account
/// status and two-factor enrollment.
pub(super) struct Identified(pub(super) Identity);

impl FromRequestParts<AppState> for Identified {
    type Rejection = crate::error::Error;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        let token = cookie(&parts.headers);
        Ok(Self(
            state.auth.identify(&state.db, token.as_deref()).await?,
        ))
    }
}

impl FromRequestParts<AppState> for Authenticated {
    type Rejection = crate::error::Error;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        let token = cookie(&parts.headers);
        Ok(Self(
            state.auth.authenticate(&state.db, token.as_deref()).await?,
        ))
    }
}
impl FromRequestParts<AppState> for Administrator {
    type Rejection = crate::error::Error;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        let Authenticated(teacher) = Authenticated::from_request_parts(parts, state).await?;
        Auth::require_admin(&teacher)?;
        Ok(Self(teacher))
    }
}

fn cookie(h: &HeaderMap) -> Option<String> {
    h.get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .find_map(|part| {
            part.trim()
                .strip_prefix("tamara_session=")
                .map(str::to_owned)
        })
}

fn session_response(session: Session) -> Result<Response> {
    let mut response = Json(session.teacher).into_response();
    let cookie = format!(
        "tamara_session={}; HttpOnly; SameSite=Strict; Path=/; Max-Age=604800; Secure",
        session.token
    );
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).map_err(internal)?,
    );
    Ok(response)
}

/// The requesting client's address, used only as a throttling key. Without
/// `TAMARA_CLIENT_IP_HEADER` this is the TCP peer. Behind a reverse proxy, set
/// it to the header the proxy writes (e.g. `X-Forwarded-For` or `X-Real-IP`);
/// the last address in that header, the one the proxy added, is used. IPv6
/// clients are grouped by their /64 network.
pub(super) struct ClientIp(pub(super) String);

fn client_ip_header() -> Option<&'static header::HeaderName> {
    static HEADER: std::sync::OnceLock<Option<header::HeaderName>> = std::sync::OnceLock::new();
    HEADER
        .get_or_init(|| {
            std::env::var("TAMARA_CLIENT_IP_HEADER")
                .ok()
                .filter(|name| !name.trim().is_empty())
                .and_then(|name| header::HeaderName::try_from(name.trim()).ok())
        })
        .as_ref()
}

pub(crate) fn client_ip(
    headers: &HeaderMap,
    configured: Option<&header::HeaderName>,
    peer: Option<SocketAddr>,
) -> String {
    let forwarded = configured
        .and_then(|name| headers.get(name))
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.rsplit(',').next())
        .and_then(|value| value.trim().parse::<IpAddr>().ok());
    match forwarded.or(peer.map(|peer| peer.ip())) {
        Some(IpAddr::V4(ip)) => ip.to_string(),
        Some(IpAddr::V6(ip)) => match ip.to_ipv4_mapped() {
            Some(ip) => ip.to_string(),
            None => {
                let s = ip.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
        },
        None => "unknown".into(),
    }
}

impl<S: Send + Sync> FromRequestParts<S> for ClientIp {
    type Rejection = std::convert::Infallible;
    async fn from_request_parts(
        parts: &mut Parts,
        _: &S,
    ) -> std::result::Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|info| info.0);
        Ok(Self(client_ip(&parts.headers, client_ip_header(), peer)))
    }
}

/// Registration credentials plus the privacy-notice acknowledgement.
#[derive(Deserialize)]
pub(super) struct RegistrationRequest {
    #[serde(flatten)]
    credentials: Credentials,
    #[serde(default)]
    privacy_accepted: bool,
    /// The notice version the form displayed; omitted means the current one.
    privacy_version: Option<String>,
}

pub(super) async fn register(
    State(s): State<AppState>,
    ClientIp(client): ClientIp,
    Json(r): Json<RegistrationRequest>,
) -> Result<Response> {
    if !r.privacy_accepted {
        return Err(crate::error::bad(
            "Bitte bestätige, dass du die Datenschutzhinweise und Nutzungsbedingungen gelesen hast.",
        ));
    }
    super::privacy::require_current(&s, r.privacy_version.as_deref())?;
    let session = s.auth.register(&s.db, r.credentials, &client).await?;
    tracing::info!(target: "tamara::security", event="account_registered", actor_id=%session.teacher.id);
    // The account exists now; if this write fails the teacher is simply asked
    // to acknowledge the notice again after signing in.
    let version = &s.privacy.notice.version;
    match s.db.acknowledge_privacy(&session.teacher.id, version).await {
        Ok(()) => {
            tracing::info!(target: "tamara::security", event="privacy_acknowledged", actor_id=%session.teacher.id, %version)
        }
        Err(error) => tracing::warn!(%error, "Could not record privacy acknowledgement"),
    }
    session_response(session)
}
pub(super) async fn login(
    State(s): State<AppState>,
    Json(c): Json<Credentials>,
) -> Result<Response> {
    let session = match s.auth.login(&s.db, c).await {
        Ok(Login::Session(session)) => session,
        Ok(Login::SecondFactor { challenge }) => {
            tracing::info!(target: "tamara::security", event="second_factor_challenge_issued");
            return Ok(
                Json(json!({"second_factor_required": true, "challenge": challenge}))
                    .into_response(),
            );
        }
        Err(error) => {
            tracing::warn!(target: "tamara::security", event="login_failed");
            return Err(error);
        }
    };
    tracing::info!(target: "tamara::security", event="login_succeeded", actor_id=%session.teacher.id);
    session_response(session)
}
#[derive(Deserialize)]
pub(super) struct SecondFactorLogin {
    challenge: String,
    code: String,
}
pub(super) async fn login_second_factor(
    State(s): State<AppState>,
    Json(input): Json<SecondFactorLogin>,
) -> Result<Response> {
    let (session, factor) = match s
        .auth
        .complete_login(&s.db, &input.challenge, &input.code)
        .await
    {
        Ok(result) => result,
        Err(error) => {
            tracing::warn!(target: "tamara::security", event="login_failed", step="second_factor");
            return Err(error);
        }
    };
    tracing::info!(
        target: "tamara::security",
        event="login_succeeded",
        actor_id=%session.teacher.id,
        recovery_code=(factor == SecondFactor::RecoveryCode)
    );
    session_response(session)
}
pub(super) async fn auth_status(State(s): State<AppState>) -> Result<Json<Value>> {
    Ok(Json(
        json!({"setup_required": s.db.teacher_count().await? == 0}),
    ))
}
pub(super) async fn me(Identified(identity): Identified) -> Json<Identity> {
    Json(identity)
}
pub(super) async fn logout(State(s): State<AppState>, h: HeaderMap) -> Result<Response> {
    let token = cookie(&h);
    if let Ok(identity) = s.auth.identify(&s.db, token.as_deref()).await {
        tracing::info!(target: "tamara::security", event="logout", actor_id=%identity.teacher.id);
    }
    s.auth.logout(&s.db, token.as_deref()).await?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_static(
            "tamara_session=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0; Secure",
        ),
    );
    Ok(response)
}

#[derive(Deserialize)]
pub(super) struct DeleteAccount {
    pub password: String,
    pub owned_classroom_ids: Vec<String>,
}
pub(super) async fn deletion_preview(
    State(s): State<AppState>,
    Authenticated(t): Authenticated,
) -> Result<Json<crate::models::AccountDeletion>> {
    Ok(Json(s.db.account_deletion(&t.id).await?))
}
pub(super) async fn delete_account(
    State(s): State<AppState>,
    Authenticated(t): Authenticated,
    Json(input): Json<DeleteAccount>,
) -> Result<Response> {
    let proof = s.auth.confirm_password(&s.db, &t, input.password).await?;
    s.db.delete_account(&t.id, &t.id, &proof, &input.owned_classroom_ids)
        .await?;
    tracing::info!(target: "tamara::security", event="account_deleted", actor_id=%t.id, account_id=%t.id);
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_static(
            "tamara_session=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0; Secure",
        ),
    );
    Ok(response)
}
#[derive(Deserialize)]
pub(super) struct ChangeEmail {
    email: String,
    password: String,
}
pub(super) async fn change_email(
    State(s): State<AppState>,
    Authenticated(t): Authenticated,
    Json(input): Json<ChangeEmail>,
) -> Result<Json<Teacher>> {
    let address = email(&input.email)?;
    let proof = s.auth.confirm_password(&s.db, &t, input.password).await?;
    let teacher =
        s.db.change_email(&t.id, &t.id, Some(&proof), &address)
            .await?;
    tracing::info!(target: "tamara::security", event="email_changed", actor_id=%t.id, account_id=%t.id);
    Ok(Json(teacher))
}
#[derive(Deserialize)]
pub(super) struct ChangePassword {
    current_password: String,
    new_password: String,
}
pub(super) async fn change_password(
    State(s): State<AppState>,
    h: HeaderMap,
    Authenticated(t): Authenticated,
    Json(input): Json<ChangePassword>,
) -> Result<StatusCode> {
    // Authentication succeeded, so the session cookie is present.
    let token = cookie(&h).ok_or_else(|| internal("session cookie missing"))?;
    s.auth
        .change_password(
            &s.db,
            &t,
            input.current_password,
            input.new_password,
            &token,
        )
        .await?;
    tracing::info!(target: "tamara::security", event="password_changed", actor_id=%t.id, account_id=%t.id);
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
pub(super) struct ResetPassword {
    token: String,
    password: String,
}
pub(super) async fn reset_password(
    State(s): State<AppState>,
    Json(input): Json<ResetPassword>,
) -> Result<StatusCode> {
    let teacher = s
        .auth
        .reset_password(&s.db, &input.token, input.password)
        .await?;
    tracing::info!(target: "tamara::security", event="password_reset_completed", account_id=%teacher);
    Ok(StatusCode::NO_CONTENT)
}
