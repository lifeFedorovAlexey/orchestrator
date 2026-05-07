use serde::{Deserialize, Serialize};

/// External request payload accepted by the generate task route.
#[derive(Debug, Clone, Deserialize)]
pub struct GenerateTaskRequest {
    /// Optional model override chosen by the caller.
    pub model: Option<String>,
    /// User prompt forwarded to the model backend.
    pub prompt: String,
    /// Optional system prompt forwarded to the model backend.
    pub system: Option<String>,
}

/// Structured response returned by the generate task route.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct GenerateTaskResponse {
    /// Task identifier used to fulfill the request.
    pub task: String,
    /// Backend identifier that handled the request.
    pub backend: String,
    /// Final model name used for generation.
    pub model: String,
    /// Textual model response.
    pub response: String,
}

/// Payload sent from the orchestrator to Ollama's `/api/generate` endpoint.
#[derive(Debug, Clone, Serialize)]
pub struct OllamaGenerateRequest {
    /// Model name to execute.
    pub model: String,
    /// Prompt content for inference.
    pub prompt: String,
    /// Optional system prompt.
    pub system: Option<String>,
    /// Whether the upstream backend should stream partial tokens.
    pub stream: bool,
}

/// Minimal response shape consumed from Ollama's generate API.
#[derive(Debug, Clone, Deserialize)]
pub struct OllamaGenerateResponse {
    /// Full textual response returned by Ollama.
    pub response: String,
}
