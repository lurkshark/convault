---
module: context-vault
---

## Motivation

A planner needs to know which policy and evidence produced a decision and which reminders still need attention.

## Interface

Expose record_review and bounded list_reviews through checked ctx and direct dispatch using the signatures and decision shapes in handoff/examples/README.md and contracts/context_api.pyi. Validate local exact Concern, input and Goal refs, rationale, decision-specific fields and superseded IDs. Preserve historical or paused Concern reasoning under its actual revision. Store host attribution and time. Filter by Concern, considered input and an inclusive due_before timestamp. A later decision mentioning the same inputs does not clear a deferral unless it names the prior fact. Show multiple inputs and resulting Goals and two Concerns deciding differently about the same input. For newly created motivated Goals require current active Concern refs, retaining original work-key replay. Verify competing active Assessments, exact historical basis, predecessor-only supersession and retraction without mutating work using existing item operations.

## Added

### new:record-concern-reviews
A planner MUST be able to record and retrieve immutable decisions scoped to the exact Concern, considered inputs and resulting Goals. A deferred reminder becomes due by time alone and clears only upon explicit same-Concern supersession. Historical decisions stay discoverable. Review bookkeeping never changes the semantic feed.

## Modified

## Removed

## Decisions
