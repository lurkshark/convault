# 04 — Retrieval, procedures, and interchange

## Context retrieval

The point of code mode is to let the agent do bounded local computation over context before deciding what to return to its own prompt. Push filtering, pagination, text search, and relationship traversal into host operations. Use Python for composing results and selecting useful details. Loading every record into the guest and filtering there defeats this purpose.

Start with indexed kind/state/source/tag filters, explicit typed relationships, full-text search, and temporal queries. Embeddings and a vector store are optional future extensions; they are not prerequisites for the workflows in the user's examples.

### Progressive disclosure

1. **Discover:** return IDs, titles, summaries, states, source times, and links.
2. **Orient:** return the selected goal/task brief and relevant policies, attempt outcomes, evidence summaries, and unresolved questions.
3. **Inspect:** fetch specific full records or text ranges.

Every page reports whether it is complete and how to continue. A context pack reports included and omitted references, its byte size, and whether evidence is stale, superseded, or only partially captured. A missing item should be distinguishable from an omitted item.

`get_task_context` includes the task, owning goal/outcome/acceptance criteria, active concerns linked to that goal, all active vault guardrails, dependency results, prior attempts, linked evidence summaries, and linked Assessment conclusions with uncertainty and basis references. Preserve an informed_by link's historical revision, while also reporting newer content or retraction/supersession when known. It may include full small observations if the requested budget permits. It does not recursively expand every relationship.

Current guardrails are mandatory in the built-in worker context. If those and the essential task/goal fields alone exceed the budget, return a structured budget error with the minimum required size and a way to fetch them; do not silently omit instructions. A custom script can still choose not to emit the result. Supplying guidance is not enforcement of an external agent's behavior.

Prefer explicit provenance and capture times over a single opaque trust score. A high retrieval count may indicate usefulness, but can also reflect repeated failure to solve a problem. It must not automatically dominate relevance or imply truth.

### Retrieval telemetry

Record content materialization at the host boundary: item ID, semantic revision, invocation, actor, operation, time, and returned range/size when available. Deduplicate aggregate counters per item/revision/invocation. Searching an index and returning a summary is discovery; reading content is materialization. Keep these separate if discovery metrics are collected.

The tool can know what it returned to the Python program. Arbitrary Python can transform, aggregate, or discard that content. A plain print collector cannot reliably establish which original items the model saw or used. Do not label materialization metrics `understood`, `verified`, or `used_in_decision`. Explicit evidence links on a goal/result record an agent's declared use.

Telemetry is stored separately. It does not update `updated_at`, `content_updated_at`, item revisions, evidence freshness, or the ordinary semantic change feed. Stable Markdown renderings omit volatile access counters by default. A `stats` view can show them separately.

An explicit `record_check` operation records a reported recheck. It requires the target content revision, an outcome (`confirmed`, `contradicted`, or `inconclusive`), method, scope, supporting evidence IDs, and a note. The host stamps reporting time and actor. It preserves this as an attributed assertion, not independently proven truth. A check against an older content revision remains history and cannot validate a newer definition.

When re-fetching identical external content, store the actual new tool/check receipt as an observation of that check, then link it in `record_check`. Deduplication of the original source capture does not rewrite its original capture time. Ordinary reads from the vault never count as a recheck. `stale_after` is optional and means “needs review,” not “false.”

## Stored procedures

A procedure is saved source plus a discoverable contract:

| Field | Meaning |
| --- | --- |
| `alias` | Human/agent-friendly invocation name |
| `description` | When to use it and what it returns |
| `parameters` | JSON Schema for an `args` dictionary |
| `code` | Monty-compatible Python source |
| `mode` | Maximum semantic capability mode: read, work, or policy |
| `revision` | Immutable source revision selected for an invocation |
| `api_version` | Required host API version |
| Creator/update metadata | Host-stamped attribution and timestamps |

Parameter values are supplied as data, never interpolated into source. The driver declares the injected `args` variable in its type-check stubs. Record the resolved procedure revision and source hash with each execution. An alias update affects later calls only.

A declared read mode is enforced at every host operation. It permits retrieval telemetry but cannot mutate domain records. A work procedure invoked by a read-only caller receives read-only authority and fails if it attempts mutation. A procedure's author does not confer authority on its caller.

The first version runs each procedure in a fresh session and rejects nested procedure calls. Procedures can define local Python helper functions. Saved code therefore remains reproducible without hidden interpreter globals. API version incompatibility is reported before execution.

### Initial built-ins

| Alias | Mode | Result |
| --- | --- | --- |
| `builtin.inbox` | read | Triggers needing initial/revised triage, active concerns, and existing goal links |
| `builtin.worker.next` | work | One atomic task claim plus its context |
| `builtin.goal.brief` | read | Outcome, criteria, rationale, linked assessments, progress, blockers, evidence, and external results |
| `builtin.assessment.brief` | read | Conclusion, scope, uncertainty, exact basis versions, and direct basis-change signals |
| `builtin.changed` | read | A bounded page of semantic changes after a cursor |
| `builtin.review_due` | read | Due deferred triggers and explicitly stale evidence |

Make “next” unambiguous in documentation: `builtin.worker.next` acquires work. A read-only queue preview uses `peek_next_task`. Procedure source can choose filters or output shape, but it must call the atomic host claim primitive. It must never implement a claim as “list then update.”

For `builtin.worker.next`, claiming and assembling context are separate steps. If retrieval fails after a successful claim, the claim remains committed and its receipt/token is recoverable. The execution envelope must expose that receipt. A retry of the same request returns that attempt; a new poll uses a new request ID. An empty claim is also a successful replayable result, so polling must not reuse its key forever.

Bundled procedures live in a reserved namespace and can be copied to user-owned aliases for customization. Do not let ordinary source ingestion replace a built-in. First release procedures are invoked explicitly; no automatic scheduling or trigger execution engine is required.

## File-like representation

Expose virtual paths such as `/triggers/<id>.md`, `/observations/<id>.md`, `/assessments/<id>.md`, `/concerns/<id>.md`, `/goals/<id>.md`, `/tasks/<id>.md`, and `/guardrails/<id>.md`. Generate `/index.md` and directory indexes for discovery. The host API and virtual OS callback must use the same retrieval and permission logic.

These views are read-only initially. Edits use revision-checked semantic functions. `write_text` can be introduced later as a parser for validated document edits; doing so must not bypass protected metadata, task transitions, or claim checks. Familiar reading and search are sufficient to test the file-oriented ergonomics first.

Do not mount the raw vault directory read-write into Monty. Do not expose the SQLite file, backups, host environment, arbitrary paths, or unrestricted SQL. With a virtual OS callback, deny unsupported operations explicitly and provide no real-filesystem fallback.

## Open Knowledge Format profile

Target **OKF v0.3** as a portable inspection/interchange representation. Its open `type` vocabulary can represent the seven item kinds. It allows producer extensions, and does not prescribe task coordination or a storage engine. The source specification is linked in the research document.

Define an application profile rather than assuming generic OKF consumers understand leases or task status. Use a root `index.md` with `okf_version: "0.3"` and a profile version. Put application fields in one `x-context-vault` mapping:

```yaml
---
type: Task
title: Investigate checkout failure
description: Establish the cause and record supporting evidence.
status: stable
generated:
  by: process:planner
  at: "2026-12-04T18:00:00Z"
x-context-vault:
  profile_version: "0.2"
  id: tsk_example
  workflow_state: ready
  revision: 3
  content_revision: 2
  goal_id: gol_example
  links:
    - relation: evidenced_by
      target: /observations/obs_example.md
---

# Action

Reproduce the reported failure and record a diagnosis or remaining uncertainty.
```

OKF `status` is draft/stable/deprecated knowledge lifecycle. `ready`, `claimed`, and `done` belong in the application extension. `generated.at` reflects meaningful content generation, not last retrieval. OKF `sources[].usage_count` is not this application's retrieval counter. Preserve these distinctions.

Use OKF `sources` for source references and per-claim footnotes where appropriate. Retain source namespace/version/selector/capture metadata in the profile. Typed application relationships are extensions; body Markdown links remain ordinary links. Keep unknown frontmatter extensions through import/re-export when they do not purport to change protected application fields.

### Export semantics

An ordinary export contains items, typed links, source provenance, procedure source/definitions, stable IDs, and a manifest recording profile/schema version, vault origin, and export time. It omits live claim tokens, active ownership, request receipts, retrieval logs, and internal database paths. It may summarize historical attempts without exporting authority-bearing tokens.

Versioned relationships must remain reproducible. Include the exact historical snapshots needed by exported based_on/informed_by links, including the referenced versions of supporting Assessments, rather than substituting current content. A profile may place these read-only snapshots under `/history/<id>/<revision>.md` and list their origin versions and hashes in the manifest. Resolve the required versioned-reference closure with visited-version tracking and explicit size limits. Exceeding a limit fails clearly unless the caller explicitly requested a partial export. Historical snapshots exclude live claims, approvals, and execution receipts. If an export is intentionally partial, list unresolved references in the manifest; import-plan must resolve them against the destination or report them as blocking conflicts before accepting the affected records. It must never silently rewrite a pinned reference to latest. The small bundled fixture needs no extra history because every reference targets its included revision 1 snapshot.

A task that was claimed is represented as a snapshot of its state with `import_requires_review=true`. On import into a new vault it becomes blocked with reason “Imported work requires reconciliation”; it must not silently resume a possibly completed external action. Ready/blocked/done/cancelled states can be preserved as imported historical/work assertions after validation. Imported completion is an assertion from another bundle, not a new authenticated execution.

An export is not a full operational backup. Use the backup command to preserve the database history, then invalidate live ownership on restore.

### Import semantics

Use an explicit `import-plan` / `import-apply` workflow, not background bidirectional synchronization. The plan is a concrete report of creates, revision-checked updates, conflicts, and protected fields that will be ignored or rejected. It is a reviewable local operation, not a mandatory human approval gate; a properly authorized caller can apply it directly.

For same-vault edited exports, compare the manifest/base revision with current revisions. Apply authored-content changes only. Do not accept arbitrary workflow transitions, timestamps, counters, tokens, or policy authority from frontmatter. Use dedicated commands for those changes. Any policy record update still requires `policy` capability. Imports must run through the same validation rules as the API.

For a new vault, generate new vault/epoch identity and host creation metadata while preserving original IDs only within the new namespace. Preserve origin metadata under provenance. Do not turn imported actor strings or OKF trust tiers into authenticated authority. Policy records remain staged in the import plan unless an invocation with policy capability explicitly adopts them; they are not active policy merely because they appeared in a bundle. Imported procedures are saved source and require explicit invocation under the caller's capabilities; import never executes them.

New-vault import builds an explicit map from `(origin_vault, item_id, revision)` to destination item/revision records, including required historical snapshots. Rewrite versioned links through that map only after validating the represented content. Preserve original IDs/revisions/actors as provenance while applying host-owned import metadata; imported history is attributed source material, not authenticated local execution. Any unresolved or inconsistent version mapping is an import conflict.

Make the planned input snapshot immutable by recording file hashes, plan version, destination vault/epoch, and expected revisions. Apply verifies all of these. A changed file or revision yields a conflict requiring a new plan. Atomic apply is bounded; for larger bundles, partition into explicit batches and report partial progress with resumable request IDs. Reject path traversal, escaping links used as file inputs, symlinks, and duplicate IDs.

## Long-lived context

Keep completed goals discoverable through links and search; their result summaries are reusable organizational knowledge. Default working views should emphasize active work, while still retrieving relevant prior conclusions with provenance. Archive deliberately rather than deleting every completed item or injecting all historical content into each task.

Summary generation belongs to an agent. Reusable synthesis and interpretation live in Assessment records with versioned based_on links. They preserve original evidence and do not inherit verification or instruction authority from their sources. Short goal rationale and task result summaries remain inline; substantial analysis is linked rather than maintained as a second editable copy. Assessment context checks direct basis content revisions and relevant lifecycle changes on retrieval. It does not recursively invalidate conclusions, fetch external sources, or create new work automatically. See docs/07-assessments.md.
