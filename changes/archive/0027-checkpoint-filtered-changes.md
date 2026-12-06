---
module: context-vault
phase: applied
run: 20261206T043106-81a7edcdca2712f09d2d2aa0
---

## Motivation

A planner must resume an interrupted filtered scan without skipping inputs or treating its own acknowledgement as new work.

## Interface

Extend changes and expose get_checkpoint and put_checkpoint to direct dispatch and checked ctx per chapter 03. Use the item discovery filters relevant to events (including kind, state, tags_all, origin and source_id), reject unsupported filters. Match immutable event payloads, exact historical versions and associations as of the event. Include source_observation as kind observation and for its newly associated source. Bound events scanned per page even if zero match. Preserve valid legacy unfiltered tokens. Bind tokens to vault/epoch, subscription and normalized filters. Validate token purpose and position. Checkpoint version 0 starts with null cursor. Store resume token by CAS with filters and processor_version; require explicit reset_reason and boundary for reinterpretation or rewind. Reject invalid bindings and stale version without changing existing progress. Exercise a fresh process crossing empty pages and writes above high water, retries and resets.

## Added

### CV-029
Filtered changes MUST advance by scanned position through an immutable fixed window. Only a checkpoint cursor may acknowledge a position for its bound consumer, filters and epoch. A CAS write stores that position and a subsequent poll opens a fresh window. Reads, receipts and acknowledgements emit no events.

## Modified

## Removed

## Decisions

- A stale expected checkpoint version returns `CHECKPOINT_CONFLICT`. A filter or processor mismatch without a reset returns `DEFINITION_CHANGED`.
- Invalid cursor scope, purpose, or position returns `VALIDATION_ERROR`. Rewinding requires a nonblank reset reason and an explicit checkpoint cursor. A valid legacy unfiltered checkpoint cursor can acknowledge an unfiltered consumer.
- An explicit `after_seq` beyond the current high water returns `VALIDATION_ERROR`.
- For an Observation item event, `source_id` can match its original exact Source reference or an acquisition recorded by that sequence. An acquisition event matches its newly associated Source.

## Notes

- `NEXTEST_TEST_THREADS=4 fireweed verify checkpoint-filtered-changes` passed the fail-first gate with Monty 1.7.0. All 155 existing evals passed. The six CV-029 evals failed because the feed rejects nonempty filters, the checked `ctx` module lacks `get_checkpoint`, and the unfiltered reader accepts a legacy checkpoint whose position exceeds the event stream's high water.
- The evals exercise the existing `VaultStore::dispatch` and checked `cv exec` entry points. Implement dispatch and checked signatures in `src/internal/dispatch.rs`, `src/internal/execute.rs`, and `src/internal/execute/arguments.rs`. The feed reader and receipt transaction are in `src/internal/store/capture.rs`, and item discovery is in `src/internal/store/discovery.rs`. The schema migration entry point is in `src/internal/store.rs`. These files are implementation-writable and the existing public entry points require no stub.
- The Rust boundary hook, `cargo fmt --all -- --check`, `cargo clippy --offline --workspace --all-targets -- -D warnings`, and `git diff --check` passed.
- Implementation verification with Monty 1.7.0 passed all 161 evals, including all six CV-029 cases.
- An independent CLI smoke check upgraded a schema 10 fixture to schema 11 and preserved its vault identity, feed entries, and capture receipt. Two concurrent checkpoint writes with the same expected version produced one success and one `CHECKPOINT_CONFLICT`. Editing a new token's purpose or position returned `VALIDATION_ERROR`.
## Audit

No findings; checked CV-029
## Provenance

- evals 2026-12-06T04:37:06.354667Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=161 failing=6 passing=155
- audit 2026-12-06T04:37:26.720745Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T04:45:17.928341Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=161 failing=0 passing=161

