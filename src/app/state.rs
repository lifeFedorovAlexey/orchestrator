use std::sync::Arc;

use crate::inference::InferenceService;

/// Shared dependencies required by HTTP handlers.
#[derive(Clone)]
pub struct AppState {
    /// Use-case service for model-backed task execution.
    pub inference_service: Arc<InferenceService>,
    /// Optional API key required for remote requests.
    pub api_key: Option<String>,
}

impl AppState {
    /// Creates request state and normalizes empty API keys to `None`.
    pub fn new(inference_service: Arc<InferenceService>, api_key: Option<String>) -> Self {
        Self {
            inference_service,
            api_key: api_key.filter(|value| !value.trim().is_empty()),
        }
    }
}
