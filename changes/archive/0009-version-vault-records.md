---
module: context-vault
phase: applied
run: 20261205T231541-91ffdb4a1b519f6707d74bed
---

## Motivation

Agents need to preserve the evidence, policies and work they actually used and detect competing revisions. A work writer must not be able to rewrite policy.

## Interface

Extend the shared Rust service and typed ctx entry points for create_item, get_item, list_items, list_links, revise_item, set_state, read_guidance and revise_guidance. Follow the 0.4 authored and returned shapes, exact refs, edit boundaries and canonical relationships in handoff/docs/03-api-and-execution.md and handoff/contracts/. Keep each mutation and receipt inside one transaction. Support the initial lifecycle and cancellation transitions needed by M1. Claiming, completion with evaluation, worker coordination, feed pagination and reviews belong to later gates.

Expose direct Rust operation dispatch without a Monty worker so Rust callers can use the same transactional domain and authorization rules as checked ctx calls. Exercise denial at both entry points. Carry existing v3 captures, revisions, events, and receipts forward through a numbered migration. Historical request retries across migration must still recognize the original validated intent. Record initial intent at creation for later work-key comparisons.

## Added

### CV-010
All six kinds MUST round-trip with host-owned metadata, valid kind-specific fields and state, exact refs, and one canonical Markdown body. Reject invalid keys, invalid initial states, edits to immutable capture or work identity and unresolved, foreign or wrong-kind relationships. Historical get_item and read_guidance MUST reconstruct the exact requested versions after edits in other processes. Typed discovery and link reads MUST expose validated relationships, including their exact revisions where specified. Each vault has one versioned guidance document.

### CV-011
Host-bound read, work and policy MUST be independent on the direct service and CLI callbacks. Creating, revising or changing the state of Source and Concern and revising guidance require policy. Other mutations require work and inspection requires read. Concurrent writers with one expected revision permit only one distinct edit. A stale no-op fails, while a valid no-op creates only a successful changed=false receipt without changing the revision, timestamp or event stream.

## Modified

## Removed

## Decisions

- `VaultStore::dispatch` accepts an operation name as spelled in `ctx` and a JSON object of named arguments, with actor and grants supplied separately by the host. It returns the same domain envelope as `ctx` and uses `ExecutionFailure` for host or commit failures.
- `list_items` returns current records in `items`. `list_links` accepts `inbound`, `outbound`, or `both` and returns edges in `items` with the canonical field name as `relation`, an exact `source_ref`, and a `target_ref`, plus `target_id` for current-identity edges.
- Missing local relationship targets return `NOT_FOUND`. Malformed, foreign, or wrong-kind references, cross-Goal dependencies, and dependency cycles return `VALIDATION_ERROR`.
- The numbered migration for versioned records is schema 4.

## Notes

- With Monty 1.7.0, the baseline passed all 57 existing evals. The new cases cover six-kind round trips, historical items and guidance, relationship validation and discovery, edit and lifecycle limits, v3 migration and replay, independent grants on both entry points, and concurrent revisions and no-op receipts.
- `fireweed verify changes/0009-version-vault-records.md` passed the evals gate with all 57 existing evals passing and all 10 new evals failing on the current implementation. CV-010 reached the schema assertion after verifying legacy history, events, and receipt replay and found schema 3 instead of 4. CV-011 saw `VALIDATION_ERROR` where a work-only Source creation required `CAPABILITY_DENIED`, reached the direct dispatch stub, and encountered a missing `revise_item` callback in the two-process test.
- The v3 fixture includes a syntactically valid but unresolved `related_to` ID, which v3 accepted. The migration eval checks exact history and replays that legacy intent before replacing the unresolved link with a valid edit. Existing v1/v2 upgrade evals retain their original coverage while allowing a later schema, and the new migration eval checks that upgraded and fresh vaults both use schema 4.
- Implementation can replace the direct dispatch stub in `src/internal/dispatch.rs`, extend shared dispatch, guest signatures and argument handling in `src/internal/execute.rs` and `src/internal/execute/arguments.rs`, and add migration, historical storage, and creation intent in `src/internal/store.rs` and `src/internal/store/capture.rs` or new private store modules. These files are in the disposable zone.
## Audit

No findings; checked CV-010, CV-011
## Provenance

- evals 2026-12-05T23:25:26.621846Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=67 failing=10 passing=57
- audit 2026-12-05T23:25:49.042983Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T23:35:25.256969Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=67 failing=0 passing=67

