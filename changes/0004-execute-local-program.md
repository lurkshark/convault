---
module: app
set:
  depends_on: [runtime, vault]
  interface: [src/lib.rs, src/bin/context-vault.rs, Cargo.toml]
---

## Motivation

A user needs to initialize a local vault, execute guest source, and retrieve its first Observation in a separate process. This proves storage and Monty work together through the real CLI.

## Interface

Add the context-vault binary. The thin entry point delegates to the app library. Support init DIRECTORY and --vault DIRECTORY --actor LABEL --mode read|work|policy exec with --file FILE (including - for stdin) or -c SOURCE and optional --args-file FILE. Follow handoff/docs/02-architecture-and-api.md. Add vault and runtime path dependencies in this change. Select the vault only in the host.

## Added

### new:process-work-loop
The CLI MUST initialize explicitly and execute Python with the selected vault, actor, mode and args. A work process can capture an Observation and an independent read process can recover it. Emit one JSON envelope with vault and invocation identity, execution status, result, captured stdout and error. Failures exit nonzero with a distinguishable code. Read-mode writes, cross-vault reads and exec against an uninitialized directory fail.

## Modified

## Removed

## Decisions
