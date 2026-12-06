---
module: context-vault
eval_fix: [CV-022]
---

## Motivation

The historical-context eval stores the Task it created but never checks that the first claim picked that Task. The milestone's strict Clippy command also reports the unused binding. The worker's original Task revision is part of CV-022.

## Interface

In the successor's exact-context eval, assert the first claim's task_ref equals the created Task's post-claim revision. Keep the historical byte checks and budget checks. Run cargo clippy --all-targets --offline --locked -- -D warnings as well as the evals.

## Added

## Modified

## Removed

## Decisions
