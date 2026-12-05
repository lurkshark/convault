---
module: app
phase: impl
run: 20261205T035443-31a2efbc679053e1c06b35d8
set:
    depends_on:
        - runtime
        - vault
    interface:
        - src/lib.rs
        - src/bin/context-vault.rs
        - Cargo.toml
---

## Motivation

A user needs to initialize a local vault, execute guest source, and retrieve its first Observation in a separate process. This proves storage and Monty work together through the real CLI.

## Interface

Add the context-vault binary. The thin entry point delegates to the app library. Support init DIRECTORY and --vault DIRECTORY --actor LABEL --mode read|work|policy exec with --file FILE (including - for stdin) or -c SOURCE and optional --args-file FILE. Follow handoff/docs/02-architecture-and-api.md. Add vault and runtime path dependencies in this change. Select the vault only in the host.

## Added

### APP-001
The CLI MUST initialize explicitly and execute Python with the selected vault, actor, mode and args. A work process can capture an Observation and an independent read process can recover it. Emit one JSON envelope with vault and invocation identity, execution status, result, captured stdout and error. Failures exit nonzero with a distinguishable code. Read-mode writes, cross-vault reads and exec against an uninitialized directory fail.

## Modified

## Removed

## Decisions

- An execution against an uninitialized directory reports `VAULT_NOT_INITIALIZED` in its JSON envelope, with a generated invocation ID and `vault_id` set to null.

## Notes

- `cargo test --offline --package app --tests --no-fail-fast` compiled and ran the four APP-001 process evals against the CLI stub. Initialization and policy execution exited with the stub failure, and the read-mode and uninitialized-vault executions produced no JSON envelope.
- `fireweed verify execute-local-program --json` accepted all four fail-first cases and reported the nonblocking eval-to-disposable line-ratio warning. The Cargo boundary hook, app formatting check, and all 23 vault and runtime dependency evals passed.
- Replace `packages/app/src/internal.rs` to implement argument and input handling, explicit vault initialization and selection, actor and mode binding, runtime execution, JSON envelopes, and exit status. The retained binary and library already delegate to it.
## Audit

No findings; checked APP-001
## Provenance

- evals 2026-12-05T03:58:07.83449Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=4 failing=4 passing=0
- audit 2026-12-05T03:58:28.338657Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0

