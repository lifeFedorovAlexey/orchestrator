use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use tokio::{
    sync::{Mutex as AsyncMutex, OwnedSemaphorePermit, Semaphore},
    time::{sleep, timeout},
};
use tracing::{info, warn};

use crate::{
    backend::{BackendRuntimeState, Clock, CommandExecutor, EffectiveBackendConfig, HealthChecker},
    error::{AppError, Result},
};

/// Owns backend lifecycle orchestration for all configured backend units.
#[derive(Clone)]
pub struct BackendManager {
    backends: HashMap<String, EffectiveBackendConfig>,
    states: Arc<Mutex<HashMap<String, BackendRuntimeState>>>,
    controls: Arc<HashMap<String, Arc<BackendControl>>>,
    executor: Arc<dyn CommandExecutor>,
    health_checker: Arc<dyn HealthChecker>,
    clock: Arc<dyn Clock>,
}

#[derive(Debug)]
struct BackendControl {
    lifecycle_lock: AsyncMutex<()>,
    admission_limit: Arc<Semaphore>,
    execution_limit: Arc<Semaphore>,
}

/// Holds backend capacity while a request is queued or executing.
///
/// Dropping the lease releases capacity and updates the backend's last-used
/// timestamp for idle shutdown purposes.
pub struct BackendRequestLease {
    backend_name: String,
    states: Arc<Mutex<HashMap<String, BackendRuntimeState>>>,
    clock: Arc<dyn Clock>,
    _admission_permit: OwnedSemaphorePermit,
    _execution_permit: OwnedSemaphorePermit,
}

impl Drop for BackendRequestLease {
    fn drop(&mut self) {
        let mut states = self.states.lock().unwrap();
        if let Some(state) = states.get_mut(&self.backend_name) {
            state.active_requests = state.active_requests.saturating_sub(1);
            state.last_used_at = self.clock.now();
        }
    }
}

impl BackendManager {
    /// Creates a manager from backend descriptors and runtime adapter ports.
    pub fn new(
        backends: HashMap<String, EffectiveBackendConfig>,
        executor: Arc<dyn CommandExecutor>,
        health_checker: Arc<dyn HealthChecker>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let controls = backends
            .keys()
            .filter_map(|name| {
                let backend = backends.get(name)?;
                Some((
                    name.clone(),
                    Arc::new(BackendControl {
                        lifecycle_lock: AsyncMutex::new(()),
                        admission_limit: Arc::new(Semaphore::new(
                            backend.max_concurrent_requests + backend.max_queue_depth,
                        )),
                        execution_limit: Arc::new(Semaphore::new(backend.max_concurrent_requests)),
                    }),
                ))
            })
            .collect();

        Self {
            backends,
            states: Arc::new(Mutex::new(HashMap::new())),
            controls: Arc::new(controls),
            executor,
            health_checker,
            clock,
        }
    }

    /// Acquires bounded backend capacity for one request and ensures the
    /// backend is ready before the request executes.
    pub async fn acquire_request(
        &self,
        backend_name: &str,
    ) -> Result<(EffectiveBackendConfig, BackendRequestLease)> {
        let backend = self.backend(backend_name)?;
        let control = self.backend_control(backend_name)?.clone();

        let admission_permit = match control.admission_limit.clone().try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                warn!(
                    event_type = "backpressure_event",
                    backend = %backend.name,
                    runtime = %backend.runtime,
                    reason = "queue_full",
                    max_concurrent_requests = backend.max_concurrent_requests,
                    max_queue_depth = backend.max_queue_depth,
                    "backend request rejected because queue is full"
                );
                return Err(AppError::TooManyRequests(format!(
                    "backend `{}` queue is full",
                    backend.name
                )));
            }
        };

        self.increment_active_requests(backend_name, true);

        let execution_permit = match timeout(
            backend.request_acquire_timeout,
            control.execution_limit.clone().acquire_owned(),
        )
        .await
        {
            Ok(Ok(permit)) => permit,
            Ok(Err(_)) | Err(_) => {
                self.decrement_active_requests(backend_name);
                warn!(
                    event_type = "backpressure_event",
                    backend = %backend.name,
                    runtime = %backend.runtime,
                    reason = "acquire_timeout",
                    acquire_timeout_ms = backend.request_acquire_timeout.as_millis() as u64,
                    "backend request timed out waiting for an execution slot"
                );
                return Err(AppError::TooManyRequests(format!(
                    "backend `{}` is saturated",
                    backend.name
                )));
            }
        };

        let backend = self.ensure_ready(backend_name).await?;
        let lease = BackendRequestLease {
            backend_name: backend.name.clone(),
            states: self.states.clone(),
            clock: self.clock.clone(),
            _admission_permit: admission_permit,
            _execution_permit: execution_permit,
        };

        info!(
            event_type = "backend_lifecycle_event",
            backend = %backend.name,
            runtime = %backend.runtime,
            state = "busy",
            active_requests = self.active_request_count(backend_name),
            "backend request admitted"
        );

        Ok((backend, lease))
    }

    /// Ensures a backend is healthy before a task uses it.
    ///
    /// If the backend is already healthy, no start command is issued. Otherwise
    /// the manager executes the backend start command and waits until the
    /// healthcheck passes or the startup timeout expires.
    pub async fn ensure_ready(&self, backend_name: &str) -> Result<EffectiveBackendConfig> {
        let backend = self.backend(backend_name)?;
        let control = self.backend_control(backend_name)?.clone();
        let _guard = control.lifecycle_lock.lock().await;

        if self.health_checker.is_healthy(&backend).await? {
            info!(
                event_type = "backend_lifecycle_event",
                backend = %backend.name,
                runtime = %backend.runtime,
                state = "ready",
                outcome = "already_healthy",
                "backend already healthy"
            );
            self.update_state(backend_name, true);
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
                self.update_state(backend_name, true);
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

    /// Stops any running backends whose idle TTL has expired.
    pub async fn sweep_idle_backends(&self) -> Result<()> {
        let now = self.clock.now();
        let candidates = {
            let states = self.states.lock().unwrap();
            states
                .iter()
                .filter_map(|(name, state)| {
                    let backend = self.backends.get(name)?;
                    if state.running
                        && state.active_requests == 0
                        && now.saturating_sub(state.last_used_at) >= backend.idle_ttl
                    {
                        Some(name.clone())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };

        for backend_name in candidates {
            let backend = self.backend(&backend_name)?;
            let control = self.backend_control(&backend_name)?.clone();
            let _guard = control.lifecycle_lock.lock().await;

            let should_stop = {
                let states = self.states.lock().unwrap();
                states
                    .get(&backend_name)
                    .map(|state| {
                        state.running
                            && state.active_requests == 0
                            && now.saturating_sub(state.last_used_at) >= backend.idle_ttl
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

            let mut states = self.states.lock().unwrap();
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

    fn backend_control(&self, backend_name: &str) -> Result<&Arc<BackendControl>> {
        self.controls
            .get(backend_name)
            .ok_or_else(|| AppError::NotFound(format!("backend control `{backend_name}`")))
    }

    fn update_state(&self, backend_name: &str, running: bool) {
        let mut states = self.states.lock().unwrap();
        let active_requests = states
            .get(backend_name)
            .map(|state| state.active_requests)
            .unwrap_or(0);
        states.insert(
            backend_name.to_owned(),
            BackendRuntimeState {
                running,
                last_used_at: self.clock.now(),
                active_requests,
            },
        );
    }

    fn increment_active_requests(&self, backend_name: &str, running: bool) {
        let mut states = self.states.lock().unwrap();
        let entry = states
            .entry(backend_name.to_owned())
            .or_insert(BackendRuntimeState {
                running,
                last_used_at: self.clock.now(),
                active_requests: 0,
            });
        entry.running = running;
        entry.active_requests += 1;
        entry.last_used_at = self.clock.now();
    }

    fn decrement_active_requests(&self, backend_name: &str) {
        let mut states = self.states.lock().unwrap();
        if let Some(state) = states.get_mut(backend_name) {
            state.active_requests = state.active_requests.saturating_sub(1);
            state.last_used_at = self.clock.now();
        }
    }

    fn active_request_count(&self, backend_name: &str) -> usize {
        self.states
            .lock()
            .unwrap()
            .get(backend_name)
            .map(|state| state.active_requests)
            .unwrap_or(0)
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
            max_concurrent_requests: 1,
            max_queue_depth: 1,
            request_acquire_timeout: Duration::from_millis(250),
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

    #[tokio::test]
    async fn active_request_prevents_idle_shutdown() {
        let backend = backend_config();
        let backends = HashMap::from([(backend.name.clone(), backend)]);
        let executor = Arc::new(FakeCommandExecutor::default());
        let health_checker = Arc::new(FakeHealthChecker::new(vec![true]));
        let clock = Arc::new(ManualClock::new(Duration::from_secs(0)));
        let manager =
            BackendManager::new(backends, executor.clone(), health_checker, clock.clone());

        let (_backend, lease) = manager.acquire_request("ollama").await.unwrap();

        clock.advance(Duration::from_secs(11));
        manager.sweep_idle_backends().await.unwrap();

        assert_eq!(executor.calls.lock().unwrap().len(), 0);
        drop(lease);

        clock.advance(Duration::from_secs(11));
        manager.sweep_idle_backends().await.unwrap();
        assert_eq!(
            executor.calls.lock().unwrap().clone(),
            vec![vec![
                "docker".to_owned(),
                "stop".to_owned(),
                "ollama".to_owned()
            ]]
        );
    }

    #[tokio::test]
    async fn rejects_when_backend_queue_is_full() {
        let mut backend = backend_config();
        backend.max_concurrent_requests = 1;
        backend.max_queue_depth = 0;
        let backends = HashMap::from([(backend.name.clone(), backend)]);
        let executor = Arc::new(FakeCommandExecutor::default());
        let health_checker = Arc::new(FakeHealthChecker::new(vec![true]));
        let clock = Arc::new(ManualClock::new(Duration::from_secs(0)));
        let manager = BackendManager::new(backends, executor, health_checker, clock);

        let (_backend, lease) = manager.acquire_request("ollama").await.unwrap();
        let error = match manager.acquire_request("ollama").await {
            Ok(_) => panic!("second request should be rejected when queue is full"),
            Err(error) => error,
        };

        assert!(matches!(error, AppError::TooManyRequests(_)));
        drop(lease);
    }
}
