---
module: runtime
---

## Motivation

An interrupted guest program must let the caller reconcile committed work and resume processing.

## Interface

Extend the bound context module using the M2 vault and views interfaces and v0.2 guest signatures. Preserve the M1 execution entry point and limits. Expose explicit ownership, deferred-review and checkpoint reads. Use the vault invocation interface for replay identity, commit references and the remaining lock wait. Provide a stable cutoff across deferred-review pages. Use real Monty for evals.

## Added

### new:resume-operations
Guest callers MUST be able to perform the M2 history, lease, state, Assessment, batch, filtered changes, due reviews and checkpoint operations with their selected vault, actor and mode. Preserve pinned results on replay and receipt reads. Supply a replay indicator separately from the historical result and a way to read current live ownership. A catchable RuntimeError carries JSON code, message and details for domain errors. Unhandled domain failures retain their specific code.

### new:account-commits
Execution success and failure MUST retain ordered compact references to committed mutations, including successful replay, independently of guest output. Capture each commit before converting its host result. Distinguish no commits, successful execution with commits, and failed or timed out execution after commits. Bound stdout, serialized result size/depth, mutation count and wall time including callbacks and SQLite lock waits. Reject work that cannot fit the receipt allowance before mutation. Preserve prior receipts on guest, resource, timeout and serialization errors.

## Modified

## Removed

## Decisions
