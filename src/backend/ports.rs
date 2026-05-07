use async_trait::async_trait;
use std::time::Duration;

use crate::{config::EffectiveBackendConfig, error::Result};

/// Executes a runtime command such as `docker start ...` or `docker stop ...`.
#[async_trait]
pub trait CommandExecutor: Send + Sync {
    /// Runs the provided command tokens and returns an error on failure.
    async fn run(&self, command: &[String]) -> Result<()>;
}

/// Probes whether a backend service is healthy and ready to receive work.
#[async_trait]
pub trait HealthChecker: Send + Sync {
    /// Returns `true` when the backend is considered ready.
    async fn is_healthy(&self, backend: &EffectiveBackendConfig) -> Result<bool>;
}

/// Provides the current time for lifecycle logic and tests.
pub trait Clock: Send + Sync {
    /// Returns the current instant used by the manager.
    fn now(&self) -> Duration;
}
