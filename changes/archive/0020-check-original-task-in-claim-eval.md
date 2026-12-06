---
eval_fix:
    - CV-022
module: context-vault
phase: applied
run: 20261206T022521-8567866deddb6ac9f4db6823
---

## Motivation

The historical-context eval stores the Task it created but never checks that the first claim picked that Task. The milestone's strict Clippy command also reports the unused binding. The worker's original Task revision is part of CV-022.

## Interface

In the successor's exact-context eval, assert the first claim's task_ref equals the created Task's post-claim revision. Keep the historical byte checks and budget checks. Run cargo clippy --all-targets --offline --locked -- -D warnings as well as the evals.

## Added

## Modified

## Removed

## Decisions

## Notes

`cargo nextest run --offline --locked --workspace` passed all 126 tests with
Monty 1.7.0. `cargo clippy --all-targets --offline --locked -- -D warnings`
also passed.
## Audit

No findings; checked CV-022
## Provenance

- evals 2026-12-06T02:26:53.629187Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=126 failing=0 passing=126
- audit 2026-12-06T02:27:12.375405Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T02:29:55.824746Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=126 failing=0 passing=126

