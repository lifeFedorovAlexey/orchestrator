use std::{collections::HashMap, sync::Arc};

use tokio::{sync::Mutex as AsyncMutex, time::sleep};
use tracing::{info, warn};

use crate::{
    backend::{BackendRuntimeState, Clock, CommandExecutor, EffectiveBackendConfig, HealthChecker},
    error::{AppError, Result},
};

/// Owns backend lifecycle orchestration for all configured backend units.
#[derive(Clone)]
pub struct BackendManager {
    backends: HashMap<String, EffectiveBackendConfig>,
    states: Arc<AsyncMutex<HashMap<String, BackendRuntimeState>>>,
    locks: Arc<HashMap<String, Arc<AsyncMutex<()>>>>,
    executor: Arc<dyn CommandExecutor>,
    health_checker: Arc<dyn HealthChecker>,
    clock: Arc<dyn Clock>,
}

impl BackendManager {
    /// Creates a manager from backend descriptors and runtime adapter ports.
    pub fn new(
        backends: HashMap<String, EffectiveBackendConfig>,
        executor: Arc<dyn CommandExecutor>,
        health_checker: Arc<dyn HealthChecker>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let locks = backends
            .keys()
            .map(|name| (name.clone(), Arc::new(AsyncMutex::new(()))))
            .collect();

        Self {
            backends,
            states: Arc::new(AsyncMutex::new(HashMap::new())),
            locks: Arc::new(locks),
            executor,
            health_checker,
            clock,
        }
    }

    /// Ensures a backend is healthy before a task uses it.
    ///
    /// If the backend is already healthy, no start command is issued. Otherwise
    /// the manager executes the backend start command and waits until the
    /// healthcheck passes or the startup timeout expires.
    pub async fn ensure_ready(&self, backend_name: &str) -> Result<EffectiveBackendConfig> {
        let backend = self.backend(backend_name)?;
        let backend_lock = self.backend_lock(backend_name)?.clone();
        let _guard = backend_lock.lock().await;

        if self.health_checker.is_healthy(&backend).await? {
            info!(
                event_type = "backend_lifecycle_event",
                backend = %backend.name,
                runtime = %backend.runtime,
                state = "ready",
                outcome = "already_healthy",
                "backend already healthy"
            );
            self.update_state(backend_name, true).await;
            return Ok(backend);
        }

        info!(
            event_type = "backend_lifecycle_event",
            backend = %backend.name,
            runtime = %backend.runtime,
            state = "starting",
            command = %backend.start_command.join(" "),
            "starting backend"
        );
        self.executor.run(&backend.start_command).await?;

        let deadline = self.clock.now() + backend.startup_timeout;
        loop {
            if self.health_checker.is_healthy(&backend).await? {
                info!(
                    event_type = "backend_lifecycle_event",
                    backend = %backend.name,
                    runtime = %backend.runtime,
                    state = "ready",
                    outcome = "started",
                    "backend became healthy"
                );
                self.update_state(backend_name, true).await;
                return Ok(backend);
            }

            if self.clock.now() >= deadline {
                warn!(
                    event_type = "backend_lifecycle_event",
                    backend = %backend.name,
                    runtime = %backend.runtime,
                    state = "failed",
                    reason = "startup_timeout",
                    "backend startup timed out"
                );
                return Err(AppError::StartupTimeout(backend_name.to_owned()));
            }

            sleep(backend.healthcheck_interval).await;
        }
    }

    /// Marks a backend as recently used so idle shutdown is postponed.
    pub async fn mark_used(&self, backend_name: &str) -> Result<()> {
        let backend = self.backend(backend_name)?;
        self.update_state(backend_name, true).await;
        info!(
            event_type = "backend_lifecycle_event",
            backend = %backend.name,
            runtime = %backend.runtime,
            state = "busy",
            "backend marked as recently used"
        );
        Ok(())
    }

    /// Stops any running backends whose idle TTL has expired.
    pub async fn sweep_idle_backends(&self) -> Result<()> {
        let now = self.clock.now();
        let candidates = {
            let states = self.states.lock().await;
            states
                .iter()
                .filter_map(|(name, state)| {
                    let backend = self.backends.get(name)?;
                    if state.running && now.saturating_sub(state.last_used_at) >= backend.idle_ttl {
                        Some(name.clone())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };

        for backend_name in candidates {
            let backend = self.backend(&backend_name)?;
            let backend_lock = self.backend_lock(&backend_name)?.clone();
            let _guard = backend_lock.lock().await;

            let should_stop = {
                let states = self.states.lock().await;
                states
                    .get(&backend_name)
                    .map(|state| {
                        state.running && now.saturating_sub(state.last_used_at) >= backend.idle_ttl
                    })
                    .unwrap_or(false)
            };

            if !should_stop {
                continue;
            }

            info!(
                event_type = "backend_lifecycle_event",
                backend = %backend.name,
                runtime = %backend.runtime,
                state = "stopping",
                reason = "idle_timeout",
                command = %backend.stop_command.join(" "),
                "stopping idle backend"
            );
            self.executor.run(&backend.stop_command).await?;

            let mut states = self.states.lock().await;
            if let Some(state) = states.get_mut(&backend_name) {
                state.running = false;
            }
            info!(
                event_type = "backend_lifecycle_event",
                backend = %backend.name,
                runtime = %backend.runtime,
                state = "stopped",
                reason = "idle_timeout",
                "backend stopped after idle timeout"
            );
        }

        Ok(())
    }

    fn backend(&self, backend_name: &str) -> Result<EffectiveBackendConfig> {
        self.backends
            .get(backend_name)
            .cloned()
            .ok_or_else(|| AppError::NotFound(format!("backend `{backend_name}`")))
    }

    fn backend_lock(&self, backend_name: &str) -> Result<&Arc<AsyncMutex<()>>> {
        self.locks
            .get(backend_name)
            .ok_or_else(|| AppError::NotFound(format!("backend lock `{backend_name}`")))
    }

    async fn update_state(&self, backend_name: &str, running: bool) {
        let mut states = self.states.lock().await;
        states.insert(
            backend_name.to_owned(),
            BackendRuntimeState {
                running,
                last_used_at: self.clock.now(),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
        time::Duration,
    };

    use async_trait::async_trait;

    use super::*;
    use crate::test_support::SharedLogBuffer;

    fn backend_config() -> EffectiveBackendConfig {
        EffectiveBackendConfig {
            name: "ollama".to_owned(),
            runtime: "docker".to_owned(),
            base_url: "http://127.0.0.1:11434".to_owned(),
            healthcheck_url: "http://127.0.0.1:11434/api/tags".to_owned(),
            start_command: vec!["docker".to_owned(), "start".to_owned(), "ollama".to_owned()],
            stop_command: vec!["docker".to_owned(), "stop".to_owned(), "ollama".to_owned()],
            startup_timeout: Duration::from_secs(5),
            idle_ttl: Duration::from_secs(10),
            healthcheck_interval: Duration::ZERO,
        }
    }

    #[derive(Default)]
    struct FakeCommandExecutor {
        calls: Mutex<Vec<Vec<String>>>,
    }

    #[async_trait]
    impl CommandExecutor for FakeCommandExecutor {
        async fn run(&self, command: &[String]) -> Result<()> {
            self.calls.lock().unwrap().push(command.to_vec());
            Ok(())
        }
    }

    struct FakeHealthChecker {
        checks: Mutex<Vec<bool>>,
    }

    impl FakeHealthChecker {
        fn new(checks: Vec<bool>) -> Self {
            Self {
                checks: Mutex::new(checks),
            }
        }
    }

    #[async_trait]
    impl HealthChecker for FakeHealthChecker {
        async fn is_healthy(&self, _: &EffectiveBackendConfig) -> Result<bool> {
            let mut checks = self.checks.lock().unwrap();
            if checks.is_empty() {
                return Ok(true);
            }

            Ok(checks.remove(0))
        }
    }

    struct ManualClock {
        now: Mutex<Duration>,
    }

    impl ManualClock {
        fn new(now: Duration) -> Self {
            Self {
                now: Mutex::new(now),
            }
        }

        fn advance(&self, by: Duration) {
            let mut now = self.now.lock().unwrap();
            *now += by;
        }
    }

    impl Clock for ManualClock {
        fn now(&self) -> Duration {
            *self.now.lock().unwrap()
        }
    }

    #[tokio::test]
    async fn starts_backend_when_unhealthy_then_stops_after_idle_timeout() {
        let backend = backend_config();
        let backends = HashMap::from([(backend.name.clone(), backend)]);
        let executor = Arc::new(FakeCommandExecutor::default());
        let health_checker = Arc::new(FakeHealthChecker::new(vec![false, true]));
        let clock = Arc::new(ManualClock::new(Duration::from_secs(0)));
        let manager =
            BackendManager::new(backends, executor.clone(), health_checker, clock.clone());

        manager.ensure_ready("ollama").await.unwrap();

        clock.advance(Duration::from_secs(11));
        manager.sweep_idle_backends().await.unwrap();

        let calls = executor.calls.lock().unwrap().clone();
        assert_eq!(
            calls,
            vec![
                vec!["docker".to_owned(), "start".to_owned(), "ollama".to_owned()],
                vec!["docker".to_owned(), "stop".to_owned(), "ollama".to_owned()],
            ]
        );
    }

    #[tokio::test]
    async fn healthy_backend_skips_start_command() {
        let backend = backend_config();
        let backends = HashMap::from([(backend.name.clone(), backend)]);
        let executor = Arc::new(FakeCommandExecutor::default());
        let health_checker = Arc::new(FakeHealthChecker::new(vec![true]));
        let clock = Arc::new(ManualClock::new(Duration::from_secs(0)));
        let manager = BackendManager::new(backends, executor.clone(), health_checker, clock);

        manager.ensure_ready("ollama").await.unwrap();

        assert!(executor.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn backend_manager_writes_start_and_stop_events() {
        let (logs, _guard) = SharedLogBuffer::capture();
        let backend = backend_config();
        let backends = HashMap::from([(backend.name.clone(), backend)]);
        let executor = Arc::new(FakeCommandExecutor::default());
        let health_checker = Arc::new(FakeHealthChecker::new(vec![false, true]));
        let clock = Arc::new(ManualClock::new(Duration::from_secs(0)));
        let manager =
            BackendManager::new(backends, executor.clone(), health_checker, clock.clone());

        manager.ensure_ready("ollama").await.unwrap();
        clock.advance(Duration::from_secs(11));
        manager.sweep_idle_backends().await.unwrap();

        let output = logs.contents();
        assert!(output.contains("backend_lifecycle_event"));
        assert!(output.contains("starting backend"));
        assert!(output.contains("backend stopped after idle timeout"));
    }
}
