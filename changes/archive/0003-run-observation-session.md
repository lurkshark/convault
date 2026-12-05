---
module: runtime
phase: applied
run: 20261205T033847-579d34304d1f709d7c891923
set:
    depends_on:
        - vault
    interface:
        - src/lib.rs
        - Cargo.toml
---

## Motivation

A planner needs a fresh Python session to capture and read a Sentry event against the selected vault. The Rust host and the worker must agree on callable signatures and values before larger workflows depend on them.

## Interface

Expose Rust execution of program source and a JSON args object against a caller-bound vault, actor and mode. Execute in the tested Monty subprocess pool. Use monty-pool and monty-types 1.7.0 with the monty-runtime 1.7.0 worker. Resolve a host-configured MONTY_BINARY or search PATH before passing an absolute path to the pool. Report a missing or mismatched worker. Add the vault path dependency in this change. Bind the context module to typed vault operations. Return captured print output and the final plain JSON value or a distinguishable error.

## Added

### RUN-001
A fresh Monty session MUST support import context, injected args, and the v0.2 add_observation, read_item and get_receipt signatures in handoff/contracts/context_api.pyi. Host results must cross as plain Python values. Accept supported positional and keyword arguments and reject unknown, duplicate or missing arguments before any mutation. Source cannot supply host metadata, change vault or enlarge the caller's capabilities. Map structured vault failures to stable error codes.

### RUN-002
Each invocation MUST start with fresh Python globals. The host captures guest print output separately from the last expression and converts supported JSON values without losing types. Only explicitly supplied host operations are callable. Apply bounded memory, host calls and execution time to guest computation. Subsequent invocations can read committed data through the bound vault.

## Modified

## Removed

## Decisions

- An explicit `MONTY_BINARY` takes precedence over `PATH`, including when the selected executable is missing or mismatched. The runtime reports `WORKER_MISSING` or `WORKER_VERSION_MISMATCH` at construction.
- Rust callers pass host-selected limits for memory, host calls and guest execution time. Exhaustion reports `LIMIT_EXCEEDED` with `details.resource` set to `memory`, `host_calls` or `time`.
- Guest call signature errors use `GUEST_ERROR`. Missing items and missing revisions use `NOT_FOUND` with `details.item_id` and, for a missing revision, `details.revision`; captured stdout remains available on an execution error.
- Guest results without a faithful JSON representation report `RESULT_NOT_SERIALIZABLE`. Captured stdout, retained vault diagnostics and conversion of the final result share a host-side budget of `max_memory_bytes`.

## Notes

- `cargo test --offline -p runtime --tests --no-fail-fast` exercised the runtime evals against the stub. The final `fireweed verify run-observation-session --json` accepted four fail-first cases for RUN-001 and six for RUN-002. RUN-001 observed the missing guest execution and error mappings. RUN-002 observed the missing fresh execution, limits and worker selection. Fireweed reported a nonblocking eval-to-disposable line-ratio warning against the stub.
- The workspace Cargo boundary hook and runtime formatting check passed.
- The retained API in `packages/runtime/src/lib.rs` delegates to the disposable `packages/runtime/src/internal.rs`. Replace that stub to implement worker discovery and pool checkout, fresh execution and budgets, guest value conversion, and the bound vault calls and error translation.
- The installed worker reported `monty-runtime 1.7.0`. The standalone pool probe against that worker completed the `context` import and plain dictionary callback. The worker also enforced the finite loop's 10 ms execution budget used by the time-limit eval.
- The implementation passed all 10 runtime evals and the Cargo boundary hook against Monty 1.7.0. Additional local probes checked zero allowed vault calls, stdout retention on guest and resource errors, expansion of shared guest values, and use from a Tokio caller.
## Audit

No findings; checked RUN-001, RUN-002
## Provenance

- evals 2026-12-05T03:46:51.143661Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=10 failing=10 passing=0
- audit 2026-12-05T03:47:12.485706Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T03:54:42.62492Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=10 failing=0 passing=10

