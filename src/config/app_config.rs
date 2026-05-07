use std::{fs, path::Path};

use serde::Deserialize;

use crate::error::Result;

/// Root application configuration loaded during bootstrap.
#[derive(Debug, Clone, Deserialize)]
pub struct AppConfig {
    /// HTTP server settings.
    pub server: ServerConfig,
    /// Global runtime defaults for backend lifecycle behavior.
    #[serde(default)]
    pub runtime: RuntimeConfig,
    /// Authentication-related settings.
    #[serde(default)]
    pub security: SecurityConfig,
}

/// Network settings for the HTTP server.
#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    /// Socket address the API server binds to.
    pub bind_addr: String,
}

/// Global backend lifecycle defaults shared across descriptors.
#[derive(Debug, Clone, Deserialize)]
pub struct RuntimeConfig {
    /// Default startup timeout for a backend when no override is present.
    #[serde(default = "default_startup_timeout_sec")]
    pub default_backend_startup_timeout_sec: u64,
    /// Default idle TTL before a running backend is stopped.
    #[serde(default = "default_idle_ttl_sec")]
    pub default_backend_idle_ttl_sec: u64,
    /// Sweep interval used by the idle backend janitor.
    #[serde(default = "default_idle_check_interval_sec")]
    pub backend_idle_check_interval_sec: u64,
    /// Polling interval for backend healthchecks.
    #[serde(default = "default_healthcheck_interval_ms")]
    pub backend_healthcheck_interval_ms: u64,
    /// Default maximum number of concurrent requests per backend.
    #[serde(default = "default_max_concurrent_requests")]
    pub default_backend_max_concurrent_requests: usize,
    /// Default bounded queue depth per backend before requests are rejected.
    #[serde(default = "default_max_queue_depth")]
    pub default_backend_max_queue_depth: usize,
    /// Maximum time a queued request may wait for an execution slot.
    #[serde(default = "default_acquire_timeout_ms")]
    pub backend_request_acquire_timeout_ms: u64,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            default_backend_startup_timeout_sec: default_startup_timeout_sec(),
            default_backend_idle_ttl_sec: default_idle_ttl_sec(),
            backend_idle_check_interval_sec: default_idle_check_interval_sec(),
            backend_healthcheck_interval_ms: default_healthcheck_interval_ms(),
            default_backend_max_concurrent_requests: default_max_concurrent_requests(),
            default_backend_max_queue_depth: default_max_queue_depth(),
            backend_request_acquire_timeout_ms: default_acquire_timeout_ms(),
        }
    }
}

/// Security configuration for remote access.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct SecurityConfig {
    /// Optional shared API key accepted by the HTTP layer.
    #[serde(default)]
    pub api_key: Option<String>,
}

impl AppConfig {
    /// Loads and parses the top-level orchestrator TOML file.
    pub fn load_from(path: impl AsRef<Path>) -> Result<Self> {
        let contents = fs::read_to_string(path)?;
        Ok(toml::from_str(&contents)?)
    }
}

const fn default_startup_timeout_sec() -> u64 {
    60
}

const fn default_idle_ttl_sec() -> u64 {
    600
}

const fn default_idle_check_interval_sec() -> u64 {
    30
}

const fn default_healthcheck_interval_ms() -> u64 {
    500
}

const fn default_max_concurrent_requests() -> usize {
    2
}

const fn default_max_queue_depth() -> usize {
    8
}

const fn default_acquire_timeout_ms() -> u64 {
    15_000
}
