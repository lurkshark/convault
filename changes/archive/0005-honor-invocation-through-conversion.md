---
bases:
    CV-005: 5ad98086
module: context-vault
phase: applied
run: 20261205T200710-d95bb122e2580f7b641e2911
---

## Motivation

The host currently stops polling the interrupt and deadline after receiving the final Monty value. A caller can receive success after its deadline while the host expands the result into JSON. The runtime contract includes host work in the invocation deadline.

## Interface

Keep the same public runners and failure categories. Observe interruption and the invocation deadline from checkout acquisition through bound input construction, turn processing and final value conversion. Keep conversion work bounded between checks, preserve result size and depth checks, and avoid leaving background conversion work after return. Cleanup has its own finite budget. Exercise the point where the worker has returned a value and host work is still pending, using a deterministic test where possible.

## Added

## Modified

### CV-005
Invocations MUST start with fresh globals. Interrupting an executing worker MUST return an interruption outcome with its observed exit confirmation. After confirmed cleanup the next session can complete a typed callback without access to the interrupted session's globals. Caller interruption and the active checkout deadline MUST remain effective through host value conversion, including when the deadline has already elapsed before the first turn.

## Removed

## Decisions

## Notes

- `fireweed verify honor-invocation-through-conversion` passed the fail-first gate with Monty 1.7.0. Of 32 evals, 30 passed. Both post-reply CV-005 evals failed because the baseline returned a value after the caller requested interruption or the deadline elapsed. The zero-deadline eval passed.
- The post-reply evals hold the worker's complete response while the invocation is parked, then release it before arming the caller interrupt or advancing past the deadline on a current-thread executor. This exercises pending host work without relying on how long JSON expansion takes.
- `packages/context-vault/src/internal.rs` is implementation-writable for checkout supervision, bound input construction, turn processing, and cleanup. `packages/context-vault/src/internal/limits.rs` is implementation-writable for conversion checkpoints and existing result budgets.
## Audit

No findings; checked CV-005
## Provenance

- evals 2026-12-05T20:11:57.15785Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=32 failing=2 passing=30
- audit 2026-12-05T20:12:16.468743Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T20:15:59.492597Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=32 failing=0 passing=32

