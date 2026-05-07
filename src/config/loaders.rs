use std::{collections::HashMap, fs, path::Path};

use crate::{
    config::{AppConfig, BackendDescriptor, EffectiveBackendConfig, TaskManifest},
    error::{AppError, Result},
};

/// Loads all backend descriptor files from the given directory.
pub fn load_backends(
    dir: impl AsRef<Path>,
    config: &AppConfig,
) -> Result<HashMap<String, EffectiveBackendConfig>> {
    let mut backends = HashMap::new();

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }

        let contents = fs::read_to_string(entry.path())?;
        let descriptor: BackendDescriptor = toml::from_str(&contents)?;
        let backend = EffectiveBackendConfig::from_descriptor(config, descriptor);
        backends.insert(backend.name.clone(), backend);
    }

    if backends.is_empty() {
        return Err(AppError::Config("No backend descriptors found".to_owned()));
    }

    Ok(backends)
}

/// Loads all task manifests from the given tasks directory.
pub fn load_tasks(dir: impl AsRef<Path>) -> Result<HashMap<String, TaskManifest>> {
    let mut tasks = HashMap::new();

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }

        let manifest_path = entry.path().join("task.toml");
        if !manifest_path.exists() {
            continue;
        }

        let contents = fs::read_to_string(manifest_path)?;
        let manifest: TaskManifest = toml::from_str(&contents)?;
        tasks.insert(manifest.name.clone(), manifest);
    }

    if tasks.is_empty() {
        return Err(AppError::Config("No task manifests found".to_owned()));
    }

    Ok(tasks)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crate::config::{
        AppConfig, BackendCommands, BackendDescriptor, BackendLifecycleOverrides,
        BackendServiceDescriptor, RuntimeConfig, SecurityConfig, ServerConfig,
    };

    use super::*;

    #[test]
    fn backend_overrides_idle_ttl_but_inherits_global_startup_timeout() {
        let config = AppConfig {
            server: ServerConfig {
                bind_addr: "127.0.0.1:8080".to_owned(),
            },
            runtime: RuntimeConfig {
                default_backend_startup_timeout_sec: 45,
                default_backend_idle_ttl_sec: 600,
                backend_idle_check_interval_sec: 30,
                backend_healthcheck_interval_ms: 200,
                default_backend_max_concurrent_requests: 2,
                default_backend_max_queue_depth: 8,
                backend_request_acquire_timeout_ms: 5000,
            },
            security: SecurityConfig::default(),
        };

        let descriptor = BackendDescriptor {
            name: "ollama".to_owned(),
            runtime: "docker".to_owned(),
            service: BackendServiceDescriptor {
                base_url: "http://127.0.0.1:11434".to_owned(),
                healthcheck_url: "http://127.0.0.1:11434/api/tags".to_owned(),
            },
            commands: BackendCommands {
                start: vec!["docker".to_owned(), "start".to_owned(), "ollama".to_owned()],
                stop: vec!["docker".to_owned(), "stop".to_owned(), "ollama".to_owned()],
            },
            lifecycle: BackendLifecycleOverrides {
                startup_timeout_sec: None,
                idle_ttl_sec: Some(120),
                healthcheck_interval_ms: None,
                max_concurrent_requests: Some(4),
                max_queue_depth: None,
                request_acquire_timeout_ms: None,
            },
        };

        let backend = EffectiveBackendConfig::from_descriptor(&config, descriptor);

        assert_eq!(backend.startup_timeout, Duration::from_secs(45));
        assert_eq!(backend.idle_ttl, Duration::from_secs(120));
        assert_eq!(backend.healthcheck_interval, Duration::from_millis(200));
        assert_eq!(backend.max_concurrent_requests, 4);
        assert_eq!(backend.max_queue_depth, 8);
        assert_eq!(backend.request_acquire_timeout, Duration::from_millis(5000));
    }
}
