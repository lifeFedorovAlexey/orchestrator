use std::{collections::HashMap, sync::Arc};

use tracing::{error, info};

use crate::{
    backend::BackendManager,
    config::TaskManifest,
    error::{AppError, Result},
    inference::{GenerateTaskRequest, GenerateTaskResponse, ModelClient, OllamaGenerateRequest},
};

/// Application service that resolves a task, ensures its backend is ready, and
/// forwards the request to the model client.
#[derive(Clone)]
pub struct InferenceService {
    backend_manager: Arc<BackendManager>,
    tasks: Arc<HashMap<String, TaskManifest>>,
    model_client: Arc<dyn ModelClient>,
}

impl InferenceService {
    /// Creates an inference service from a backend manager, task registry, and
    /// model client adapter.
    pub fn new(
        backend_manager: Arc<BackendManager>,
        tasks: HashMap<String, TaskManifest>,
        model_client: Arc<dyn ModelClient>,
    ) -> Self {
        Self {
            backend_manager,
            tasks: Arc::new(tasks),
            model_client,
        }
    }

    /// Executes a generation request for the named task.
    pub async fn generate(
        &self,
        task_name: &str,
        request: GenerateTaskRequest,
    ) -> Result<GenerateTaskResponse> {
        let task = self
            .tasks
            .get(task_name)
            .cloned()
            .ok_or_else(|| AppError::NotFound(format!("task `{task_name}`")))?;

        let model = request
            .model
            .or(task.default_model.clone())
            .ok_or_else(|| AppError::Config("No model specified for inference".to_owned()))?;

        info!(
            event_type = "task_event",
            task = %task.name,
            backend = %task.required_backend,
            model = %model,
            state = "started",
            "task execution started"
        );

        let (backend, _lease) = self
            .backend_manager
            .acquire_request(&task.required_backend)
            .await?;

        let response = match self
            .model_client
            .generate(
                &backend,
                OllamaGenerateRequest {
                    model: model.clone(),
                    prompt: request.prompt,
                    system: request.system,
                    stream: false,
                },
            )
            .await
        {
            Ok(response) => response,
            Err(error) => {
                error!(
                    event_type = "task_event",
                    task = %task.name,
                    backend = %backend.name,
                    model = %model,
                    state = "failed",
                    error = %error,
                    "task execution failed"
                );
                return Err(error);
            }
        };

        info!(
            event_type = "task_event",
            task = %task.name,
            backend = %backend.name,
            model = %model,
            state = "completed",
            "task execution completed"
        );

        Ok(GenerateTaskResponse {
            task: task.name,
            backend: backend.name,
            model,
            response: response.response,
        })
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
    use crate::{
        backend::{Clock, CommandExecutor, HealthChecker},
        config::EffectiveBackendConfig,
        test_support::SharedLogBuffer,
    };

    #[derive(Default)]
    struct FakeCommandExecutor;

    #[async_trait]
    impl CommandExecutor for FakeCommandExecutor {
        async fn run(&self, _: &[String]) -> Result<()> {
            Ok(())
        }
    }

    struct FakeHealthChecker;

    #[async_trait]
    impl HealthChecker for FakeHealthChecker {
        async fn is_healthy(&self, _: &EffectiveBackendConfig) -> Result<bool> {
            Ok(true)
        }
    }

    struct FixedClock;

    impl Clock for FixedClock {
        fn now(&self) -> Duration {
            Duration::from_secs(0)
        }
    }

    #[derive(Default)]
    struct FakeModelClient {
        seen_models: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl ModelClient for FakeModelClient {
        async fn generate(
            &self,
            _: &EffectiveBackendConfig,
            request: OllamaGenerateRequest,
        ) -> Result<crate::inference::OllamaGenerateResponse> {
            self.seen_models.lock().unwrap().push(request.model);
            Ok(crate::inference::OllamaGenerateResponse {
                response: "hello from ollama".to_owned(),
            })
        }
    }

    #[tokio::test]
    async fn generate_uses_default_model_from_task_manifest() {
        let backends = HashMap::from([(
            "ollama".to_owned(),
            EffectiveBackendConfig {
                name: "ollama".to_owned(),
                runtime: "docker".to_owned(),
                base_url: "http://127.0.0.1:11434".to_owned(),
                healthcheck_url: "http://127.0.0.1:11434/api/tags".to_owned(),
                start_command: vec!["docker".to_owned(), "start".to_owned(), "ollama".to_owned()],
                stop_command: vec!["docker".to_owned(), "stop".to_owned(), "ollama".to_owned()],
                startup_timeout: Duration::from_secs(1),
                idle_ttl: Duration::from_secs(10),
                healthcheck_interval: Duration::ZERO,
                max_concurrent_requests: 2,
                max_queue_depth: 8,
                request_acquire_timeout: Duration::from_secs(15),
            },
        )]);
        let backend_manager = Arc::new(BackendManager::new(
            backends,
            Arc::new(FakeCommandExecutor),
            Arc::new(FakeHealthChecker),
            Arc::new(FixedClock),
        ));
        let tasks = HashMap::from([(
            "ollama.generate".to_owned(),
            TaskManifest {
                name: "ollama.generate".to_owned(),
                route: "/api/v1/tasks/ollama/generate".to_owned(),
                required_backend: "ollama".to_owned(),
                default_model: Some("llama3.2".to_owned()),
            },
        )]);
        let model_client = Arc::new(FakeModelClient::default());
        let service = InferenceService::new(backend_manager, tasks, model_client.clone());

        let response = service
            .generate(
                "ollama.generate",
                GenerateTaskRequest {
                    model: None,
                    prompt: "Say hello".to_owned(),
                    system: None,
                },
            )
            .await
            .unwrap();

        assert_eq!(response.model, "llama3.2");
        assert_eq!(
            model_client.seen_models.lock().unwrap().clone(),
            vec!["llama3.2".to_owned()]
        );
    }

    #[tokio::test]
    async fn generate_writes_task_events() {
        let (logs, _guard) = SharedLogBuffer::capture();
        let backends = HashMap::from([(
            "ollama".to_owned(),
            EffectiveBackendConfig {
                name: "ollama".to_owned(),
                runtime: "docker".to_owned(),
                base_url: "http://127.0.0.1:11434".to_owned(),
                healthcheck_url: "http://127.0.0.1:11434/api/tags".to_owned(),
                start_command: vec!["docker".to_owned(), "start".to_owned(), "ollama".to_owned()],
                stop_command: vec!["docker".to_owned(), "stop".to_owned(), "ollama".to_owned()],
                startup_timeout: Duration::from_secs(1),
                idle_ttl: Duration::from_secs(10),
                healthcheck_interval: Duration::ZERO,
                max_concurrent_requests: 2,
                max_queue_depth: 8,
                request_acquire_timeout: Duration::from_secs(15),
            },
        )]);
        let backend_manager = Arc::new(BackendManager::new(
            backends,
            Arc::new(FakeCommandExecutor),
            Arc::new(FakeHealthChecker),
            Arc::new(FixedClock),
        ));
        let tasks = HashMap::from([(
            "ollama.generate".to_owned(),
            TaskManifest {
                name: "ollama.generate".to_owned(),
                route: "/api/v1/tasks/ollama/generate".to_owned(),
                required_backend: "ollama".to_owned(),
                default_model: Some("llama3.2".to_owned()),
            },
        )]);
        let service =
            InferenceService::new(backend_manager, tasks, Arc::new(FakeModelClient::default()));

        service
            .generate(
                "ollama.generate",
                GenerateTaskRequest {
                    model: None,
                    prompt: "Say hello".to_owned(),
                    system: None,
                },
            )
            .await
            .unwrap();

        let output = logs.contents();
        assert!(output.contains("\"event_type\":\"task_event\""));
        assert!(output.contains("task execution started"));
        assert!(output.contains("task execution completed"));
    }
}
