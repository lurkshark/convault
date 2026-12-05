---
module: runtime
phase: applied
run: 20261205T073808-fc54fa3e1b05b06d27e0bb9f
---

## Motivation

An interrupted guest program must let the caller reconcile committed work and resume processing.

## Interface

Extend the bound context module using the M2 vault and views interfaces and v0.2 guest signatures. Preserve the M1 execution entry point and limits. Expose explicit ownership, deferred-review and checkpoint reads. Use the vault invocation interface for replay identity, commit references and the remaining lock wait. Provide a stable cutoff across deferred-review pages. Use real Monty for evals.

## Added

### RUN-005
Guest callers MUST be able to perform the M2 history, lease, state, Assessment, batch, filtered changes, due reviews and checkpoint operations with their selected vault, actor and mode. Preserve pinned results on replay and receipt reads. Supply a replay indicator separately from the historical result and a way to read current live ownership. A catchable RuntimeError carries JSON code, message and details for domain errors. Unhandled domain failures retain their specific code.

### RUN-006
Execution success and failure MUST retain ordered compact references to committed mutations, including successful replay, independently of guest output. Capture each commit before converting its host result. Distinguish no commits, successful execution with commits, and failed or timed out execution after commits. Bound stdout, serialized result size/depth, mutation count and wall time including callbacks and SQLite lock waits. Reject work that cannot fit the receipt allowance before mutation. Preserve prior receipts on guest, resource, timeout and serialization errors.

## Modified

## Removed

## Decisions

- `Runtime::execute_with_receipts` returns an `ExecutionReport` with the guest result or error, a `CommitStatus` of `None`, `Committed` or `Partial`, and the vault's ordered `CommitReceipt` values. The existing `execute` method and `Limits` shape remain available.
- `context.was_replayed()` reports the last successful mutation's replay flag in the current invocation and returns `None` before any mutation succeeds. `context.read_live_claim(task_id)`, `context.read_state_reason(item_id, revision=None)` and `context.get_consumer_checkpoint(consumer_id)` expose the corresponding vault reads.
- `context.list_deferred_triggers(*, due_at=None, cursor=None, limit=50)` uses an optional UTC RFC 3339 cutoff on the first page and defaults to host time. A continuation cursor retains that cutoff for calls that omit `due_at`.
- Both execution entry points apply the existing time limit to overall invocation wall time. The runtime uses 256 KiB each for stdout and compact JSON result bytes, a result nesting depth of 32, at most 128 mutating calls and a separate 64 KiB receipt allowance measured on compact JSON references.
- A serialized result over its size limit reports `RESULT_TOO_LARGE`. Stdout and mutation or receipt budget exhaustion report `LIMIT_EXCEEDED` with `details.resource` set to `stdout`, `mutations` or `receipts`. A vault lock wait that expires first reports `BUSY`, and a stale checkpoint expectation reports `CHECKPOINT_CONFLICT` with the consumer ID and both cursor positions.

## Notes

The wall-time evals exercise independent SQLite writer contention and a read sharing the writer’s handle. Both use synchronized lock holders.
The completion batch eval now reads its fixture from the active package directory. A repeated CI run with a shared Cargo target had reused a binary pointing into a removed scratch checkout.
## Provenance

- evals 2026-12-05T07:38:45.318957Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=33 failing=19 passing=14
- audit 2026-12-05T07:38:52.765632Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T07:39:24.538356Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=40 failing=0 passing=40

## Audit

No findings; checked RUN-005, RUN-006
