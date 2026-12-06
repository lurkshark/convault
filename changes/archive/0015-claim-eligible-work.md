---
module: context-vault
phase: applied
run: 20261206T012756-09b968b6e79a866e812e8f04
---

## Motivation

Workers sharing a vault need one owner for each eligible Task, including when an expired owner is being replaced.

## Interface

Implement peek_next_task, claim_next_task and get_claim_status through direct dispatch and checked cv exec with the handoff signatures. Use the host clock inside the transaction and provide a host-only deterministic test clock usable by separate CLI workers. Serialize selection, retirement, new attempt, revision, event and receipt. Match capability hints, active Goal, ready/expired Task, not_before, reconciliation holds and all current prerequisites done. Use priority descending, creation order then ID. Validate same-Goal dependencies and reject cycles on create and edit. Preserve the checked-in caller defaults and require a positive bounded lease. Keep read and work independent. Include attempt number, owner, id, opaque unpredictable token, absolute expiry and claim-time refs in the claim. Status returns current Goal state, time and historical ownership without leaking tokens. Freeze claimed definitions including dependencies while allowing tags and related_to. Use synchronized independent CLI processes at a barrier to exercise contention, expiry/replacement and dependency gating. Check original exact bytes after edits using ordinary history reads.

## Added

### CV-018
Concurrent CLI claimers MUST produce one current owner of an eligible Task. Peek and claim use the same eligibility and deterministic order. Same-Goal prerequisites must form a DAG and all be done. A claim pins the post-claim Task, preexisting Goal and guidance revision and freezes the Task definition. At exact expiry a successor may replace the attempt. Status distinguishes historical ownership from live authority. Receipt replay returns the original claim or empty poll. Public item history and status exclude tokens.

## Modified

## Removed

## Decisions

- A nonempty peek returns `task`, `task_ref`, and `goal_ref` from the current
  snapshot. An empty peek returns null. Claim values add `owner` and the
  one-based `attempt_number` to the handoff's claim fields.
- For deterministic CLI tests, the host accepts an RFC 3339 UTC instant from
  the process environment as `CV_TEST_NOW`. Without an override, operations
  sample the system clock.

## Notes

- `fireweed verify claim-eligible-work` passed the evals gate with Monty 1.7.0.
  Nextest ran 105 tests. All 99 existing tests and the new dependency-validation
  eval passed. Five CV-018 evals failed as expected against the current
  implementation. Direct dispatch reports an unknown operation and checked
  CLI programs fail with an unresolved `ctx` claim or preview attribute.
- The Unix CLI races share the existing Monty callback barrier. The evals
  seed completed prerequisites and reconciliation metadata at the storage
  boundary because completion and restore are later changes. Ordinary
  creation, edits, selection, status, events, receipts, and history are
  exercised through public operations.
- Implementation can extend `src/internal/dispatch.rs`,
  `src/internal/execute/arguments.rs`, and `src/internal/execute.rs` for the
  callback signatures, validation, and grants. `src/internal/store.rs` and
  `src/internal/store/` are implementation-writable for claim storage, the host
  clock, selection, transactions, status, and definition freezing. Existing
  dependency validation lives in `src/internal/store/records.rs`.
## Provenance

- evals 2026-12-06T01:35:32.391573Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=105 failing=5 passing=100
- audit 2026-12-06T01:35:50.572944Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T01:42:52.088642Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=105 failing=0 passing=105

## Audit

No findings; checked CV-018
