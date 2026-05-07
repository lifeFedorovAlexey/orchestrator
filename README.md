# orchestrator

Resource-aware orchestrator for external devices, automated tasks, and on-demand backend processes.

This repository is intended to become a control layer that:

- accepts commands from small entrypoints and external devices;
- routes them into standardized tasks;
- starts and stops required backend components on demand;
- enforces security policies and access rules;
- records execution, audit, and operational logs in a uniform way.

Current status: first vertical slice implemented.

Included right now:

- Rust HTTP API entrypoint for model-backed tasks;
- backend lifecycle manager with healthcheck and idle shutdown;
- Ollama task manifest and backend descriptor;
- structured JSON logging for HTTP, task, backend, and security events;
- architecture notes in `docs/architecture.md`.

See [docs/architecture.md](docs/architecture.md) for the first project blueprint.
