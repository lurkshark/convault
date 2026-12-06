---
module: context-vault
---

## Motivation

The M2 CLI review completed a Goal with a 262,176-byte canonical body. The previous body and note each fit separately, but the appended Completion section produced a terminal record beyond the 256 KiB authored-body limit. Task Result sections use the same pattern.

## Interface

Enforce the existing 256 KiB UTF-8 item body limit on the entire canonical body produced by complete_task and finish_goal, including existing body, inserted separators and heading, and the supplied note. Accept equality. Reject overflow with VALIDATION_ERROR before any effects or receipt. Leave claim, Task, Goal, history and feed unchanged so the owner/planner can retry with a shorter note or revise the work through existing operations. Preserve previously committed receipts and historical reads. Use shared validation with ordinary authored bodies when practical. Exercise exact boundaries and multi-byte content through public operations. Preserve strict Clippy and formatting.

## Added

### new:completed-body-limit
Completing a Task or Goal MUST enforce the 256 KiB UTF-8 limit on the resulting canonical body, including its generated heading. A body exactly at the limit succeeds. Overflow returns VALIDATION_ERROR and leaves state, claim, history, feed and receipt untouched.

## Modified

## Removed

## Decisions
