---
module: context-vault
phase: applied
run: 20261206T030343-ac2ca9b953034f0d09113a70
---

## Motivation

In the M2 CLI review, finish_goal with a 180,017-byte terminal body returned an execution-level BUDGET_EXCEEDED after committing the done revision. JSON escaping expanded the result beyond the host callback budget. The retry and get_receipt paths used the same bounded transport and could not return that committed result. Worker transitions need a deliverable receipt to recover interrupted work.

## Interface

For new worker coordination writes (claim, renew, release, revoke, report attempt evidence, complete_task and finish_goal), verify that the full success envelope and the standard get_receipt read envelope fit the existing fixed host callback byte limit before committing staged effects. Use the actual compact serialized representation, including escape expansion, receipt fields and wrappers. Apply this rule consistently through direct and checked dispatch. An oversized envelope yields domain BUDGET_EXCEEDED with no receipt, semantic event, state change or new authority. The caller can retry with adjusted inputs. Preserve historical receipts and replay ordering. The caller's separate final guest result limit continues to govern guest output after a valid commit. Exercise the real CLI path with a legal UTF-8 body and note whose combined compact reply cannot be delivered, and a smaller successful retry and replay. Validate formatting and strict Clippy.

## Added

### CV-026
A new worker coordination mutation MUST only commit if its successful response and receipt lookup fit the fixed host callback byte budget. Oversized serialized replies return BUDGET_EXCEEDED before committing any effects. A smaller valid retry can commit and recover its exact result. Previously stored receipts retain their original values.

## Modified

## Removed

## Decisions

## Notes

- `NEXTEST_TEST_THREADS=4 fireweed verify keep-worker-receipts-deliverable` passed the fail-first gate with Monty 1.7.0. All 135 existing evals passed. Five of seven CV-026 evals failed on the current implementation. The CLI returned execution-level `BUDGET_EXCEEDED` after persisting the done Goal and its receipt. Direct dispatch accepted an oversized claim and Task completion. It also accepted an evidence report whose 1,048,552-byte mutation reply fit but whose receipt lookup was one byte over the limit. The checked renewal accepted the same wrapper overflow and extended the lease. The exactly 1,048,576-byte evidence receipt lookup succeeded through the CLI before the overflow assertion. Historical oversized receipt replay and the separate guest final result limit passed.
- `cargo fmt --all -- --check` and `cargo clippy --offline --workspace --all-targets -- -D warnings` passed.
- The implementation-writable files are `packages/context-vault/src/internal/store/capture.rs` for precommit validation of the staged mutation receipt, `packages/context-vault/src/internal/dispatch.rs` for the shared read envelope, and `packages/context-vault/src/internal/limits.rs` for the fixed host callback byte limit. Existing public entry points exercise the behavior, so the evals need no stub.
## Audit

No findings; checked CV-026
## Provenance

- evals 2026-12-06T03:11:10.589223Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=142 failing=5 passing=137
- audit 2026-12-06T03:11:35.011953Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T03:13:58.743652Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=142 failing=0 passing=142

