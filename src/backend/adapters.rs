use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use tokio::process::Command;

use crate::{
    backend::{Clock, CommandExecutor, HealthChecker},
    config::EffectiveBackendConfig,
    error::{AppError, Result},
};

/// Default clock backed by system time.
#[derive(Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
    }
}

/// Command executor that spawns local subprocesses via Tokio.
pub struct ProcessCommandExecutor;

#[async_trait]
impl CommandExecutor for ProcessCommandExecutor {
    async fn run(&self, command: &[String]) -> Result<()> {
        let (program, args) = command
            .split_first()
            .ok_or_else(|| AppError::Config("Command cannot be empty".to_owned()))?;

        let status = Command::new(program).args(args).status().await?;
        if status.success() {
            Ok(())
        } else {
            Err(AppError::CommandFailed(command.join(" ")))
        }
    }
}

/// HTTP-based healthchecker used for service-style backends.
pub struct ReqwestHealthChecker {
    client: reqwest::Client,
}

impl ReqwestHealthChecker {
    /// Creates a healthchecker using the provided shared HTTP client.
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl HealthChecker for ReqwestHealthChecker {
    async fn is_healthy(&self, backend: &EffectiveBackendConfig) -> Result<bool> {
        let response = self.client.get(&backend.healthcheck_url).send().await;

        match response {
            Ok(response) => Ok(response.status().is_success()),
            Err(_) => Ok(false),
        }
    }
}
