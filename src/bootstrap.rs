//! Process bootstrap and runtime wiring for the orchestrator binary.

use std::{fs, sync::Arc, time::Duration};

use tokio::{net::TcpListener, time::interval};
use tracing::{error, info};
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

use crate::{
    app::{AppState, build_router},
    backend::{BackendManager, ProcessCommandExecutor, ReqwestHealthChecker, SystemClock},
    config::{AppConfig, load_backends, load_tasks},
    error::Result,
    inference::{InferenceService, ReqwestOllamaClient},
};

/// Boots the orchestrator process and serves the HTTP API.
pub async fn run() -> Result<()> {
    let _log_guard = init_tracing()?;

    let config = AppConfig::load_from("config/orchestrator.toml")?;
    let backends = load_backends("backends", &config)?;
    let tasks = load_tasks("tasks")?;

    let http_client = reqwest::Client::new();
    let backend_manager = Arc::new(BackendManager::new(
        backends,
        Arc::new(ProcessCommandExecutor),
        Arc::new(ReqwestHealthChecker::new(http_client.clone())),
        Arc::new(SystemClock),
    ));
    let inference_service = Arc::new(InferenceService::new(
        backend_manager.clone(),
        tasks,
        Arc::new(ReqwestOllamaClient::new(http_client)),
    ));

    spawn_idle_sweeper(
        backend_manager,
        Duration::from_secs(config.runtime.backend_idle_check_interval_sec),
    );

    let app = build_router(AppState::new(inference_service, config.security.api_key));
    let listener = TcpListener::bind(&config.server.bind_addr).await?;

    info!(
        event_type = "service_event",
        bind_addr = %config.server.bind_addr,
        "listening on {}",
        config.server.bind_addr
    );
    axum::serve(listener, app).await?;

    Ok(())
}

fn spawn_idle_sweeper(backend_manager: Arc<BackendManager>, sweep_interval: Duration) {
    tokio::spawn(async move {
        let mut ticker = interval(sweep_interval);
        loop {
            ticker.tick().await;
            if let Err(error) = backend_manager.sweep_idle_backends().await {
                error!(%error, "idle backend sweep failed");
            }
        }
    });
}

fn init_tracing() -> Result<tracing_appender::non_blocking::WorkerGuard> {
    fs::create_dir_all("logs")?;

    let file_appender = tracing_appender::rolling::never("logs", "orchestrator.log");
    let (file_writer, guard) = tracing_appender::non_blocking(file_appender);

    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with(tracing_subscriber::fmt::layer().with_target(true).compact())
        .with(
            tracing_subscriber::fmt::layer()
                .json()
                .with_writer(file_writer),
        )
        .init();

    Ok(guard)
}
