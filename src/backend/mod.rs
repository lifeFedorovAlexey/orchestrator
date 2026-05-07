//! Backend lifecycle management and concrete runtime adapters.

mod adapters;
mod manager;
mod ports;
mod state;

/// Concrete adapters backed by local processes, Tokio, and Reqwest.
pub use adapters::{ProcessCommandExecutor, ReqwestHealthChecker, SystemClock};
/// Coordinates backend startup, healthchecks, usage tracking, and idle stop.
pub use manager::{BackendManager, BackendRequestLease};
/// Abstract ports for command execution, health probing, and time.
pub use ports::{Clock, CommandExecutor, HealthChecker};
/// In-memory runtime state tracked for a backend instance.
pub use state::BackendRuntimeState;

/// Effective backend configuration resolved from defaults and overrides.
pub use crate::config::EffectiveBackendConfig;
