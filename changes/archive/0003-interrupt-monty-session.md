---
module: context-vault
phase: applied
run: 20261205T194138-ba3ceb87d522cc92273a0730
---

## Motivation

A caller must be able to interrupt a live program, know whether its worker exited, and run a fresh program afterward.

## Interface

Provide a finite invocation deadline and an interruption path that can be exercised on an active checkout. Terminate and discard an interrupted checkout and report whether subprocess exit was confirmed. Keep worker cleanup bounded. Use a fresh checkout for every invocation.

## Added

### CV-005
Invocations MUST start with fresh globals. Interrupting an executing worker MUST return an interruption outcome with its observed exit confirmation. After confirmed cleanup the next session MUST be able to complete a typed callback and have no access to the interrupted session's globals.

## Modified

## Removed

## Decisions

`run_fixture_interruptible` starts a caller-supplied timeout when it acquires the checkout and accepts a future that resolves to request interruption. `FixtureErrorKind::Interrupted` distinguishes a caller request from a deadline and carries the observed exit confirmation.

## Notes

- `fireweed verify interrupt-monty-session` passed the fail-first gate with Rust 1.98.0, nextest 0.9.150, and Monty 1.7.0. Of 24 evals, 22 passed and 2 failed. All CV-001 through CV-004 evals passed, as did CV-005's completed-session isolation and checked callback eval.
- Both failing CV-005 evals observed a guest print before acting on the live worker. The baseline reported `Limit(GuestExecution)` from the guest turn limit after caller interruption and from the worker request timeout after the supplied deadline. Both evals expect `Interrupted` with the corresponding reason and exit confirmation, then check that the worker PID has exited and a fresh checked session cannot see the prior global.
- The implementation phase can replace the disposable baseline adapter in `packages/context-vault/src/internal/session.rs` and update the checkout, execution, and cleanup paths in `packages/context-vault/src/internal.rs`. `packages/context-vault/src/internal/limits.rs` is also implementation-writable for error categorization.
## Audit

No findings; checked CV-005
## Provenance

- evals 2026-12-05T19:46:10.607823Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=24 failing=2 passing=22
- audit 2026-12-05T19:46:30.741497Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T19:49:07.248274Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=24 failing=0 passing=24

