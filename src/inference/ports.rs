use async_trait::async_trait;

use crate::{
    config::EffectiveBackendConfig,
    error::Result,
    inference::{OllamaGenerateRequest, OllamaGenerateResponse},
};

/// Port used by the inference service to talk to a concrete model backend.
#[async_trait]
pub trait ModelClient: Send + Sync {
    /// Sends a generation request to the provided backend.
    async fn generate(
        &self,
        backend: &EffectiveBackendConfig,
        request: OllamaGenerateRequest,
    ) -> Result<OllamaGenerateResponse>;
}
