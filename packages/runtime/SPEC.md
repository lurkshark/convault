---
depends_on:
    - vault
id_prefix: RUN
interface:
    - src/lib.rs
    - Cargo.toml
name: runtime
---

# runtime

## Specs

### RUN-001
A fresh Monty session MUST support import context, injected args, and the v0.2 add_observation, read_item and get_receipt signatures in handoff/contracts/context_api.pyi. Host results must cross as plain Python values. Accept supported positional and keyword arguments and reject unknown, duplicate or missing arguments before any mutation. Source cannot supply host metadata, change vault or enlarge the caller's capabilities. Map structured vault failures to stable error codes.

### RUN-002
Each invocation MUST start with fresh Python globals. The host captures guest print output separately from the last expression and converts supported JSON values without losing types. Only explicitly supplied host operations are callable. Apply bounded memory, host calls and execution time to guest computation. Subsequent invocations can read committed data through the bound vault.

## Decisions

- run-observation-session: An explicit `MONTY_BINARY` takes precedence over `PATH`, including when the selected executable is missing or mismatched. The runtime reports `WORKER_MISSING` or `WORKER_VERSION_MISMATCH` at construction.

- run-observation-session: Rust callers pass host-selected limits for memory, host calls and guest execution time. Exhaustion reports `LIMIT_EXCEEDED` with `details.resource` set to `memory`, `host_calls` or `time`.

- run-observation-session: Guest call signature errors use `GUEST_ERROR`. Missing items and missing revisions use `NOT_FOUND` with `details.item_id` and, for a missing revision, `details.revision`; captured stdout remains available on an execution error.

- run-observation-session: Guest results without a faithful JSON representation report `RESULT_NOT_SERIALIZABLE`. Captured stdout, retained vault diagnostics and conversion of the final result share a host-side budget of `max_memory_bytes`.
