use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use cosmic_protocol::ErrorBody;

pub type Result<T> = std::result::Result<T, Error>;

/// Everything a request can fail with. `Internal` is logged, and only a generic
/// message leaves the server: the details may contain paths.
#[derive(Debug)]
pub enum Error {
    Unauthorized,
    Forbidden,
    NotFound(&'static str),
    Invalid(String),
    TooManyAttempts {
        seconds: u64,
    },
    /// Something outside the server failed, such as a metadata provider or an
    /// unreadable book. The message is meant for the user.
    Failed(String),
    Internal(anyhow::Error),
}

impl Error {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }

    pub(crate) fn parts(&self) -> (StatusCode, &'static str, String) {
        match self {
            Self::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "Sign in to continue".into(),
            ),
            Self::Forbidden => (
                StatusCode::FORBIDDEN,
                "forbidden",
                "Your account is not allowed to do this".into(),
            ),
            Self::NotFound(what) => (
                StatusCode::NOT_FOUND,
                "not_found",
                format!("{what} not found"),
            ),
            Self::Invalid(message) => (StatusCode::BAD_REQUEST, "invalid", message.clone()),
            Self::TooManyAttempts { seconds } => (
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_attempts",
                format!("Too many attempts. Try again in {seconds} seconds"),
            ),
            Self::Failed(message) => (StatusCode::BAD_GATEWAY, "failed", message.clone()),
            Self::Internal(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "The server ran into a problem. Its log has the details".into(),
            ),
        }
    }
}

impl<E: Into<anyhow::Error>> From<E> for Error {
    fn from(e: E) -> Self {
        Self::Internal(e.into())
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        if let Self::Internal(e) = &self {
            tracing::error!("{e:#}");
        }
        let (status, code, message) = self.parts();
        let body = ErrorBody {
            code: code.into(),
            message,
        };
        (status, Json(body)).into_response()
    }
}
