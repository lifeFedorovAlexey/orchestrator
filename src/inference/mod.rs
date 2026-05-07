//! Inference-layer contracts and use-cases for model-backed tasks.

mod client;
mod ports;
mod service;
mod types;

/// Reqwest-backed Ollama client implementation.
pub use client::ReqwestOllamaClient;
/// Port used by the inference service to call a model backend.
pub use ports::ModelClient;
/// Application service that executes inference tasks.
pub use service::InferenceService;
/// Public request and response types used by inference tasks.
pub use types::{
    GenerateTaskRequest, GenerateTaskResponse, OllamaGenerateRequest, OllamaGenerateResponse,
};
