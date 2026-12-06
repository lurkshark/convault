---
module: context-vault
phase: applied
run: 20261206T002110-5be42e220ddb4b79e00ee808
---

## Motivation

The product contract supports null, booleans, signed 64-bit integers, strings, lists and string-keyed objects at the guest boundary. The checked CLI currently accepts a float or 9223372036854775808 in bound JSON, and reports a tuple as a successfully returned list. A caller can also receive an oversized integer that another vault call cannot use.

## Interface

Use the chapter 3 plain-value contract consistently in VaultStore::execute and cv exec for JSON input binding and the final guest value. Validate bound args recursively before Python runs and before any mutation can dispatch. A bad final value is an execution failure, with earlier receipts and bounded prints retained. Keep the fixture runners' existing M0-compatible conversions and the established byte/depth limits and interruption handling.

## Added

### CV-016
Product executions MUST reject floats and integers outside the signed 64-bit range in bound args before any guest effects. Final values MUST contain only null, booleans, signed 64-bit integers, strings, lists and string-keyed objects at every level. Reject an unsupported result with a failed execution report that preserves earlier committed receipts. Valid nested values and both integer endpoints round-trip exactly.

## Modified

## Removed

## Decisions

## Notes

- `fireweed verify validate-execution-values` passed the fail-first gate with
  Monty 1.7.0. The full nextest run had 88 passes and six CV-016 failures. All
  87 existing evals passed, including fixture conversion and interruption
  coverage. The new nested round-trip eval passed with both signed endpoints
  and the Rust byte and depth budgets set to the exact sizes.
- The Rust API accepted the `1.0` binding and the CLI accepted a nested
  `9223372036854775808` binding. Both programs printed and committed an
  Observation. The Rust API also returned nested float and oversized integer
  results after a commit. Both entry points converted a returned tuple to a
  list and reported success after a commit.
- `packages/context-vault/src/internal/limits.rs` and
  `packages/context-vault/src/internal.rs` are implementation-writable for
  enforcing the product value contract during input and result conversion
  within the existing budgets and checkout deadline.
  `packages/context-vault/src/internal/execute.rs` is implementation-writable
  for reporting failures with accumulated prints and receipts.
- Implementation verification passed all 94 evals with Monty 1.7.0. A CLI
  smoke check confirmed that bare `-0` binds as integer zero, including in
  nested values. Decimal and exponent forms failed, and quoted text was
  preserved.
## Audit

No findings; checked CV-016
## Provenance

- evals 2026-12-06T00:24:47.905892Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=94 failing=6 passing=88
- audit 2026-12-06T00:25:04.234231Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T00:28:44.153533Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=94 failing=0 passing=94

