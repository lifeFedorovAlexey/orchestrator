use serde::Deserialize;

/// Task manifest loaded from `tasks/*/task.toml`.
#[derive(Debug, Clone, Deserialize)]
pub struct TaskManifest {
    /// Stable task identifier used by the orchestrator.
    pub name: String,
    /// Route path exposed by the HTTP layer for the task.
    pub route: String,
    /// Backend required before the task can run.
    pub required_backend: String,
    /// Optional default model chosen when the caller omits one.
    pub default_model: Option<String>,
}
