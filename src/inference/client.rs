use async_trait::async_trait;

use crate::{
    config::EffectiveBackendConfig,
    error::Result,
    inference::{ModelClient, OllamaGenerateRequest, OllamaGenerateResponse},
};

/// Ollama client backed by Reqwest.
pub struct ReqwestOllamaClient {
    client: reqwest::Client,
}

impl ReqwestOllamaClient {
    /// Creates a client using the provided shared HTTP client.
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl ModelClient for ReqwestOllamaClient {
    async fn generate(
        &self,
        backend: &EffectiveBackendConfig,
        request: OllamaGenerateRequest,
    ) -> Result<OllamaGenerateResponse> {
        let response = self
            .client
            .post(format!("{}/api/generate", backend.base_url))
            .json(&request)
            .send()
            .await?
            .error_for_status()?;

        Ok(response.json().await?)
    }
}
