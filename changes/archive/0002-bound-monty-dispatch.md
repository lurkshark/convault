---
module: context-vault
phase: applied
run: 20261205T192854-982842098890cf5a89e97170
---

## Motivation

A caller needs to tell why a program failed and to bound the work that guest values can demand of its host.

## Interface

Extend the fixture execution interface with finite limits and failure categories. Use the handoff runtime limits as a starting point. Check source and args before starting a turn. Bound value conversion depth and bytes, callback count, captured or discarded print bytes, and the final result. Apply finite worker memory, execution, suspension, checkout, decode and protocol-turn limits. Keep host OS access denied by default.

## Added

### CV-003
A mistyped fixture_add_observation(17) MUST produce a typing failure before any fixture callback runs when checking is enabled. With checking disabled the same call MUST reach host validation and fail with a type error before creating a record. A request for an unknown callback and an attempt to read a host file MUST both fail without performing the requested operation.

### CV-004
The host MUST produce a bounded failure for excessive source, bound input bytes, result size or nesting, printed output, fixture call count and guest computation. A program within the limits can still complete and return its ordinary result.

## Modified

## Removed

## Decisions

`run_fixture` uses finite defaults, and `run_fixture_with_limits` accepts explicit host budgets. Source and bound argument limits count UTF-8 bytes, result size counts compact JSON bytes, and depth starts at zero at the result root.

Output counts all UTF-8 print bytes across the invocation, including line endings. The fixture call limit counts callback attempts and excludes module and stub imports.

`FixtureError::kind` exposes typed categories for worker selection, typing, callback validation, unknown callbacks, denied host access, budget failures, and other execution failures. An uncaught host callback type error has a distinct category from a guest-raised `TypeError`.

## Notes

- `fireweed verify bound-monty-dispatch` passed the fail-first gate using Rust 1.98.0, nextest 0.9.150, and Monty 1.7.0. Of 21 evals, 9 passed and 12 failed. CV-003 had four failures for missing categories. CV-004 had eight failures for missing preflight checks, unenforced host budgets, or missing computation-limit classification.
- All six CV-001 and CV-002 evals passed. The new evals also confirmed that an unchecked invalid callback leaves the record absent in the same invocation and that a program at the proposed host limits returns its ordinary JSON result.
- The disposable `packages/context-vault/src/internal/limits.rs` stub exposes the baseline through the retained API. The implementation phase can replace it and update the preflight, dispatch, and conversion paths in `packages/context-vault/src/internal.rs`.
## Audit

No findings; checked CV-003, CV-004
## Provenance

- evals 2026-12-05T19:33:42.585695Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=21 failing=12 passing=9
- audit 2026-12-05T19:33:59.427302Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T19:41:37.756214Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=21 failing=0 passing=21

