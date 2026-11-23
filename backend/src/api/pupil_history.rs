use super::auth::Authenticated;
use crate::{error::Result, state::AppState};
use axum::{
    Json,
    extract::{MatchedPath, Path, State},
};
use serde_json::Value;

pub(super) async fn history(
    State(s): State<AppState>,
    Authenticated(t): Authenticated,
    route: MatchedPath,
    Path(class): Path<String>,
) -> Result<Json<Value>> {
    s.auth.member(&s.db, &class, &t.id).await?;
    let history = s.db.pupil_history(&class).await?;
    super::privacy::log_read(&s, &t.id, Some(&class), &route);
    Ok(Json(history))
}
