#![warn(missing_docs)]

//! Orchestrator core for routing requests, managing backends, and executing
//! model-backed tasks.

/// HTTP entrypoint layer: auth, route wiring, and shared request state.
pub mod app;
/// Backend lifecycle management and runtime adapters.
pub mod backend;
/// Process bootstrap and runtime wiring for the binary entrypoint.
pub mod bootstrap;
/// Configuration types and TOML loaders.
pub mod config;
/// Shared application error and result types.
pub mod error;
/// Inference request types, ports, and use-case services.
pub mod inference;

#[cfg(test)]
mod test_support;
