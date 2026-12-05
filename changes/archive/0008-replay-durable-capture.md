---
audit_rounds: 1
module: context-vault
phase: applied
run: 20261205T225406-2e65fe5b5e6b18601f696ac5
---

## Motivation

An agent can lose the reply to a successful capture or fail later in its program. A repeated capture must resolve its original result without duplicating evidence.

## Interface

Implement the Observation vertical slice before the other kinds. Exercise handoff/examples/capture.py through cv exec --vault DIR --actor ACTOR --allow read,work --file FILE --args JSON_FILE using MONTY_BINARY or an explicit absolute worker path. Bind JSON values, supply checked ctx declarations for the supported operations, and reuse the bounded M0 session. Expose the same dispatch on the retained Rust API. Use the envelopes and names in handoff/docs/03-api-and-execution.md. Provide controlled, host-side precommit and postcommit-reply fault injection for evals. Keep the execution ID, bounded prints, known receipts and unresolved request IDs available on error.

Upgrade previously initialized vaults through a numbered migration so the capture tables are available before the first operation. Update the initialization eval's current-version expectation with the new migration and retain the v1 upgrade and rollback checks. Verify the new operations against both a fresh and an existing vault.

## Added

### CV-008
A checked guest MUST be able to create an Observation and recover its exact ref, item and successful receipt across independent CLI processes through get_item, get_receipt or retry. Validate the bound actor, grants, plain arguments and request ID on the host. Atomically commit current state, exact history, semantic events and the actor-scoped receipt. Match requests by operation and canonical validated semantic arguments before stale-state checks. Return the original value and replay flag for a match and IDEMPOTENCY_CONFLICT for a mismatch. Deny unauthorized replay or receipt inspection. Ordinary guest computation holds no database transaction.

### CV-009
A rollback before commit MUST leave none of the mutation durable. Lost reply after dispatch MUST report unknown with the unresolved request ID and allow recovery by the same actor, operation, key and arguments. A later guest exception MUST preserve earlier confirmed receipts and committed items. Domain error envelopes, known noncommit, known commits and execution failures are distinguishable.

## Modified

## Removed

## Decisions

`cv exec --worker /absolute/path` takes precedence over `MONTY_BINARY`. The initial capture migration is schema version 3.

`VaultStore::execute` runs a checked program with plain JSON args, actor, independent grants and limits. Its host-only fault option targets a request ID and stops execution either after staging all writes before commit or after commit before acknowledgment.

`cv exec` writes the execution report as JSON on stdout. It carries `execution_id`, `prints`, `receipts` and `unresolved_request_ids`; a `completed` report includes `value` and exits successfully, while `failed`, `not_committed` and `unknown` include an `error` and exit nonzero. Invalid actor or grant bindings report `VALIDATION_ERROR` and rejected checked programs report `TYPING_ERROR`.

`get_receipt` requires both read and the grant of the original operation. It returns the stored mutation value and its original receipt in the read envelope's `value` as `{value, receipt}`; absent keys in the caller's scope return `NOT_FOUND`.

An actor that is empty or consists only of whitespace, and an empty mutation request ID, are invalid.

The initial checked dispatch includes the Observation `set_state` transition from `active` to `archived` with work and an expected revision. For event inspection it includes the read-granted first page of `changes` with empty filters, `after_seq=0`, and a bounded `limit`.

Observation events in `changes` appear in `value.items` with `seq`, `subject_type` (`item`), `kind`, `id`, `revision`, and `change` (`create` or `state_change`). For these single-event mutations, `seq` equals the receipt's `commit_seq`.

## Notes

- `fireweed verify replay-durable-capture` passed the evals gate. With Monty 1.7.0, `cargo nextest run --offline -p context-vault --no-fail-fast -E 'kind(test)'` ran 56 tests. All 11 new evals failed on the missing CLI dispatch or disposable Rust stub. Four CV-007 evals reached the new version assertion and reported schema 2 instead of 3. The other 41 passed.
- The evals exercise the checkout and dispatch through the retained CLI entry point and Rust API. The rollback checks compare persisted row counts over all tables without requiring private table names. The evals read events through a fresh process and compare their sequences with the corresponding mutation receipts. The archive transition provides a stale revision and a second mutation name to test replay ordering.
- After the audit findings were addressed, `fireweed verify replay-durable-capture` passed the evals gate with Monty 1.7.0. Of 57 evals, 41 passed. All 12 capture evals failed on the missing CLI dispatch or Rust stub, and four initialization evals found schema 2 where they expected 3.
- Implementation can replace `packages/context-vault/src/internal/execute.rs` for the execution report, operation dispatch and fault handling, extend `packages/context-vault/src/internal.rs` and `packages/context-vault/src/internal/limits.rs` for the shared bounded Monty session, and add the numbered migration and transactional storage in `packages/context-vault/src/internal/store.rs`. The CLI can delegate to the Rust API from `packages/context-vault/src/internal/probe.rs`. All of these files are implementation-writable.
- Implementation verification passed with Monty 1.7.0 and all 57 evals green. The capture example ran in independent CLI processes on fresh and upgraded v2 vaults, with v1 upgrade and rollback coverage retained. The Rust fault evals confirmed precommit rollback, postcommit reply recovery and receipt preservation on later execution failures.

## Provenance

- evals 2026-12-05T23:01:18.01168Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=56 failing=15 passing=41
- audit 2026-12-05T23:03:01.926982Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-05T23:07:04.787845Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=57 failing=16 passing=41
- audit 2026-12-05T23:07:39.789826Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T23:15:14.619664Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=57 failing=0 passing=57

## Audit

No findings; checked CV-008, CV-009
