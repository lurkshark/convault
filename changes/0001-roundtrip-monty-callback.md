---
blocked: |
    impl verification failed after 2 attempts: global boundary hook: exit status 1 without a module-attributed violation
    stderr:
    rust-cargo boundaries: 'path'
module: context-vault
phase: impl
run: 20261205T191610-4c9d7469941cfef613d3f6e7
set:
    interface:
        - src/lib.rs
        - src/bin/cv.rs
---

## Motivation

Before building the vault, a caller needs to prove that the Rust host and its matching worker can execute a typed fixture program and exchange ordinary nested values.

## Interface

Expose a fixture execution entry point in the Rust library that accepts an absolute worker path, Python source, a bound string-valued args dictionary and a type-checking flag. Return a plain JSON final value or a distinguishable failure. Use the exact Monty 1.7.0 subprocess APIs and the fixture signatures and record shape from handoff/runtime. Keep the fixture state local to an invocation. A thin `cv probe /absolute/path/to/monty` runs the supplied round trip through the same library and reports its outcome. Integration evals may resolve a worker using MONTY_BINARY or the installed monty on PATH. Use an actual worker and fail clearly if it is unavailable.

## Added

### CV-001
With a matching worker, a checked program MUST be able to import ctx, use its supplied module stub, and pass the caller's bound args body to fixture_add_observation. A subsequent fixture_read_record in the same invocation returns the same plain nested record including body, integer revision, tags and source provenance. The host returns the guest's final plain value. The cv probe exits successfully on the supplied roundtrip.py fixture and reports its result.

### CV-002
The host MUST require an existing absolute worker executable whose successful version response matches monty-runtime 1.7.0. Missing, relative and incompatible worker paths fail before guest execution.

## Modified

## Removed

## Decisions

Worker validation failures return `FixtureError::Worker` with the requested path. Guest execution failures return `FixtureError::Execution`.

## Notes

- `fireweed verify roundtrip-monty-callback` passed the fail-first gate on macOS arm64 with Rust 1.98.0, nextest 0.9.150, and the configured worker reporting `monty-runtime 1.7.0`. CV-001 failed on the library and CLI placeholders. CV-002 failed because the library placeholder returned an execution failure for invalid workers. The CLI relative-path case passed because the placeholder exits unsuccessfully for every input.
- A temporary copy of the archived runtime ran the supplied round trip and both eval guest programs against the installed worker. The nested result contained the bound body, and the stub caused the unused mistyped call to fail only with checking enabled.
- Replace the library placeholder for CV-001 and CV-002 in `packages/context-vault/src/internal.rs`. Wire the CLI probe to `run_fixture` and the supplied guest script in `packages/context-vault/src/internal/probe.rs`. Both files are in the disposable zone.
- The standalone Cargo boundary hook raised `KeyError: 'path'` because Cargo 1.98.0 omits that field for registry dependencies. The boundary check passed after supplying `None` for missing `path` fields in memory.
## Provenance

- evals 2026-12-05T19:21:38.066888Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=6 failing=5 passing=1
- audit 2026-12-05T19:21:53.994771Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0

## Audit

No findings; checked CV-001, CV-002
