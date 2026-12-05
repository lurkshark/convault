---
depends_on:
    - runtime
    - vault
id_prefix: APP
interface:
    - src/lib.rs
    - src/bin/context-vault.rs
    - Cargo.toml
name: app
---

# app

## Specs

### APP-001
The CLI MUST initialize explicitly and execute Python with the selected vault, actor, mode and args. A work process can capture an Observation and an independent read process can recover it. Emit one JSON envelope with vault and invocation identity, execution status, result, captured stdout and error. Failures exit nonzero with a distinguishable code. Read-mode writes, cross-vault reads and exec against an uninitialized directory fail.

## Decisions

- execute-local-program: An execution against an uninitialized directory reports `VAULT_NOT_INITIALIZED` in its JSON envelope, with a generated invocation ID and `vault_id` set to null.

- execute-local-program: Successful initialization is quiet. Initialization failures write diagnostics to stderr, and executions write one JSON envelope to stdout.

- execute-local-program: Exit status 2 identifies invalid CLI arguments or unreadable or malformed execution inputs. A guest timeout uses status 124 and `timed_out` in the envelope, while other failures use status 1.

- execute-local-program: The guest receives an empty `args` object by default. An args file must contain a JSON object and is bounded by the runtime's default memory budget. Python source is capped at 256 KiB.
