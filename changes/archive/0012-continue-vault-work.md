---
module: vault
phase: applied
run: 20261205T062405-2d496df9b8efeeadb5e9d92b
---

## Motivation

Workers and planners need to reconcile interrupted work without repeating external effects or losing earlier evidence.

## Interface

Extend the selected VaultSession with the continuation operations in the v0.2 contracts and handoff/docs/03-transactions-and-workers.md. Keep SQL private. Use the host clock for lease decisions after obtaining the writer lock. Preserve M1 signatures and existing vaults. Document the supported batch commands through the retained interface. Explicit check reports belong to M3.

## Added

### VLT-015
A worker MUST be able to renew or release its own live claim with a token. Renewal extends from host time and leaves item revisions, freshness and feed unchanged. At the deadline an independent handle can replace the expired attempt. The old actor can attach a labeled late Observation to its own attempt atomically, without changing current ownership. Reject stale tokens and other actors reporting on that attempt. Expose current live ownership separately from pinned execution and original replay results. A lost completion reply replays the original success before checking the lease and changed arguments conflict.

### VLT-016
Revision-checked planner transitions MUST block, unblock or cancel open tasks with a reason, require explicit revocation on claimed tasks and close revoked attempts. Release retains attempt history and a retry time or blocked reason. A cancelled predecessor never satisfies its successor. Reject cross-goal and cyclic dependencies, edits to claimed task definitions and new tasks under terminal goals. Pausing prevents new claims and permits an owned completion with paused guidance. Require explicit goal evaluation after open tasks close. Query blocked work by goal and deferred triggers due at a supplied host time in bounded pages.

### VLT-017
Bounded revision listings and exact reads MUST preserve authored history. Support optimistic basis replacement on active Assessments and revision-checked archive/restore of Observations. A work-authorized retraction requires a reason and no replacement. Supersession checks both revisions and distinct active local Assessments atomically, retires the original, records its reason and adds a supersedes link to the successor. Reject terminal edits, generic supersession and unauthorized policy edits. Support validated versioned based_on and informed_by links. Failures preserve both records, events and receipts.

### VLT-018
Changes MUST page by sequence through a fixed vault and epoch high-water cursor, advancing on empty filtered pages while newer writes wait for the next window. Reads never acknowledge. An explicit checkpoint compares the expected previous cursor (initially null), validates vault, epoch and sequence and rejects regressions and mismatches. Fresh processes can read the durable consumer position. Checkpoints and reads leave the feed quiet.

### VLT-019
apply_batch MUST validate the v0.2 bounded command envelope, 1–100 commands, at most 2 MiB, unique aliases, backward-only local result references and no child request IDs. Run supported M2 schema operations with direct-call validation and authority in one transaction. Return ordered results and one actor-scoped outer receipt. On any failure roll back staged records, history, events, checkpoint and receipt. Demonstrate the handoff completion batch and planner effects coupled to checkpoint CAS. Reject unsupported operations and nested batches.

### VLT-020
Contending independent connections MUST return distinguishable busy/deadline failure within a host-selected lock wait budget. A failed write leaves no partial mutation or receipt. Reject oversized captured bodies and bound request IDs for reliable receipt reporting.

## Modified

## Removed

## Decisions

- The Rust API exposes live ownership through `read_live_claim` and revision-specific lifecycle reasons through `read_state_reason`. Late reports pin their Observation on the attempt with a `late_evidence` link and publish the capture without revising the task.
- The Rust batch entry point takes a JSON value for the v0.2 envelope and measures the compact UTF-8 JSON. Revision and deferred-trigger queries return the existing bounded item summary page type.
- `Vault::open_with_lock_wait` selects a writer-lock wait budget for an independent handle. Exhausting that budget returns `VaultError::Busy`. A stale checkpoint expectation returns `CheckpointConflict` with the consumer and both positions.

- Revision listings return newest revisions first. Deferred-trigger cursors carry the supplied due time so every page uses the same cutoff.
- A successor's `supersedes` link pins the retired Assessment revision that contains the transition reason.

## Audit

No findings; checked VLT-015, VLT-016, VLT-017, VLT-018, VLT-019, VLT-020
## Notes

- `cargo test -p vault --offline --tests --no-fail-fast` ran 51 cases. All 34 existing cases passed. The added cases produced 15 expected failures spanning VLT-015 through VLT-020 and two passes covering the existing filtered feed window and policy edit protection.
- `fireweed verify continue-vault-work --json` accepted the fail-first results with no diagnostics.
- VLT-020 failed on the existing code paths. The contending completion succeeded after the holder released its lock at about two seconds, beyond the requested 35 ms budget. The capture path accepted a UTF-8 body of 1 MiB plus one byte.
- `packages/vault/src/internal/continuation.rs` contains the disposable delegates for the new operations. The existing implementation-writable files `src/internal/work.rs`, `src/internal/work_store.rs`, `src/internal/observation.rs`, `src/internal/planner.rs`, `src/internal/planner_edits.rs`, `src/internal/record_store.rs`, `src/internal/requests.rs`, and `src/internal.rs` can supply the shared transaction, history, migration and validation changes. The retained signatures already delegate into this zone.
- The vault suite passed all 51 tests, and full Fireweed verification passed with no diagnostics.
- A temporary pre-continuation schema fixture preserved the goal's historical pause reason, identity, receipt and feed across fresh processes. Vault-library Clippy passed with warnings denied on the installed stable toolchain.
## Provenance

- evals 2026-12-05T06:34:49.216808Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=51 failing=15 passing=36
- audit 2026-12-05T06:35:14.272401Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T06:48:00.251436Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=77 failing=0 passing=77

