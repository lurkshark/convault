---
module: vault
set:
  interface: [src/lib.rs, src/records.rs, src/planning.rs]
---

## Motivation

A Sentry event can support several interpretations or goals. Independent planners need to agree on the same work without losing the original basis for their decisions.

## Interface

Extend the vault operations for ingest_trigger, create_assessment, create_policy_item, update_policy_item, ensure_goal, ensure_task, record_triage, update_item, read_item and list_items. Use the inputs and plain-record results in the v0.2 contracts and sentry_planner.py. Validate inputs before writing. Keep storage and domain rules in separate private parts of the package. Every operation uses the selected vault and invocation actor/mode.

The retained Rust boundary accepts operation-specific typed arguments and returns typed records, ensure/ingest results and pages. Use the existing SourceRef and keep revision references, required fields, modes and policy kinds explicit in Rust types. Keep serde support for guest conversion. Only inherently open-ended fields (such as scope, patches and historical receipt payloads) need JSON values. Preserve callers of the existing typed Observation API. Declare public types in lib.rs or the retained records.rs and planning.rs files. A generic JSON dispatcher is not a substitute for this interface.

## Added

### new:episode-ingest
Ingest MUST atomically capture an immutable Observation and create or reuse the Trigger identified by the four-part source and episode key. New evidence is linked once, while a reopened episode can reuse the capture under a distinct Trigger. Capture conflicts roll the whole operation back. Return trigger and observation.

### new:policy-authority
Only policy mode MUST be able to create or revise concerns and guardrails. Both have active state, instruction, scope and host-owned metadata. Reject generic edits that bypass policy, rewrite Observation content or forge host fields. Work can use the policies in its records.

### new:assessment-basis
An Assessment MUST be creatable before any goal with a conclusion, explanation, uncertainty, scope and canonical based_on links to exact existing local revisions. Empty basis requires a nonblank basis_note. Competing active hypotheses with different IDs can coexist. Preserve each historical record version from its creation. An optimistic edit validates its expected revision and advances authored freshness and revisions. Historical reads return the original version after edits.

### new:business-key-planning
ensure_goal MUST uniquely identify work by vault and business key. ensure_task MUST identify work by owning goal and task key. Repeating an ensure returns item, created and definition_matches without overwriting the original or adding a duplicate. Compare the normalized supplied definition, including ordered criteria, evidence, policies, triggers and pinned Assessment inputs. Validate kind, revision and local ownership of references. Distinct goals may share evidence or a Trigger.

### new:explicit-triage
record_triage MUST record the disposition, rationale, exact reviewed evidence and any linked goals after checking the trigger revision. Reject evidence outside the trigger. Linked triage preserves its open episode, including when a task later finishes. Return the updated trigger.

### new:atomic-planner-history
Each planner write MUST commit its affected records, semantic revisions and changes together with its actor-scoped request receipt. Replay precedes current revision checks. Reusing a successful ID for a different operation or with reordered acceptance criteria MUST conflict. Preserve array order in the canonical argument hash. Another actor has an independent namespace. Reads and repeated ensures with new request IDs preserve content revisions and freshness. list_items returns selected-vault summaries filtered by kind/state/goal with a bounded limit.

## Modified

## Removed

## Decisions
