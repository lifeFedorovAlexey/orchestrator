use std::time::Duration;

use serde::Deserialize;

use crate::config::AppConfig;

/// Raw backend descriptor loaded from `backends/*.toml`.
#[derive(Debug, Clone, Deserialize)]
pub struct BackendDescriptor {
    /// Logical backend identifier referenced by tasks.
    pub name: String,
    /// Runtime family such as `docker`.
    pub runtime: String,
    /// Service endpoints exposed by the backend once started.
    pub service: BackendServiceDescriptor,
    /// Commands used to start and stop the backend.
    pub commands: BackendCommands,
    /// Optional lifecycle overrides for this backend only.
    #[serde(default)]
    pub lifecycle: BackendLifecycleOverrides,
}

/// Service endpoints used by the orchestrator to call and probe a backend.
#[derive(Debug, Clone, Deserialize)]
pub struct BackendServiceDescriptor {
    /// Base URL used for normal task traffic.
    pub base_url: String,
    /// Healthcheck URL used during backend startup and readiness checks.
    pub healthcheck_url: String,
}

/// Start and stop commands for a backend runtime unit.
#[derive(Debug, Clone, Deserialize)]
pub struct BackendCommands {
    /// Tokenized command used to start the backend.
    pub start: Vec<String>,
    /// Tokenized command used to stop the backend.
    pub stop: Vec<String>,
}

/// Per-backend lifecycle overrides on top of global runtime defaults.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct BackendLifecycleOverrides {
    /// Optional startup timeout in seconds.
    pub startup_timeout_sec: Option<u64>,
    /// Optional idle TTL in seconds.
    pub idle_ttl_sec: Option<u64>,
    /// Optional healthcheck polling interval in milliseconds.
    pub healthcheck_interval_ms: Option<u64>,
    /// Optional max concurrent request count for this backend.
    pub max_concurrent_requests: Option<usize>,
    /// Optional bounded queue depth for this backend.
    pub max_queue_depth: Option<usize>,
    /// Optional wait timeout for queued requests in milliseconds.
    pub request_acquire_timeout_ms: Option<u64>,
}

/// Fully resolved backend configuration used at runtime.
#[derive(Debug, Clone)]
pub struct EffectiveBackendConfig {
    /// Logical backend identifier referenced by tasks.
    pub name: String,
    /// Runtime family such as `docker`.
    pub runtime: String,
    /// Base URL used for normal task traffic.
    pub base_url: String,
    /// Healthcheck URL used during backend startup.
    pub healthcheck_url: String,
    /// Tokenized command used to start the backend.
    pub start_command: Vec<String>,
    /// Tokenized command used to stop the backend.
    pub stop_command: Vec<String>,
    /// Effective startup timeout after global defaults are merged.
    pub startup_timeout: Duration,
    /// Effective idle TTL after global defaults are merged.
    pub idle_ttl: Duration,
    /// Effective healthcheck polling interval after merge.
    pub healthcheck_interval: Duration,
    /// Effective maximum number of concurrent requests allowed.
    pub max_concurrent_requests: usize,
    /// Effective bounded queue depth allowed before rejection.
    pub max_queue_depth: usize,
    /// Effective timeout for waiting on an execution slot.
    pub request_acquire_timeout: Duration,
}

impl EffectiveBackendConfig {
    /// Merges a raw descriptor with top-level runtime defaults.
    pub fn from_descriptor(config: &AppConfig, descriptor: BackendDescriptor) -> Self {
        Self {
            name: descriptor.name,
            runtime: descriptor.runtime,
            base_url: descriptor.service.base_url,
            healthcheck_url: descriptor.service.healthcheck_url,
            start_command: descriptor.commands.start,
            stop_command: descriptor.commands.stop,
            startup_timeout: Duration::from_secs(
                descriptor
                    .lifecycle
                    .startup_timeout_sec
                    .unwrap_or(config.runtime.default_backend_startup_timeout_sec),
            ),
            idle_ttl: Duration::from_secs(
                descriptor
                    .lifecycle
                    .idle_ttl_sec
                    .unwrap_or(config.runtime.default_backend_idle_ttl_sec),
            ),
            healthcheck_interval: Duration::from_millis(
                descriptor
                    .lifecycle
                    .healthcheck_interval_ms
                    .unwrap_or(config.runtime.backend_healthcheck_interval_ms),
            ),
            max_concurrent_requests: descriptor
                .lifecycle
                .max_concurrent_requests
                .unwrap_or(config.runtime.default_backend_max_concurrent_requests),
            max_queue_depth: descriptor
                .lifecycle
                .max_queue_depth
                .unwrap_or(config.runtime.default_backend_max_queue_depth),
            request_acquire_timeout: Duration::from_millis(
                descriptor
                    .lifecycle
                    .request_acquire_timeout_ms
                    .unwrap_or(config.runtime.backend_request_acquire_timeout_ms),
            ),
        }
    }
}
