---
module: context-vault
phase: applied
run: 20261205T233555-29fc7bf31cb03b29816d483c
---

## Motivation

Independent agents may capture one object through different acquisition recipes or try to create the same intended work. Request IDs alone cannot resolve either case.

## Interface

Use the canonical business identities in handoff/docs/03-api-and-execution.md, independent of actor/request replay. Work creation, lookup_work, typed Source association discovery, and conflict results use the same live transaction and ordinary grant checks. Expose discovery of the unique source_observation semantic event through bounded typed reads or a narrow event read without requiring the M3 feed protocol. Demonstrate contention with synchronized independent processes.

Apply identity rules to records already written through earlier M1 operations, including work that has since been edited. Keep all historical references and receipts recoverable. Verify the durable source_observation event through a typed read, including its Source and Observation.

## Added

### CV-012
Creating an Observation MUST deduplicate by external service, namespace, object type, external ID, selector (default whole), and provider version or unversioned body hash. Conflicting bytes under a fully versioned identity or local capture_key fail with CAPTURE_CONFLICT and existing_ref. A changed selector or provider version is a distinct capture. Without origin or capture_key only request replay deduplicates. Multiple validated Sources can acquire the same capture while preserving its original bytes, revision and attribution. Each previously absent Source–Observation association emits exactly one discoverable semantic event; repeated acquisition adds none.

### CV-013
Concurrent planners MUST converge on one Goal per vault work key and one Task per owning Goal and work key. Reuse compares normalized original creation intent including authored fields, sets, defaults, relationships, state and scope. A match returns current work without overwriting later edits. Different intent returns WORK_KEY_CONFLICT with the existing exact ref. Terminal work retains its key, freezes its definition and cannot reopen. A terminal Goal rejects new Tasks. Existing work is discoverable through lookup_work.

## Modified

## Removed

## Decisions

- The bounded `changes` read exposes `source_observation` events with the handoff's `source_id`, exact `source_ref`, and exact `observation_ref`. An empty-filter read can start after a sequence number and use a page limit without a continuation cursor.
- `lookup_work` returns the current `{item, ref}` in its read envelope, using the same exact ref shape as `get_item`.
- When earlier writes produced duplicate identities, future creates and work lookups resolve to the earliest committed item. Earlier IDs, revisions, and receipts stay recoverable.
- Upgrading to schema 5 appends one association event for each validated original Source reference, preserving the original event sequence numbers and receipt values.

## Notes

- `fireweed verify converge-vault-identities` passed the fail-first gate with Monty 1.7.0. The module eval hook ran 80 cases. All 67 existing evals passed, and the 6 CV-012 and 7 CV-013 evals failed on the current implementation. The synchronized CLI contenders both reached their create callbacks and committed duplicates. The conflicting Goal contenders both succeeded. The prior-schema cases recovered old records and receipts before the current code created new IDs, and direct `lookup_work` returned `VALIDATION_ERROR` for an unknown operation.
- The schema 4 fixture was captured from successful `cv init` and `cv exec` operations on the previous implementation. It contains equivalent captures and Goals created by independent actors, edits to both Goals, and an edited Task. The schema 3 fixture also exercises capture identity on an archived Observation. The race harness uses Unix FIFOs and releases both checked CLI create callbacks from one gate.
- The implementation-writable files for identity matching and upgrades are `src/internal/store.rs` and `src/internal/store/records.rs`. Event writes and bounded reads can use `src/internal/store/capture.rs`, and Source and work discovery can use `src/internal/store/discovery.rs`. Wire `lookup_work` and sequence arguments through `src/internal/dispatch.rs`, `src/internal/execute.rs`, and `src/internal/execute/arguments.rs`. The existing public dispatch interface is sufficient to run the evals without a stub.
- Implementation verification passed all 80 evals with Monty 1.7.0, including the synchronized independent CLI races. A separate schema 4 smoke check recovered both exact refs from a backfilled association event, verified Source discovery and repeat acquisition through checked callbacks, and passed SQLite's foreign-key check.
## Provenance

- evals 2026-12-05T23:45:07.421206Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=80 failing=13 passing=67
- audit 2026-12-05T23:45:23.01396Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T23:50:02.602763Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=80 failing=0 passing=80

## Audit

No findings; checked CV-012, CV-013
