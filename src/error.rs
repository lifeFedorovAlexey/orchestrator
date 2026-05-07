use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;
use thiserror::Error;

/// Application-wide result alias.
pub type Result<T> = std::result::Result<T, AppError>;

/// Errors produced by the orchestrator runtime and its adapters.
#[derive(Debug, Error)]
pub enum AppError {
    /// Filesystem or process I/O failed.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// TOML input could not be parsed into a configuration type.
    #[error("TOML parse error: {0}")]
    TomlDe(#[from] toml::de::Error),
    /// Runtime configuration is present but invalid.
    #[error("Configuration error: {0}")]
    Config(String),
    /// A referenced task, backend, or resource was not found.
    #[error("Resource not found: {0}")]
    NotFound(String),
    /// An external command exited unsuccessfully.
    #[error("Command failed: {0}")]
    CommandFailed(String),
    /// A backend did not become healthy before its startup deadline.
    #[error("Backend startup timed out: {0}")]
    StartupTimeout(String),
    /// An upstream HTTP client call failed.
    #[error("Upstream HTTP error: {0}")]
    HttpClient(#[from] reqwest::Error),
    /// The backend is overloaded and cannot accept more requests.
    #[error("Too many requests: {0}")]
    TooManyRequests(String),
    /// The caller did not satisfy authentication requirements.
    #[error("Unauthorized")]
    Unauthorized,
}

impl AppError {
    fn status_code(&self) -> StatusCode {
        match self {
            Self::TooManyRequests(_) => StatusCode::TOO_MANY_REQUESTS,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Config(_) | Self::CommandFailed(_) | Self::StartupTimeout(_) => {
                StatusCode::BAD_GATEWAY
            }
            Self::Io(_) | Self::TomlDe(_) | Self::HttpClient(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status_code();
        let body = Json(json!({
            "error": self.to_string(),
        }));

        (status, body).into_response()
    }
}
