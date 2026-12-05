---
module: runtime
phase: applied
run: 20261205T091541-9806191dc1ebe5bf72fc7142
---

## Motivation

A caller needs reproducible saved programs and bounded evidence through either retrieval interface.

## Interface

Expose the handoff guest signatures for retrieval, checks and procedures, and a Rust run entry point returning execution metadata and commit references. Provide inspectable guest stubs and describe from the dispatch signatures. Use production Monty sessions. Count bytes delivered by host reads to the guest separately from the final serialized guest answer so a caller can measure retrieval cost. Use one host-assigned invocation identity across all of its reads. Both OS and direct readers can start at /index.md. Keep the existing execute and execute_with_receipts interfaces usable by prior callers, including app’s error envelopes.

## Added

### RUN-007
Resolve and pin one compatible procedure revision and hash before execution. Validate args against its saved parameter schema, inject them as data in a fresh Monty session and apply the caller/procedure mode intersection. A top-level exec can call run_procedure under the same invocation budgets and receipt accounting. Reject a procedure calling another procedure. Reports MUST identify the resolved revision and hash, host calls and returned bytes, preserving earlier receipts on failure.

### RUN-008
Guests MUST get bounded search, exact records and revisioned Markdown through direct helpers and the read-only virtual filesystem. Both read paths share vault selection and accounting. Deny writes through virtual files, unsupported OS operations, arbitrary SQL and caller-supplied host metadata. Expose attributed check reporting. describe, catalog discovery and generated or verified stubs must agree with callable signatures, including injected args.

### RUN-009
Provide the six reserved built-ins specified in handoff/docs/04-retrieval-procedures-and-interchange.md with discoverable schemas, modes and pinned source that can be saved verbatim under a user alias. worker.next MUST use the atomic claim and return mandatory guidance. A later brief failure retains its claim receipt and recoverable token. Other aliases return bounded inbox, goal and Assessment briefs, changes and due review results including explicitly stale evidence. Expose a continuation when a filtered scan has further candidates.

## Modified

## Removed

## Decisions

- For `builtin.review_due`, an Observation explicitly reported stale by a `record_check` with scope `freshness` and outcome `contradicted` is due for review. A later confirmed freshness report for that content revision clears the signal. Expose this convention in discovery and keep unrelated check scopes independent.
- `run` and guest `run_procedure` select the current definition. `expected_revision` guards that selection with `REVISION_CONFLICT` naming the alias in `details.item_id`, and a saved procedure calling `run_procedure` gets `CAPABILITY_DENIED` naming the operation.
- Count dispatched guest host operations but exclude import and name lookups. Count raw UTF-8 text and compact JSON structured read responses delivered to the guest separately from the compact JSON size of the final value.
- An oversized Markdown response reports `TEXT_LIMIT_EXCEEDED` with `path` and `max_bytes`. `describe()` lists operation names under `operations` and `describe(topic)` gives their Python declarations under `signature`.
- Both the inbox and due review accept `cursor` and `limit` and return `next_cursor` and `has_more`. The inbox returns `triggers` with `goal_ids` and active `concerns`, while due review also accepts `due_at` and returns `deferred_triggers` and `stale_observations`.


## Notes

- Fireweed accepted the fail-first Monty evals. The catalog regression copies the returned schema and exact source of all six aliases, then executes a user copy with a nullable cursor.
- Worker ownership is asserted via the task claim summary and live claim. A freshness report uses its own request ID. These assertions use the milestone 2 contracts for task ownership and actor-scoped receipts.
- Implement the runtime delegates under src/internal/, including invocation.rs and context.rs.
- All 15 new runtime cases passed with the pinned worker, including copy and run. The same CLI copy request that previously rejected the discovered schema now committed and returned matching source hashes. Full Fireweed implementation verification passed.

## Provenance

- evals 2026-12-05T09:16:21.820894Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=48 failing=15 passing=33
- audit 2026-12-05T09:16:33.396647Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T09:18:03.3794Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=58 failing=0 passing=58

## Audit

No findings; checked RUN-007, RUN-008, RUN-009
