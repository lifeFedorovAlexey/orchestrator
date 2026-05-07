//! HTTP entrypoint layer for the orchestrator.

mod auth;
mod routes;
mod state;

/// Builds the API router for the orchestrator process.
pub use routes::build_router;
/// Shared application state injected into HTTP handlers.
pub use state::AppState;
