---
module: context-vault
phase: applied
run: 20261206T044518-1d3102058be6a5f20e21d042
---

## Motivation

A planner needs one commit for work, its review and the checkpoint. A worker needs its result capture and completion to succeed together.

## Interface

Expose apply_batch through checked ctx and direct dispatch following handoff/contracts/batch.schema.json and chapter 03. Validate 1–50 commands and at most 512 KiB, distinct aliases and the exact allowlist. Resolve typed backward result markers at declared ID/ref and dependent revision positions only. Preserve literal body text and opaque scope data. Validate each child against the transaction's staged state, requiring its normal grants, revision and ownership checks. Return ordered child values and the full affected sequence range with one recoverable outer receipt. Enforce the required child grants on replay and receipt lookup, including mixed work/policy batches, without changing existing standalone receipt behavior. No child request IDs. Reuse existing store mutations and migration rules. Exercise the completion fixture with a failing completion after staging evidence, then a valid retry and a lost reply. Verify state, history, feed and receipts after rollback through independent callers. Exercise planner work+review+checkpoint coupling, non-batch partial success and policy denial.

## Added

### CV-030
apply_batch MUST atomically commit its allowed commands and one outer receipt or roll back every child and sequence. Typed markers can reference only earlier named results. Authorization and domain checks apply to each child. Matching retries recover the entire ordered outcome.

## Modified

## Removed

## Decisions

- The batch value is `{results: [...]}` with each child's unwrapped value in command order. The batch envelope and receipt lookup include `seq_range: {first, last}` on the receipt when the batch emits events. The bounds are inclusive and `commit_seq` is the last sequence.
- The 512 KiB limit counts compact UTF-8 JSON for the full named batch input, including the outer `request_id`. Exceeding this limit returns `BUDGET_EXCEEDED`.

## Notes

- `NEXTEST_TEST_THREADS=4 fireweed verify apply-atomic-batches` passed the fail-first gate with Monty 1.7.0. The 161 existing evals and the new standalone partial-success control passed. Seven CV-030 evals failed because checked `ctx` has no `apply_batch` member or direct dispatch reports an unknown operation.
- The Rust boundary hook, formatting check, Clippy with warnings denied, and `git diff --check` passed.
- The existing `VaultStore::dispatch`, `VaultStore::execute`, and `cv exec` entry points suffice without a stub. Register and validate the batch in the implementation-writable `src/internal/dispatch.rs`, `src/internal/execute.rs`, and `src/internal/execute/arguments.rs`. Reuse transaction and receipt handling in `src/internal/store/capture.rs` and child staging in `src/internal/store/records.rs`. The migration entry point is in `src/internal/store.rs`.
## Audit

No findings; checked CV-030
## Provenance

- evals 2026-12-06T04:53:37.041725Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=169 failing=7 passing=162
- audit 2026-12-06T04:53:58.523943Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T05:03:05.485908Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=169 failing=0 passing=169

