---
module: context-vault
phase: applied
run: 20261206T041648-60c2bf9fcdcfca21f3949764
---

## Motivation

A planner needs to know which policy and evidence produced a decision and which reminders still need attention.

## Interface

Expose record_review and bounded list_reviews through checked ctx and direct dispatch using the signatures and decision shapes in handoff/examples/README.md and contracts/context_api.pyi. Validate local exact Concern, input and Goal refs, rationale, decision-specific fields and superseded IDs. Preserve historical or paused Concern reasoning under its actual revision. Store host attribution and time. Filter by Concern, considered input and an inclusive due_before timestamp. A later decision mentioning the same inputs does not clear a deferral unless it names the prior fact. Show multiple inputs and resulting Goals and two Concerns deciding differently about the same input. For newly created motivated Goals require current active Concern refs, retaining original work-key replay. Verify competing active Assessments, exact historical basis, predecessor-only supersession and retraction without mutating work using existing item operations.

## Added

### CV-028
A planner MUST be able to record and retrieve immutable decisions scoped to the exact Concern, considered inputs and resulting Goals. A deferred reminder becomes due by time alone and clears only upon explicit same-Concern supersession. Historical decisions stay discoverable. Review bookkeeping never changes the semantic feed.

## Modified

## Removed

## Decisions

- Each `list_reviews` item includes `review_id`, the decision payload under `review`, and host attribution in `recorded_by` and `recorded_at`, following the shape used for scan reports.
- An unresolved superseded review ID returns `NOT_FOUND`. A review ID belonging to another local Concern returns `VALIDATION_ERROR`.
- A new Goal that cites a historical or inactive motivating Concern returns `VALIDATION_ERROR`. Receipt replay and reuse of an existing work key still use the original creation intent.
- `record_review` returns the same attributed fact shape as `list_reviews`. Considered refs, Goal refs and superseded review IDs are normalized as sets for storage and receipt matching.
- Review pages follow insertion order. Continuation cursors are bound to the vault epoch and the query filters, with equivalent UTC cutoff spellings sharing the same scope.

## Notes

- `NEXTEST_TEST_THREADS=4 fireweed verify record-concern-reviews` passed the fail-first gate with Monty 1.7.0. All 148 existing evals and the new Assessment lifecycle eval passed. Six CV-028 evals failed because review dispatch returned an unknown-operation error, checked Monty could not resolve `ctx.record_review`, or new Goal creation accepted a stale Concern ref.
- The new cases exercise `VaultStore::dispatch` and checked `cv exec`. The existing public entry points suffice. Implementation can register the review operations in `src/internal/dispatch.rs` and `src/internal/execute.rs`, validate payloads in `src/internal/execute/arguments.rs`, and add review persistence and listing under `src/internal/store/` using the migration and receipt paths in `src/internal/store.rs` and `src/internal/store/capture.rs`. New-Goal validation belongs in `src/internal/store/records.rs` after existing work-key reuse.
- The Rust boundary hook, `cargo fmt --all -- --check`, `cargo clippy --offline --workspace --all-targets -- -D warnings`, and `git diff --check` passed.
- Implementation passed `NEXTEST_TEST_THREADS=4 fireweed verify record-concern-reviews` with all 155 evals. Formatting, Clippy with warnings denied, and the diff check passed.
- A schema 9 upgrade smoke test preserved vault identity, an existing Concern receipt and the semantic feed. After the upgrade a checked CLI call recorded a deferral against the existing Concern and a separate call found it at the inclusive UTC cutoff.
## Audit

No findings; checked CV-028
## Provenance

- evals 2026-12-06T04:24:20.878962Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=155 failing=6 passing=149
- audit 2026-12-06T04:24:47.325088Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T04:31:06.197998Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=155 failing=0 passing=155

