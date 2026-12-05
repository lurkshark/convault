---
module: context-vault
set:
  interface: [src/lib.rs, src/bin/cv.rs]
---

## Motivation

Before building the vault, a caller needs to prove that the Rust host and its matching worker can execute a typed fixture program and exchange ordinary nested values.

## Interface

Expose a fixture execution entry point in the Rust library that accepts an absolute worker path, Python source, a bound string-valued args dictionary and a type-checking flag. Return a plain JSON final value or a distinguishable failure. Use the exact Monty 1.7.0 subprocess APIs and the fixture signatures and record shape from handoff/runtime. Keep the fixture state local to an invocation. A thin `cv probe /absolute/path/to/monty` runs the supplied round trip through the same library and reports its outcome. Integration evals may resolve a worker using MONTY_BINARY or the installed monty on PATH. Use an actual worker and fail clearly if it is unavailable.

## Added

### new:typed-roundtrip
With a matching worker, a checked program MUST be able to import ctx, use its supplied module stub, and pass the caller's bound args body to fixture_add_observation. A subsequent fixture_read_record in the same invocation returns the same plain nested record including body, integer revision, tags and source provenance. The host returns the guest's final plain value. The cv probe exits successfully on the supplied roundtrip.py fixture and reports its result.

### new:worker-compatibility
The host MUST require an existing absolute worker executable whose successful version response matches monty-runtime 1.7.0. Missing, relative and incompatible worker paths fail before guest execution.

## Modified

## Removed

## Decisions
