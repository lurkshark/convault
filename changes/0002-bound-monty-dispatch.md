---
module: context-vault
---

## Motivation

A caller needs to tell why a program failed and to bound the work that guest values can demand of its host.

## Interface

Extend the fixture execution interface with finite limits and failure categories. Use the handoff runtime limits as a starting point. Check source and args before starting a turn. Bound value conversion depth and bytes, callback count, captured or discarded print bytes, and the final result. Apply finite worker memory, execution, suspension, checkout, decode and protocol-turn limits. Keep host OS access denied by default.

## Added

### new:checked-dispatch
A mistyped fixture_add_observation(17) MUST produce a typing failure before any fixture callback runs when checking is enabled. With checking disabled the same call MUST reach host validation and fail with a type error before creating a record. A request for an unknown callback and an attempt to read a host file MUST both fail without performing the requested operation.

### new:bounded-execution
The host MUST produce a bounded failure for excessive source, bound input bytes, result size or nesting, printed output, fixture call count and guest computation. A program within the limits can still complete and return its ordinary result.

## Modified

## Removed

## Decisions
