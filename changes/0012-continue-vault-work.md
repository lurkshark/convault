---
module: vault
---

## Motivation

Workers and planners need to reconcile interrupted work without repeating external effects or losing earlier evidence.

## Interface

Extend the selected VaultSession with the continuation operations in the v0.2 contracts and handoff/docs/03-transactions-and-workers.md. Keep SQL private. Use the host clock for lease decisions after obtaining the writer lock. Preserve M1 signatures and existing vaults. Document the supported batch commands through the retained interface. Explicit check reports belong to M3.

## Added

### new:recover-attempt
A worker MUST be able to renew or release its own live claim with a token. Renewal extends from host time and leaves item revisions, freshness and feed unchanged. At the deadline an independent handle can replace the expired attempt. The old actor can attach a labeled late Observation to its own attempt atomically, without changing current ownership. Reject stale tokens and other actors reporting on that attempt. Expose current live ownership separately from pinned execution and original replay results. A lost completion reply replays the original success before checking the lease and changed arguments conflict.

### new:control-work
Revision-checked planner transitions MUST block, unblock or cancel open tasks with a reason, require explicit revocation on claimed tasks and close revoked attempts. Release retains attempt history and a retry time or blocked reason. A cancelled predecessor never satisfies its successor. Reject cross-goal and cyclic dependencies, edits to claimed task definitions and new tasks under terminal goals. Pausing prevents new claims and permits an owned completion with paused guidance. Require explicit goal evaluation after open tasks close. Query blocked work by goal and deferred triggers due at a supplied host time in bounded pages.

### new:preserve-interpretations
Bounded revision listings and exact reads MUST preserve authored history. Support optimistic basis replacement on active Assessments and revision-checked archive/restore of Observations. A work-authorized retraction requires a reason and no replacement. Supersession checks both revisions and distinct active local Assessments atomically, retires the original, records its reason and adds a supersedes link to the successor. Reject terminal edits, generic supersession and unauthorized policy edits. Support validated versioned based_on and informed_by links. Failures preserve both records, events and receipts.

### new:acknowledge-feed
Changes MUST page by sequence through a fixed vault and epoch high-water cursor, advancing on empty filtered pages while newer writes wait for the next window. Reads never acknowledge. An explicit checkpoint compares the expected previous cursor (initially null), validates vault, epoch and sequence and rejects regressions and mismatches. Fresh processes can read the durable consumer position. Checkpoints and reads leave the feed quiet.

### new:commit-local-batch
apply_batch MUST validate the v0.2 bounded command envelope, 1–100 commands, at most 2 MiB, unique aliases, backward-only local result references and no child request IDs. Run supported M2 schema operations with direct-call validation and authority in one transaction. Return ordered results and one actor-scoped outer receipt. On any failure roll back staged records, history, events, checkpoint and receipt. Demonstrate the handoff completion batch and planner effects coupled to checkpoint CAS. Reject unsupported operations and nested batches.

### new:bound-lock-waits
Contending independent connections MUST return distinguishable busy/deadline failure within a host-selected lock wait budget. A failed write leaves no partial mutation or receipt. Reject oversized captured bodies and bound request IDs for reliable receipt reporting.

## Modified

## Removed

## Decisions
