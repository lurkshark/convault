---
module: context-vault
phase: applied
run: 20261205T215302-7f1942cb56c4d9f5f8236bbc
---

## Motivation

The roadmap calls for the runtime to dispatch through operations supplied for one invocation. The existing turn loop constructs its fixture internally. A Rust caller cannot select the service behind a checked callback or observe which arguments reached it. Chapter 6 also requires the adapter to use Monty's public value accessors.

## Interface

Expose a narrow Rust entry point for running the existing fixture program with caller-supplied add-observation and read-record operations. Keep their names, input validation and type stubs under the runtime's control. Use plain Rust data at this interface. Keep the default fixture and existing entry points working through the same dispatch. Limit this change to the two existing operations.

Use the stable 1.7.0 MontyObject constructors and ObjectRef accessors for conversions in both directions. Remove direct use of monty_types::unstable. Preserve the existing JSON result types and exact supported integers (including u64::MAX), finite-float, string-key, size and depth rules. Host results travel through the same bounded plain-value boundary. Preserve interruption during conversion.

## Added

### CV-006
A Rust caller MUST be able to supply the two fixture operations for one invocation. A checked program receives their plain nested results. Invalid arguments and unregistered operations MUST fail before calling either supplied operation. The probe and default runners continue to use a fresh in-memory fixture.

## Modified

## Removed

## Decisions

`run_fixture_with_operations` accepts a mutable `FixtureOperations` service for one invocation. Its methods receive validated string arguments and return `Result<serde_json::Value, String>`, with errors reported to the guest as `ValueError` for add and `KeyError` for read.

The default result byte and depth budgets apply independently to each operation reply. The limits supplied by the caller continue to govern the guest's final value.

## Notes

- `fireweed verify bind-fixture-operations` passed the fail-first gate with Monty 1.7.0. Of 38 evals, 35 passed and three CV-006 evals failed. The checked round trip recorded no calls to the supplied operations. Both oversized-reply evals returned the guest's final `0` instead of a result limit failure.
- All existing CV-001 through CV-005 evals passed, including the default fixture round trip, fresh-invocation checks, CLI probe, and interruption after the final worker reply.
- `packages/context-vault/src/internal/operations.rs` is the disposable adapter for the new public entry point. `packages/context-vault/src/internal.rs` is implementation-writable for the shared dispatch, default fixture, input construction, and checkout supervision. `packages/context-vault/src/internal/limits.rs` is implementation-writable for the bounded conversions and their interruption checkpoints.
## Provenance

- evals 2026-12-05T21:58:31.992223Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=38 failing=3 passing=35
- audit 2026-12-05T21:58:50.807169Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T22:05:12.213998Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=38 failing=0 passing=38

## Audit

No findings; checked CV-001, CV-002, CV-003, CV-004, CV-005, CV-006
