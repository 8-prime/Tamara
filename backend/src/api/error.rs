use crate::error::{Error, ErrorKind};
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        if matches!(self.0, ErrorKind::TwoFactorSetupRequired) {
            // A stable code lets the client switch to the enrollment screen.
            return (
                StatusCode::FORBIDDEN,
                Json(json!({"error": self.1, "code": "two_factor_setup_required"})),
            )
                .into_response();
        }
        let status = match self.0 {
            ErrorKind::BadRequest => StatusCode::BAD_REQUEST,
            ErrorKind::NotFound => StatusCode::NOT_FOUND,
            ErrorKind::Internal => StatusCode::INTERNAL_SERVER_ERROR,
            ErrorKind::Conflict => StatusCode::CONFLICT,
            ErrorKind::Unauthorized => StatusCode::UNAUTHORIZED,
            ErrorKind::Forbidden => StatusCode::FORBIDDEN,
            ErrorKind::TooManyRequests => StatusCode::TOO_MANY_REQUESTS,
            ErrorKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            ErrorKind::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            ErrorKind::TwoFactorSetupRequired => StatusCode::FORBIDDEN,
        };
        (status, Json(json!({"error": self.1}))).into_response()
    }
}
