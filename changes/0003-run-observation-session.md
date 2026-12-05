---
module: runtime
set:
  depends_on: [vault]
  interface: [src/lib.rs, Cargo.toml]
---

## Motivation

A planner needs a fresh Python session to capture and read a Sentry event against the selected vault. The Rust host and the worker must agree on callable signatures and values before larger workflows depend on them.

## Interface

Expose Rust execution of program source and a JSON args object against a caller-bound vault, actor and mode. Execute in the tested Monty subprocess pool. Use monty-pool and monty-types 1.7.0 with the monty-runtime 1.7.0 worker. Resolve a host-configured MONTY_BINARY or search PATH before passing an absolute path to the pool. Report a missing or mismatched worker. Add the vault path dependency in this change. Bind the context module to typed vault operations. Return captured print output and the final plain JSON value or a distinguishable error.

## Added

### new:observation-session
A fresh Monty session MUST support import context, injected args, and the v0.2 add_observation, read_item and get_receipt signatures in handoff/contracts/context_api.pyi. Host results must cross as plain Python values. Accept supported positional and keyword arguments and reject unknown, duplicate or missing arguments before any mutation. Source cannot supply host metadata, change vault or enlarge the caller's capabilities. Map structured vault failures to stable error codes.

### new:isolated-execution
Each invocation MUST start with fresh Python globals. The host captures guest print output separately from the last expression and converts supported JSON values without losing types. Only explicitly supplied host operations are callable. Apply bounded memory, host calls and execution time to guest computation. Subsequent invocations can read committed data through the bound vault.

## Modified

## Removed

## Decisions
