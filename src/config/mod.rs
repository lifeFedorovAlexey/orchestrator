//! Configuration types and TOML loaders used during orchestrator bootstrap.

mod app_config;
mod backend_config;
mod loaders;
mod task_config;

/// Top-level orchestrator configuration and shared runtime defaults.
pub use app_config::{AppConfig, RuntimeConfig, SecurityConfig, ServerConfig};
/// Backend descriptor types and effective merged runtime configuration.
pub use backend_config::{
    BackendCommands, BackendDescriptor, BackendLifecycleOverrides, BackendServiceDescriptor,
    EffectiveBackendConfig,
};
/// Loaders for backend descriptors and task manifests.
pub use loaders::{load_backends, load_tasks};
/// Task manifest describing route identity and backend requirement.
pub use task_config::TaskManifest;
