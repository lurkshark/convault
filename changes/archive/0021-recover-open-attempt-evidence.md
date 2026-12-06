---
module: context-vault
phase: applied
run: 20261206T023935-af864d2338c04010557e959f
---

## Motivation

A worker can record a provider marker, lose its acknowledgement and restart before lease expiry. In the M2 CLI review, replaying its poll returned executable work but no record of that marker. The worker needs its existing intent and evidence to look up the draft before deciding whether to create one.

## Interface

Extend the Task get_context snapshot with an open_attempt entry containing attempt_id, number, attributed owner, expires_at and its evidence reports (with exact refs) when open. This covers an expired attempt awaiting replacement. Return null when there is no open attempt. Keep claim_pins and prior_attempt_count meanings intact. Include referenced evidence records within the existing budget and aggregate counts for omissions, including any omitted open-attempt evidence. Prefer recovery evidence in the pack over ordinary linked items. After replacement or settlement the same reports belong to their historical attempt exactly once. Keep every pack token-free. Demonstrate a fresh worker.next replay recovers its own pending marker and exact Observation revision while the same lease is current, even after the Observation is edited. Also check a small budget and transition to prior history.

## Added

### CV-023
A Task context pack MUST expose evidence of its open attempt in the same snapshot as prior attempts. A worker replaying a current poll can recover its recorded provider marker from the exact evidence. Respect the pack budget, account for omissions, and exclude tokens. Settlement or replacement moves that evidence into the owning historical attempt without duplication.

## Modified

## Removed

## Decisions

Use `attempt_number` and `evidence` in `open_attempt`, matching the fields on prior attempt entries. Use the same evidence report shape and report order for open and prior attempts.

## Notes

- `NEXTEST_TEST_THREADS=4 fireweed verify recover-open-attempt-evidence --json` passed the evals gate with Monty 1.7.0. The baseline passed all 126 existing evals. The current-lease replay and expiry evals failed because the pack omitted `open_attempt`. At 8 KiB the budget eval reported one omitted evidence report, although the open and prior attempts each had one oversized report.
- The replay eval uses a local simulated provider whose draft creation loses its reply. A fresh CLI invocation uses the original poll key after another actor edits the Observation. The eval looks up the draft using the marker from the exact revision in the returned pack.
- The implementation-writable file `packages/context-vault/src/internal/store/context.rs` owns the snapshot, attempt reports, exact record selection, and budget accounting. The existing `get_context` entry points already reach this file.
- `cargo clippy --all-targets --offline --locked -- -D warnings` passed.
## Audit

No findings; checked CV-023
## Provenance

- evals 2026-12-06T02:44:29.125992Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=129 failing=3 passing=126
- audit 2026-12-06T02:44:52.770639Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T02:47:59.297229Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=129 failing=0 passing=129

