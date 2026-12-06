---
module: context-vault
phase: applied
run: 20261206T014252-398ced5a0e0972b47e97838a
---

## Motivation

A worker can finish work after its Goal is paused, lose an external acknowledgement, or discover evidence after another worker takes over.

## Interface

Implement renew_claim, release_claim, complete_task, report_attempt_evidence and explicit revoke_claim on set_state through the checked CLI and direct service. Use the handoff parameter names, independent grants, exact ref validation, and existing atomic mutation/receipt protocol. Append Result to the canonical Task body and preserve result_refs. Compare operative Goal definition to the claim-time version, excluding pause/tags/annotations; report current Goal state and guidance change. Renewal extends from host now without changing Task revision or feed. Release records a bounded reason and ready/blocked disposition. Revoke atomically closes the attempt when explicitly moving a claimed Task to ready, blocked or cancelled. Record append-only owner-attributed evidence and whether it arrived late, including for replaced attempts, without changing Task ownership. Make this history available to the following context pack change. Check wrong actors and tokens, exact expiry, completion replay, paused work, definition edits and revocation separately.

## Added

### CV-019
Only the current owner and token strictly before expiry MUST be able to renew, release or complete. Explicit revocation closes the attempt atomically. A paused Goal prevents new claims and accepts an already owned result. Completion pins exact evidence, validates the expected Task revision and reports Goal definition and guidance changes without completing the Goal. An attempt owner can append attributed late evidence after replacement without regaining authority. Renewal leaves public revision and semantic feed unchanged.

## Modified

## Removed

## Decisions

- Renewal returns the new `expires_at`. Release returns the revised `item`
  and exact `ref` with the original `note`. Release notes must be nonblank
  and at most 2,048 UTF-8 bytes.
- Completion returns `goal_state`, `definition_changed`, and
  `guidance_changed` alongside the completed item and its exact ref. The
  guidance flag compares the current and claim-time guidance revisions.
- Evidence reports return `task_id`, `attempt_id`, `owner`, `note`,
  `evidence_refs`, and `late`. An actor other than the recorded owner receives
  `CLAIM_NOT_CURRENT`. An attempt outside the named Task returns `NOT_FOUND`.

## Notes

- `fireweed verify settle-worker-attempt --json` passed the evals gate with
  Monty 1.7.0. Nextest ran 115 tests. All 105 existing evals and the new
  signature rejection eval passed. Nine CV-019 evals failed against the
  current implementation. The checked CLI lacks the new callbacks, direct
  dispatch rejects the new operation names, and state-change validation
  rejects `revoke_claim=true` before checking the expected revision.
- The evals use public operations to build fixtures and inspect exact history,
  status, receipts, and the change feed. Completion and revocation exercise
  the host's precommit fault, and completion also exercises lost replies.
  Release and evidence attribution are checked through durable receipts. The
  context-pack change covers reading attempt history as a collection.
- The implementation can add callback registration, signatures, grant
  routing, and argument validation in `src/internal/dispatch.rs`,
  `src/internal/execute.rs`, and `src/internal/execute/arguments.rs`.
  The existing claim and clock helpers in `src/internal/store/`, its
  `capture.rs` receipt staging and `records.rs` item updates, and the
  migration driver in `src/internal/store.rs` are implementation-writable.
  The retained Rust and CLI entry points already support named dispatch.
## Audit

No findings; checked CV-019
## Provenance

- evals 2026-12-06T01:49:31.572986Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=115 failing=9 passing=106
- audit 2026-12-06T01:49:53.862003Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T01:55:27.969924Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=115 failing=0 passing=115

