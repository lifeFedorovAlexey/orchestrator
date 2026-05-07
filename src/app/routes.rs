use axum::{
    Json, Router,
    body::Body,
    extract::State,
    http::{HeaderMap, Request, Response},
    routing::{get, post},
};
use serde_json::json;
use tower_http::trace::TraceLayer;
use tracing::{Span, info, info_span};

use crate::{
    app::{auth::authorize, state::AppState},
    error::Result,
    inference::{GenerateTaskRequest, GenerateTaskResponse},
};

const OLLAMA_TASK_NAME: &str = "ollama.generate";

/// Builds the Axum router for health checks and Ollama generation requests.
pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(health_handler))
        .route("/api/v1/tasks/ollama/generate", post(generate_handler))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|request: &Request<Body>| {
                    info_span!(
                        "http_request",
                        event_type = "http_request",
                        method = %request.method(),
                        path = %request.uri().path()
                    )
                })
                .on_request(|_: &Request<Body>, span: &Span| {
                    info!(
                        parent: span,
                        event_type = "http_request_started",
                        "http request started"
                    );
                })
                .on_response(
                    |response: &Response<_>, latency: std::time::Duration, span: &Span| {
                        info!(
                            parent: span,
                            event_type = "http_request_completed",
                            status = response.status().as_u16(),
                            latency_ms = latency.as_millis() as u64,
                            "http request completed"
                        );
                    },
                ),
        )
        .with_state(state)
}

async fn health_handler() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok" }))
}

async fn generate_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<GenerateTaskRequest>,
) -> Result<Json<GenerateTaskResponse>> {
    authorize(&headers, state.api_key.as_deref())?;

    let response = state
        .inference_service
        .generate(OLLAMA_TASK_NAME, request)
        .await?;

    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, sync::Arc, time::Duration};

    use async_trait::async_trait;
    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode},
    };
    use tower::ServiceExt;

    use super::*;
    use crate::{
        backend::{BackendManager, Clock, CommandExecutor, EffectiveBackendConfig, HealthChecker},
        config::TaskManifest,
        inference::{InferenceService, ModelClient, OllamaGenerateRequest, OllamaGenerateResponse},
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

    struct FakeModelClient;

    #[async_trait]
    impl ModelClient for FakeModelClient {
        async fn generate(
            &self,
            _: &EffectiveBackendConfig,
            request: OllamaGenerateRequest,
        ) -> Result<OllamaGenerateResponse> {
            Ok(OllamaGenerateResponse {
                response: format!("echo: {}", request.prompt),
            })
        }
    }

    fn build_test_app(api_key: Option<String>) -> Router {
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
        let tasks = HashMap::from([(
            "ollama.generate".to_owned(),
            TaskManifest {
                name: "ollama.generate".to_owned(),
                route: "/api/v1/tasks/ollama/generate".to_owned(),
                required_backend: "ollama".to_owned(),
                default_model: Some("llama3.2".to_owned()),
            },
        )]);
        let backend_manager = Arc::new(BackendManager::new(
            backends,
            Arc::new(FakeCommandExecutor),
            Arc::new(FakeHealthChecker),
            Arc::new(FixedClock),
        ));
        let inference = Arc::new(InferenceService::new(
            backend_manager,
            tasks,
            Arc::new(FakeModelClient),
        ));

        build_router(AppState::new(inference, api_key))
    }

    #[tokio::test]
    async fn generate_route_requires_api_key_when_configured() {
        let app = build_test_app(Some("secret".to_owned()));
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/tasks/ollama/generate")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"prompt":"hello","model":"llama3.2","system":null}"#,
            ))
            .unwrap();

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn generate_route_returns_model_response() {
        let app = build_test_app(None);
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/tasks/ollama/generate")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"prompt":"hello","model":"llama3.2","system":null}"#,
            ))
            .unwrap();

        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), 1024 * 64).await.unwrap();
        let payload: GenerateTaskResponse = serde_json::from_slice(&body).unwrap();

        assert_eq!(payload.task, "ollama.generate");
        assert_eq!(payload.backend, "ollama");
        assert_eq!(payload.response, "echo: hello");
    }

    #[tokio::test]
    async fn blank_api_key_is_treated_as_disabled() {
        let app = build_test_app(Some(String::new()));
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/tasks/ollama/generate")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"prompt":"hello","model":"llama3.2","system":null}"#,
            ))
            .unwrap();

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn unauthorized_request_writes_security_audit_log() {
        let (logs, _guard) = SharedLogBuffer::capture();
        let app = build_test_app(Some("secret".to_owned()));
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/tasks/ollama/generate")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"prompt":"hello","model":"llama3.2","system":null}"#,
            ))
            .unwrap();

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let output = logs.contents();
        assert!(output.contains("security_audit_event"));
        assert!(output.contains("missing_or_invalid_api_key"));
    }
}
