//! Errors returned by the API, always as `{"error": "..."}`.

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use typing_core::api::ErrorBody;

#[derive(Debug)]
pub enum AppError {
    BadRequest(String),
    /// Not signed in, or wrong username or password.
    Unauthorized(String),
    Forbidden(String),
    NotFound(String),
    TooManyRequests {
        message: String,
        retry_after_secs: u64,
    },
    /// The server isn't set up for this (no API key for the chosen provider).
    Unavailable(String),
    /// The Claude or Gemini API call failed.
    Upstream(String),
    /// A bug or a database problem. The details go to the log, not the browser.
    Internal(String),
}

impl AppError {
    pub fn signed_out() -> Self {
        AppError::Unauthorized("Sign in to continue.".into())
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::Internal(format!("database: {e}"))
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message, retry) = match self {
            AppError::BadRequest(m) => (StatusCode::BAD_REQUEST, m, None),
            AppError::Unauthorized(m) => (StatusCode::UNAUTHORIZED, m, None),
            AppError::Forbidden(m) => (StatusCode::FORBIDDEN, m, None),
            AppError::NotFound(m) => (StatusCode::NOT_FOUND, m, None),
            AppError::TooManyRequests {
                message,
                retry_after_secs,
            } => (
                StatusCode::TOO_MANY_REQUESTS,
                message,
                Some(retry_after_secs),
            ),
            AppError::Unavailable(m) => (StatusCode::SERVICE_UNAVAILABLE, m, None),
            AppError::Upstream(m) => (StatusCode::BAD_GATEWAY, m, None),
            AppError::Internal(detail) => {
                tracing::error!("{detail}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Something went wrong on the server. Its log has the details.".to_string(),
                    None,
                )
            }
        };
        let mut res = (status, Json(ErrorBody { error: message })).into_response();
        if let Some(secs) = retry {
            if let Ok(v) = HeaderValue::from_str(&secs.to_string()) {
                res.headers_mut().insert(header::RETRY_AFTER, v);
            }
        }
        res
    }
}
