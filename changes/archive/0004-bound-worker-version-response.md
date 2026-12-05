---
bases:
    CV-002: 6e3bd892
module: context-vault
phase: applied
run: 20261205T200204-bc01cd77795126ac3efb4c98
---

## Motivation

Selecting the wrong executable for cv probe can make its entire help banner appear in a worker error. Startup needs the same bounded handling of subprocess responses as execution.

## Interface

Limit version stdout while reading it and keep stderr out of the host buffer. Preserve the exact successful version check for the supported executable, the startup timeout, the worker path in diagnostics, and subprocess cleanup on rejection. A long response must fail even if trimming would yield the expected version.

## Added

## Modified

### CV-002
The host MUST require an existing absolute worker executable whose successful version response matches monty-runtime 1.7.0. Missing, relative and incompatible worker paths fail before guest execution. An oversized version reply MUST fail with a bounded diagnostic, before starting a session.

## Removed

## Decisions

The version probe accepts at most 256 bytes of raw stdout, including whitespace.

## Notes

- `fireweed verify bound-worker-version-response` passed the fail-first gate on macOS with Rust 1.98.0, nextest 0.9.150, and Monty 1.7.0. Of 29 evals, 26 passed and three CV-002 evals failed. The CLI emitted 1,048,778 diagnostic bytes for the help banner, the oversized whitespace-padded version reached guest execution, and the worker with stdout held open exceeded the eval's three-second deadline.
- The existing startup timeout and subprocess cleanup passed on the stalled version probe. The matching worker also completed a fixture after emitting 1 MiB on stderr during version validation.
- `packages/context-vault/src/internal.rs` is implementation-writable and contains `validate_worker`, which owns the version subprocess and its failure diagnostics.
- `fireweed verify bound-worker-version-response` passed the implementation gate.
## Audit

No findings; checked CV-002
## Provenance

- evals 2026-12-05T20:05:10.166831Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=29 failing=3 passing=26
- audit 2026-12-05T20:05:28.520697Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T20:07:10.457631Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=29 failing=0 passing=29

