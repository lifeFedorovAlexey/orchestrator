# Orchestrator Architecture

## Purpose

The project should act as a central orchestrator between external devices and a growing set of automated tasks. It is not just a task runner. It is responsible for:

1. accepting commands from different entrypoints;
2. validating and routing requests into standardized tasks;
3. activating the required backend fragment only when needed;
4. stopping unused components to preserve resources;
5. enforcing protection rules;
6. collecting operational and audit logs.

The main design goal is to support many tasks without turning the repository into a pile of unrelated scripts.

## Scope Boundary

This repository is the orchestration backend and control plane.

It is responsible for:

- receiving requests from clients and device adapters;
- routing those requests into tasks;
- starting and stopping required backend units;
- enforcing security, policy, and audit rules;
- returning structured results and live status updates.

It is not responsible for UI rendering.

Out of scope for this repository:

- Android interface code;
- VR interface code;
- frontend presentation logic;
- client-side interaction design.

Those clients should treat this project as a secure backend that exposes task execution and information services.

## Core Principles

- Thin entrypoints, strong core.
- Every task follows one contract.
- Every backend process follows one lifecycle model.
- Security is built into execution, not added later.
- Resource usage is explicit and policy-driven.
- Logs and task history are first-class outputs.
- Every feature is developed through TDD: first a test, then the implementation.

## Engineering Rule: TDD Only

TDD is mandatory for this repository.

Required workflow for every feature, bugfix, and behavioral change:

1. write a failing test first;
2. confirm the test expresses the expected behavior;
3. implement the minimal code needed to make the test pass;
4. refactor only after the test is green.

Project rule:

- No feature implementation without a test written first.
- No direct "code first, test later" workflow.
- If a change cannot be tested yet, the first task is to improve the test surface, then implement the feature.

## High-Level Model

Split the system into two planes.

### Control Plane

Responsible for decisions:

- accepts commands from CLI, webhook, bot, API, scheduler, or device adapter;
- authenticates the caller;
- validates payloads;
- resolves which task must run;
- checks permissions and resource policy;
- decides which process or backend needs to be started;
- tracks state and writes audit events.

### Execution Plane

Responsible for actual work:

- runs tasks;
- talks to devices and external services;
- starts and stops backend components;
- streams logs and status;
- reports heartbeats and final result back to the control plane.

This split matters because later we may want a lightweight controller and separate workers or service wrappers.

## Deployment Intent

The architecture should support three deployment modes without changing the core model.

### Mode 1: Local Node

First target.

- Runs on this PC.
- Owns local devices, local backends, and local automation.
- Best mode for initial development and hardware integration.

### Mode 2: Secure Remote Access

Second target.

- The orchestrator still runs on this PC.
- Remote clients connect over the internet.
- Only authenticated and authorized requests may enter.
- No raw shell or arbitrary process execution is exposed remotely.

### Mode 3: Hosted Node

Future target.

- The same orchestrator core can run on a VPS or other hosting.
- Hosted mode is mainly for internet-facing tasks, information retrieval, and service aggregation.
- Tasks that require local hardware stay marked as `local-only` and remain bound to the machine that owns the device.

This means deployment location is configuration, not a rewrite of the architecture.

## Suggested Domain Objects

### Entrypoint

A small adapter that converts an external request into the internal command format.

Examples:

- CLI command
- Telegram bot handler
- HTTP endpoint
- scheduled trigger
- hardware/device bridge

Entrypoints should not contain task logic.

### Task

A standardized unit of work.

Suggested task fields:

```toml
id = "task-uuid"
kind = "camera.capture"
requested_by = "telegram:user:123"
priority = "normal"
timeout_sec = 120
payload_ref = "inline-or-storage-ref"
policy = "default"
correlation_id = "request-uuid"
```

Suggested result fields:

```toml
status = "completed"
started_at = "2026-05-08T10:00:00Z"
finished_at = "2026-05-08T10:00:04Z"
exit_code = 0
error_code = ""
message = "Task completed successfully"
artifacts_ref = "optional-storage-ref"
logs_ref = "optional-log-ref"
```

Task states:

- `queued`
- `validating`
- `preparing`
- `starting_backend`
- `running`
- `stopping_backend`
- `completed`
- `failed`
- `cancelled`

### Backend Unit

A managed runtime dependency that can be activated on demand.

Examples:

- Docker container
- local daemon
- Python service
- model server
- browser automation worker
- hardware bridge process

Backend unit states:

- `stopped`
- `starting`
- `ready`
- `busy`
- `stopping`
- `failed`

The orchestrator owns this lifecycle.

### State Transition Rules For V0

Allowed task transitions:

- `queued -> validating`
- `validating -> preparing`
- `validating -> failed`
- `preparing -> starting_backend`
- `preparing -> running`
- `preparing -> failed`
- `starting_backend -> running`
- `starting_backend -> failed`
- `running -> stopping_backend`
- `running -> completed`
- `running -> failed`
- `running -> cancelled`
- `stopping_backend -> completed`
- `stopping_backend -> failed`

Rules:

- `completed`, `failed`, and `cancelled` are terminal states.
- A task may skip `starting_backend` if no backend unit is required.
- A task may skip `stopping_backend` if nothing was started or if the backend remains warm by policy.
- Timeout is represented as `failed` with `error_code = "timeout"`.
- Authorization rejection is represented as `failed` before execution begins.

### Policy

A set of rules checked before execution.

Examples:

- who can run the task;
- what device can be touched;
- whether the task may start Docker;
- maximum RAM or CPU budget;
- allowed execution window;
- retry limit;
- cooldown after failure.

## Resource-Aware Lifecycle

This is one of the most important responsibilities of the orchestrator.

### Required behavior

- A task declares what backend unit it needs.
- The orchestrator checks whether that backend is already available.
- If not available, the orchestrator starts it.
- The task waits until the backend becomes healthy.
- After the task completes, the orchestrator decides whether to keep the backend warm for a short TTL or stop it immediately.
- When resources are tight, low-priority warm backends are stopped first.
- A backend must not be stopped while it has active or queued in-flight requests.
- Backend execution must be protected by bounded concurrency and bounded queue limits.

### Recommended policy model

Each backend unit should declare:

```toml
name = "vision-worker"
runtime = "docker"
start_command = "docker compose up -d vision-worker"
stop_command = "docker compose stop vision-worker"
healthcheck = "http://127.0.0.1:8091/health"
startup_timeout_sec = 90
shutdown_timeout_sec = 20
warm_ttl_sec = 300
cpu_class = "medium"
memory_mb = 1024
exclusive = false
```

This allows the orchestrator to treat "docker up/down" as only one strategy among several. It should manage processes through a generic lifecycle interface, not hardcode Docker into the architecture.

### Configuration Ownership

Configuration should be split by responsibility.

- Global runtime defaults belong in the orchestrator config.
- Backend-specific lifecycle and command details belong in backend descriptors.
- Task manifests declare which backend they require, but do not own backend lifecycle policy.

Recommended ownership:

- global defaults:
  - default backend startup timeout;
  - default idle timeout;
  - sweep interval;
  - server bind settings;
  - shared security settings.
- backend descriptor overrides:
  - healthcheck target;
  - start/stop commands;
  - backend-specific startup timeout;
  - backend-specific idle timeout;
  - backend-specific healthcheck interval.
- task manifest:
  - task identity;
  - route or command identity;
  - required backend;
  - task-level defaults such as model name.

Rule:

- Idle shutdown is a backend lifecycle concern, not a task concern.
- Tasks may select a backend, but they should not redefine core lifecycle semantics for that backend.

### Capacity And Backpressure Policy

Every backend must have explicit admission control.

Recommended runtime controls:

- `max_concurrent_requests`
- `max_queue_depth`
- `request_acquire_timeout_ms`

Required behavior:

- Requests may execute in parallel only up to `max_concurrent_requests`.
- Additional requests may wait only within a bounded queue of size `max_queue_depth`.
- If the queue is full, the orchestrator rejects the request immediately.
- If a queued request waits longer than `request_acquire_timeout_ms`, the orchestrator rejects it.
- Idle shutdown may happen only when `active_requests == 0`.

This prevents one hot backend from degrading the whole node under burst traffic or accidental DDoS.

## Standard Task Contract

Every new task should be pluggable through one short manifest and one handler.

Suggested task manifest:

```toml
name = "camera.capture"
version = "0.1.0"
description = "Capture a frame from the front camera"
owner = "local"
entry_handler = "camera::capture::run"
required_capabilities = ["device:camera", "storage:write"]
required_backend = "vision-worker"
default_timeout_sec = 60
max_retries = 1
idempotency = "best-effort"
```

Suggested handler interface:

```text
run(task_context, payload) -> task_result
```

The handler should not decide:

- who is allowed to run it;
- how logs are formatted;
- how secrets are loaded;
- how a backend is started;
- where audit events are written.

Those concerns belong to the orchestrator core.

## Monorepo Task Packaging

Each task should live in its own folder inside the monorepo.

Recommended shape:

```text
tasks/
  camera-capture/
    task.toml
    README.md
    src/
    tests/
  web-search/
    task.toml
    README.md
    src/
    tests/
```

Rules:

- One task folder = one clear responsibility.
- Every task folder must contain its own manifest.
- Every task folder must contain tests.
- Shared orchestration logic must not be copied into task folders.
- Task folders may wrap external scripts or services, but they still must conform to the orchestrator contract.

This keeps the monorepo organized while allowing many independent task implementations.

## Client Access Model

The main clients are expected to be:

- Android applications;
- VR/headset applications;
- other remote device adapters.

For V0, clients should talk to the orchestrator through:

1. HTTPS API for request/response operations;
2. optional streaming channel later for progress updates.

V0 recommendation:

- Start with CLI locally.
- Design the internal request model so it can later be exposed through HTTP without changing task handlers.
- Treat all clients as external callers, even when they are built by us.

This avoids coupling task execution to any specific interface technology.

## Short Instruction Format For Connected Processes

To keep integrations uniform, every подключаемый process should provide one short descriptor.

Suggested descriptor sections:

1. `identity`
2. `runtime`
3. `start/stop`
4. `healthcheck`
5. `resource_needs`
6. `capabilities`
7. `security_rules`
8. `log_source`
9. `failure_behavior`

Minimal example:

```toml
[identity]
name = "vision-worker"
version = "0.1.0"

[runtime]
kind = "docker"

[commands]
start = "docker compose up -d vision-worker"
stop = "docker compose stop vision-worker"

[healthcheck]
kind = "http"
target = "http://127.0.0.1:8091/health"

[resource_needs]
memory_mb = 1024
cpu_class = "medium"

[capabilities]
provides = ["image-analysis", "camera-processing"]

[security_rules]
network = "restricted"
filesystem = "workspace-only"

[log_source]
kind = "stdout"

[failure_behavior]
restart_policy = "on-demand-only"
```

This keeps the onboarding of a new backend short, inspectable, and machine-readable.

## Security Responsibilities

Security should be a built-in subsystem.

### Minimum layers

- Authentication: identify device, user, service, or entrypoint.
- Authorization: map identities to task and capability permissions.
- Capability checks: verify device and backend access before execution.
- Secret isolation: tasks receive only the secrets they need.
- Input validation: strongly typed payloads with allowlists where possible.
- Sandbox controls: restrict filesystem, network, process spawning, and shell access.
- Rate limits and quotas: prevent abuse and accidental overload.
- Audit log: record who requested what, when, and with what result.

### V0 Security Decisions

For the first production-capable version, apply these constraints:

- Remote access is disabled by default.
- When remote access is enabled, it must be served only over HTTPS.
- Every remote caller must have an explicit identity.
- Every identity must map to an allowlist of tasks and capabilities.
- Backend descriptors must be allowlisted and loaded from repository-controlled files only.
- Task payloads must be validated against declared schemas before execution.
- Raw shell execution is forbidden unless the task has an explicit shell capability and policy approval.
- Local-device tasks can be marked `local-only` and must never run on hosted nodes that do not own the device.

Authentication options for later phases may include:

- API keys for trusted private clients;
- device tokens;
- signed service credentials.

For V0, the simplest safe path is:

- local CLI first;
- then HTTPS API with API key authentication;
- then per-client authorization rules.

## Failure Policy For V0

Backend startup and task execution need simple deterministic behavior.

V0 rules:

- Backend healthcheck is required before task execution if a backend is declared.
- Default backend startup attempt count: `1`.
- Default task retry count: `0`, unless the task manifest overrides it.
- If backend startup fails, the task ends as `failed`.
- If the task fails after backend startup, the orchestrator still runs backend shutdown policy.
- If shutdown fails, that failure is logged separately and must not erase the original task result.
- Warm backends may remain alive only when explicitly allowed by descriptor policy.

This keeps failure behavior predictable and easier to audit.

### Strong recommendation

Do not let arbitrary tasks run raw shell by default. Shell execution should be an explicit capability with extra policy checks and audit logging.

## Logging And Observability

Logging is not just for debugging. It is part of orchestration.

The system should write at least four event types:

1. `task_events`
2. `backend_lifecycle_events`
3. `security_audit_events`
4. `device_events`

Suggested required fields on every log record:

```text
timestamp
level
event_type
task_id
correlation_id
entrypoint
actor
target
backend_unit
message
structured_data
```

Recommended outputs:

- local JSON logs for machine parsing;
- human-readable console logs for development;
- optional persistent event store later.

## State And Persistence For V0

To avoid premature complexity, the first implementation should use:

- task manifests from repository files;
- backend descriptors from repository files;
- policy files from repository files;
- runtime state in memory;
- append-only JSON log files for history and audit.

V0 does not require a database.

A database can be added later when we need:

- durable queueing;
- cross-process coordination;
- historical query APIs;
- hosted multi-node execution.

## Suggested Repository Shape

This structure works well if we choose Rust:

```text
orchestrator/
  apps/
    cli/
    api/
    device-bridge/
  crates/
    orchestrator-core/
    orchestrator-policy/
    orchestrator-runtime/
    orchestrator-logging/
    orchestrator-registry/
    task-sdk/
  tasks/
    camera-capture/
    backup-sync/
    browser-automation/
  backends/
    vision-worker.toml
    browser-worker.toml
  policies/
    roles.toml
    quotas.toml
  docs/
```

Add this for externally accessible services:

```text
apps/
  cli/
  api/
  device-bridge/
tasks/
  ...
backends/
  ...
policies/
  ...
logs/
```

If we want a simpler start, use one binary crate and split into modules first. We can extract crates later after the boundaries stabilize.

## Is Rust Appropriate?

Short answer: yes, likely.

### Why Rust fits this project

- Strong type safety for task contracts, policies, and lifecycle states.
- Good performance under limited resources.
- Predictable memory behavior compared to heavyweight managed runtimes.
- Good choice for long-lived daemons, concurrency, and service orchestration.
- Easy to model state machines such as backend lifecycle and task status.
- Safer foundation for a system that touches devices, processes, and security boundaries.

### Risks and tradeoffs

- Slower initial development than Python or Node for quick experiments.
- Integrating many existing automation scripts may still require wrappers.
- Team velocity may suffer if Rust tooling or async patterns are unfamiliar.

### Practical recommendation

Use Rust for the orchestrator core, policy engine, lifecycle manager, and logging pipeline.

Allow tasks or backend units to be implemented in other languages when that is pragmatic. The orchestrator should treat them as managed external processes or services with a standard descriptor.

That gives us:

- a reliable core in Rust;
- flexible task implementations in Python, Node, shell, or Docker when useful;
- a clean migration path from prototypes to hardened services.

## Suggested First Implementation Scope

Do not start with everything. Start with a thin but correct vertical slice:

1. one CLI entrypoint;
2. one task registry;
3. one backend registry;
4. one lifecycle manager that can start and stop one backend unit;
5. one policy check;
6. one structured logger;
7. one demo task that requires a backend unit.

Example demo flow:

`CLI -> validate -> resolve task -> start backend -> wait health -> run task -> stop backend -> write audit result`

## First Vertical Slice Decision

Based on the current project goals, the first point should be:

- local CLI entrypoint;
- one demo task in `tasks/`;
- one backend descriptor in `backends/`;
- one simple allowlist policy;
- structured logging to local files;
- internal request model designed to be reused later by HTTPS API.

Recommended demo scenario:

`local client request -> policy check -> backend warmup -> task run -> structured result -> audit log`

This gives us the smallest slice that still matches the long-term architecture for Android, VR, local devices, and future hosted deployment.

## Recommended Decision

Build the first version as a Rust orchestrator core with pluggable external tasks and managed backend descriptors.

That gives the project a stable center without forcing every automation into Rust on day one.
