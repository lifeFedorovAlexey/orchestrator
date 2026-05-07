use axum::http::HeaderMap;
use tracing::warn;

use crate::error::{AppError, Result};

/// Validates the incoming API key when one is configured for the server.
pub fn authorize(headers: &HeaderMap, expected_api_key: Option<&str>) -> Result<()> {
    let Some(expected_api_key) = expected_api_key else {
        return Ok(());
    };

    let supplied = headers
        .get("x-api-key")
        .and_then(|value| value.to_str().ok());

    if supplied == Some(expected_api_key) {
        Ok(())
    } else {
        warn!(
            event_type = "security_audit_event",
            auth_scheme = "api_key",
            outcome = "rejected",
            reason = "missing_or_invalid_api_key",
            "request authorization failed"
        );
        Err(AppError::Unauthorized)
    }
}
