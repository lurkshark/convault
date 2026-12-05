---
module: vault
phase: applied
run: 20261205T040619-a862003c6b3ff6f79580b7cb
set:
    interface:
        - src/lib.rs
        - src/records.rs
        - src/planning.rs
---

## Motivation

A Sentry event can support several interpretations or goals. Independent planners need to agree on the same work without losing the original basis for their decisions.

## Interface

Extend the vault operations for ingest_trigger, create_assessment, create_policy_item, update_policy_item, ensure_goal, ensure_task, record_triage, update_item, read_item and list_items. Use the inputs and plain-record results in the v0.2 contracts and sentry_planner.py. Validate inputs before writing. Keep storage and domain rules in separate private parts of the package. Every operation uses the selected vault and invocation actor/mode.

The retained Rust boundary accepts operation-specific typed arguments and returns typed records, ensure/ingest results and pages. Use the existing SourceRef and keep revision references, required fields, modes and policy kinds explicit in Rust types. Keep serde support for guest conversion. Only inherently open-ended fields (such as scope, patches and historical receipt payloads) need JSON values. Preserve callers of the existing typed Observation API. Declare public types in lib.rs or the retained records.rs and planning.rs files. A generic JSON dispatcher is not a substitute for this interface.

## Added

### VLT-006
Ingest MUST atomically capture an immutable Observation and create or reuse the Trigger identified by the four-part source and episode key. New evidence is linked once, while a reopened episode can reuse the capture under a distinct Trigger. Capture conflicts roll the whole operation back. Return trigger and observation.

### VLT-007
Only policy mode MUST be able to create or revise concerns and guardrails. Both have active state, instruction, scope and host-owned metadata. Reject generic edits that bypass policy, rewrite Observation content or forge host fields. Work can use the policies in its records.

### VLT-008
An Assessment MUST be creatable before any goal with a conclusion, explanation, uncertainty, scope and canonical based_on links to exact existing local revisions. Empty basis requires a nonblank basis_note. Competing active hypotheses with different IDs can coexist. Preserve each historical record version from its creation. An optimistic edit validates its expected revision and advances authored freshness and revisions. Historical reads return the original version after edits.

### VLT-009
ensure_goal MUST uniquely identify work by vault and business key. ensure_task MUST identify work by owning goal and task key. Repeating an ensure returns item, created and definition_matches without overwriting the original or adding a duplicate. Compare the normalized supplied definition, including ordered criteria, evidence, policies, triggers and pinned Assessment inputs. Validate kind, revision and local ownership of references. Distinct goals may share evidence or a Trigger.

### VLT-010
record_triage MUST record the disposition, rationale, exact reviewed evidence and any linked goals after checking the trigger revision. Reject evidence outside the trigger. Linked triage preserves its open episode. Return the updated trigger.

### VLT-011
Each planner write MUST commit its affected records, semantic revisions and changes together with its actor-scoped request receipt. Replay precedes current revision checks. Reusing a successful ID for a different operation or with reordered acceptance criteria MUST conflict. Preserve array order in the canonical argument hash. Another actor has an independent namespace. Reads and repeated ensures with new request IDs preserve content revisions and freshness. list_items returns selected-vault summaries filtered by kind/state/goal with a bounded limit.

## Modified

## Removed

## Decisions

- The cross-kind v0.2 read and receipt operations are exposed to Rust as
  `read_record` and `get_request_receipt`. The original Observation-specific
  `read_item` and `get_receipt` signatures are retained.
- Optimistic write conflicts report the item ID, expected revision and current
  revision in `VaultError::RevisionConflict`.
- An item listing accepts a limit from 1 to 200, defaults to 50 and reports
  `ValidationError { field: "limit" }` for an out-of-range limit.
- The typed `changes` read exposes record IDs, kinds and semantic revisions for
  checking publication of planner writes and preservation of history.
- Ensure compares against the current stored definition. ID-only inputs match
  by identity and explicit Assessment inputs also match by revision.
- Ingesting new evidence and recording triage advance a Trigger's semantic
  revision while preserving its authored content freshness.

## Notes

- `cargo test --offline -p vault --no-fail-fast` compiled and ran 25 evals.
  The 13 existing evals passed. All 12 new evals failed as expected against
  the planner stubs. VLT-006 failed on ingest and capture conflict, VLT-007
  on policy authorization, VLT-008 on Assessment creation and basis
  validation, VLT-009 on goal ensure, VLT-010 on triage lookup, and VLT-011
  on planner persistence setup and listing.
- `fireweed verify plan-work-from-evidence` passed the evals phase.
- VLT-006 through VLT-011 exercise the retained vault interface. Fit the planner
  domain rules and reference validation into the implementation-writable
  `packages/vault/src/internal/planner.rs` and other private
  `packages/vault/src/internal/` files. Use the existing
  `packages/vault/src/internal.rs` for schema setup and connection ownership and
  `packages/vault/src/internal/observation.rs` for capture and receipt reuse.
- VLT-010 checks that linked triage keeps an episode open, including after a
  new capture. The task completion operation enters the public interface in
  `claim-and-evaluate-work`, whose completion spec covers preserving the
  external episode.
- An offline smoke probe passed migration of an existing Observation and
  its receipt, a filtered change scan across a fixed high-water mark, and
  an Assessment basis edit with exact historical reads.
- Implementation verification passed all 25 vault, 10 runtime, and 4 app
  evals through `fireweed verify plan-work-from-evidence`.
## Audit

No findings; checked VLT-006, VLT-007, VLT-008, VLT-009, VLT-010, VLT-011
## Provenance

- evals 2026-12-05T04:20:21.772287Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=25 failing=12 passing=13
- audit 2026-12-05T04:22:04.266299Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T04:30:36.631273Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=39 failing=0 passing=39

