---
module: context-vault
phase: applied
run: 20261206T025600-f93d2bc5a0d51f3f3a1f54a8
---

## Motivation

The M2 CLI review completed a Goal with a 262,176-byte canonical body. The previous body and note each fit separately, but the appended Completion section produced a terminal record beyond the 256 KiB authored-body limit. Task Result sections use the same pattern.

## Interface

Enforce the existing 256 KiB UTF-8 item body limit on the entire canonical body produced by complete_task and finish_goal, including existing body, inserted separators and heading, and the supplied note. Accept equality. Reject overflow with VALIDATION_ERROR before any effects or receipt. Leave claim, Task, Goal, history and feed unchanged so the owner/planner can retry with a shorter note or revise the work through existing operations. Preserve previously committed receipts and historical reads. Use shared validation with ordinary authored bodies when practical. Exercise exact boundaries and multi-byte content through public operations. Preserve strict Clippy and formatting.

## Added

### CV-025
Completing a Task or Goal MUST enforce the 256 KiB UTF-8 limit on the resulting canonical body, including its generated heading. A body exactly at the limit succeeds. Overflow returns VALIDATION_ERROR and leaves state, claim, history, feed and receipt untouched.

## Modified

## Removed

## Decisions

## Notes

- Fireweed's fail-first gate passed with Monty 1.7.0 and `NEXTEST_TEST_THREADS=4`. All 133 existing evals passed. Both CV-025 evals failed because checked CLI `complete_task` and direct `finish_goal` each committed a 262,145-byte body. The evals use a one-byte UTF-8 difference and require an exact 262,144-byte retry with the same request ID after checking claim status, item revisions, receipts, and the feed.
- The first unrestricted workspace run also timed out waiting for the existing CV-018 synchronized claim callbacks. The four-thread verification passed that eval. Strict Clippy and formatting checks passed.
- The implementation-writable paths are `packages/context-vault/src/internal/store/claims.rs` for Task completion and `packages/context-vault/src/internal/store/records.rs` for Goal completion. Ordinary authored body validation lives in `packages/context-vault/src/internal/execute/arguments.rs`. The completion paths stage changes after receipt lookup, so the check can live there while existing receipts remain replayable.
- Implementation verification passed all 135 evals and boundary checks with Monty 1.7.0 and `NEXTEST_TEST_THREADS=4`. Both CV-025 evals also passed in a focused run. Workspace Clippy with `-D warnings` and formatting checks passed.
## Audit

No findings; checked CV-025
## Provenance

- evals 2026-12-06T03:00:44.521745Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=135 failing=2 passing=133
- audit 2026-12-06T03:01:05.924675Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T03:03:30.962978Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=135 failing=0 passing=135

