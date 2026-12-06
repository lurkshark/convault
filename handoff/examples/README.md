# Synthetic examples

All IDs, evidence, provider versions, tokens, timestamps, and policies here are illustrative. No external service was contacted by these examples, and no real vault was configured.

records.json contains returned-record fixtures, including all six kinds and one claimed Task. It is not an executable queue import. guidance.json is the separate example guidance surface. intake_report.json and review.json illustrate operational fact shapes. complete_with_evidence.json illustrates one transaction that creates evidence and completes a live Task; its token is explicitly fake.

The five Python files target contracts/context_api.pyi. They import the proposed ctx module and receive args from the caller. They are examples for the future implementation, not commands that can run directly against this package.

- capture.py stores material the agent already retrieved.
- assessment.py stores a reusable interpretation with exact basis.
- plan_goal.py creates/reuses a Goal and Task and records the review in one batch.
- planner_inbox.py retrieves candidates without acknowledging progress.
- worker_next.py claims, checks live ownership, and retrieves context while preserving recoverable claim information on failure.

Use worker_next.py with a fresh request ID for each new poll. A repeated request ID replays the historical result, including a previous empty queue. Check current ownership again immediately before any long-delayed or consequential external action; context retrieval itself can take time. Such checks still cannot provide exactly-once guarantees for unrelated external tools.

A WORK_KEY_CONFLICT requires reading the existing record and deciding how to update it. The planner example intentionally does not fabricate a new key on conflict. Add genuinely new occurrences with explicit occurrence keys.

## Exact operational fields

record_scan(report) accepts source_ref (ItemRef or null), stream (nonempty string), purpose (routine or investigation), parameters (bounded object), outcome (complete/partial/unavailable), coverage (nonempty text), observation_refs (exact Observation refs), optional diagnostic, and optional progress. progress contains expected_progress_revision, cursor_after (opaque string or null), progress_mode (continue/restart/backfill/boundary), and progress_note. New scope has revision 0. Non-continue mode requires a nonempty note; continue requires an already compatible binding. Ad hoc reports with null source_ref have no progress. Unavailable outcomes cannot advance.

record_review(review) accepts concern_ref, input_refs, decision (goals/no_action/defer), goal_refs, rationale, optional review_after, and supersedes_review_ids. All references are exact and validated. goals has at least one Goal; no_action/defer have none; only defer requires/accepts review_after. Superseded fact IDs must exist for that Concern. A later fact clears an older reminder only when explicitly listed, not merely because it mentions the same input.

The initial JSON record schema validates returned records, not these operation payloads. The handoff validator checks example keys/signatures and fixture reference integrity; a real implementation must validate complete request shapes and transactional semantics.

[coordination_brief.json](coordination_brief.json) supplies sample arguments for the installed `coordinator.brief` builtin. The [brief contract](../docs/08-coordination-brief.md) explains how to select pages and resume them.
