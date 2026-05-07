use std::time::Duration;

/// In-memory runtime state tracked for one backend unit.
#[derive(Debug, Clone, Copy)]
pub struct BackendRuntimeState {
    /// Whether the orchestrator currently considers the backend running.
    pub running: bool,
    /// Last time the backend was used by a task.
    pub last_used_at: Duration,
    /// Number of currently admitted requests, including queued and executing.
    pub active_requests: usize,
}
