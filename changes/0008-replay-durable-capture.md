---
module: context-vault
---

## Motivation

An agent can lose the reply to a successful capture or fail later in its program. A repeated capture must resolve its original result without duplicating evidence.

## Interface

Implement the Observation vertical slice before the other kinds. Exercise handoff/examples/capture.py through cv exec --vault DIR --actor ACTOR --allow read,work --file FILE --args JSON_FILE using MONTY_BINARY or an explicit absolute worker path. Bind JSON values, supply checked ctx declarations for the supported operations, and reuse the bounded M0 session. Expose the same dispatch on the retained Rust API. Use the envelopes and names in handoff/docs/03-api-and-execution.md. Provide controlled, host-side precommit and postcommit-reply fault injection for evals. Keep the execution ID, bounded prints, known receipts and unresolved request IDs available on error.

Upgrade previously initialized vaults through a numbered migration so the capture tables are available before the first operation. Update the initialization eval's current-version expectation with the new migration and retain the v1 upgrade and rollback checks. Verify the new operations against both a fresh and an existing vault.

## Added

### new:capture-replay
A checked guest MUST be able to create an Observation and recover its exact ref, item and successful receipt across independent CLI processes through get_item, get_receipt or retry. Validate the bound actor, grants, plain arguments and request ID on the host. Atomically commit current state, exact history, semantic events and the actor-scoped receipt. Match requests by operation and canonical validated semantic arguments before stale-state checks. Return the original value and replay flag for a match and IDEMPOTENCY_CONFLICT for a mismatch. Deny unauthorized replay or receipt inspection. Ordinary guest computation holds no database transaction.

### new:execution-recovery
A rollback before commit MUST leave none of the mutation durable. Lost reply after dispatch MUST report unknown with the unresolved request ID and allow recovery by the same actor, operation, key and arguments. A later guest exception MUST preserve earlier confirmed receipts and committed items. Domain error envelopes, known noncommit, known commits and execution failures are distinguishable.

## Modified

## Removed

## Decisions
