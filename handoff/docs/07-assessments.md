# 07 — First-class assessments

This chapter records the proposed v0.2 refinement: add **assessment** as a seventh item kind. It is a recommendation incorporated into the revised draft, not a claim that the user separately approved every field and lifecycle rule below.

## Purpose

An assessment is an attributed interpretation of specified inputs: a hypothesis, diagnosis, synthesis, comparison, or evaluation. It records what an agent or person concludes, the material on which that conclusion rests, and relevant uncertainty.

This gives the orientation part of the workflow a durable representation. An assessment can exist before a goal is selected, inform several goals, and remain useful after tasks finish. For example, “these customer reports and error events appear to share a retry-path defect” can support triage, prioritization, and several work plans without being copied into each one.

Observation and assessment retain different meanings. An observation preserves a captured event, code excerpt, message, or tool result. An assessment explains what those captures suggest. Creating an assessment does not make its conclusion independently verified, authorize an action, or alter the originating evidence.

## Minimal record

Reuse the common item envelope: ID, kind, title, summary, body, tags, actor/time metadata, semantic and content revisions, lifecycle state, and typed links. The assessment payload adds:

| Field | Requirement and meaning |
| --- | --- |
| `conclusion` | Required nonempty statement of the interpretation or evaluation |
| `scope` | String, default empty; circumstances or subject to which the conclusion applies |
| `uncertainty` | String, default empty; limitations, assumptions, contrary evidence, or unanswered questions |
| `basis_note` | String, default empty; required nonempty when no basis references exist |

The body provides a concise explanation. It can discuss evidence, alternatives, and implications without imposing a prescribed reasoning template or requiring an internal thought log. An empty uncertainty field means no uncertainty was recorded; it is not a claim of certainty.

Use optional tags such as `hypothesis`, `diagnosis`, `synthesis`, or `evaluation`. These describe usage without introducing subtypes with different behavior. The first version needs no numerical confidence score, scoring algorithm, or formal hypothesis-testing workflow.

## One canonical representation of the basis

The basis consists of shared typed links with relation `based_on`. Each link contains an exact `target_id` and `target_revision`. `create_assessment` accepts basis references as an ergonomic input and stores them as those links. There is no second `payload.basis` list to synchronize.

Typical targets are observations and earlier assessments. A basis may reference any existing record revision when that is useful, including a completed task or a goal whose outcome is being evaluated. Such references remain attributed inputs. An assessment based on a concern or guardrail does not inherit authority to rewrite or override it.

An assessment with no basis is permitted when `basis_note` explains the limitation, such as “Working assumption to investigate; no supporting capture has been recorded.” Retrieval should make this absence visible. Do not require an agent to invent evidence to satisfy a nonempty-reference constraint. Reading a record also does not automatically add it to the basis: the agent explicitly identifies the material supporting its conclusion.

Resolve references within the selected vault and validate that the exact revisions exist. Preserve them through edits and export. Looking up a pinned reference reconstructs the historical input; it must not silently follow the latest revision or a replacement assessment.

## Relationships to goals and tasks

Other records use `informed_by` links to reference assessments. A goal still carries a concise `rationale`, and a task result still summarizes what happened. Goal completion records an `evaluation` against its acceptance criteria. These fields can refer to a substantial assessment without duplicating its whole explanation.

There is no requirement to create an assessment for every task, transition, or sentence of rationale. Inline explanations are appropriate for small local decisions. A separate assessment becomes useful when the interpretation is substantial, reusable, contested, or likely to evolve independently of its consuming work.

For example, an investigation task can produce raw test output as an observation, a diagnosis as an assessment, and a short result saying which evidence and diagnosis were recorded. A planner can use the diagnosis to define a fix goal. The assessment's recommended remedy still requires the planner to choose work under the applicable concerns and guardrails.

## Revisions and competing interpretations

Use revision-checked `update_item` operations to improve an assessment addressing the same scoped proposition. Changing its conclusion, explanation, scope, uncertainty, basis note, or `based_on` links is an authored-content change and advances its content revision as well as its semantic revision. Retrieval telemetry and unrelated access do not.

Separate propositions can have separate active records. “The failure is caused by an empty response” and “The failure is caused by request cancellation” may coexist while investigation continues. Recording the second does not automatically invalidate or replace the first.

Each consumer explicitly supplies the assessment revision that informed it, using assessment_refs or a versioned informed_by link. The host does not substitute a newer revision at write time. Subsequent edits preserve what an earlier goal or decision relied on. A task context may show both the historical input and a concise indication that a newer assessment version is available, subject to its output budget.

## Lifecycle and supersession

Assessment states are `active`, `superseded`, and `retracted`. Active means retained for current consideration; a tentative hypothesis can be active. It does not mean proven or approved.

`set_assessment_state` requires the assessment's expected revision and a nonempty reason. Superseding also requires a `replacement_id` identifying a different active assessment in the same vault and its `expected_replacement_revision`. Both revisions are checked within the transaction because the successor gains a link. The host checks these conditions and atomically marks the old record superseded, records the reason/history, and links the successor with `supersedes`, and returns both updated records. Assessment supersedes links can only be created through this transition, not through a generic linker. There must not be an interval in which the old record is retired without its intended replacement link.

Retraction records that the author no longer stands behind the interpretation, without requiring a replacement. Both actions preserve the old content and its references. Revival of terminal assessments is deferred; a state change or ordinary edit must not silently reactivate them. New work can use a new assessment with explicit provenance.

Supersession is a deliberate editorial decision, not a consequence of disagreement, popularity, repeated retrieval, or a newer timestamp. Historical links continue to resolve to their recorded versions.

## Changed basis and review

The host can surface mechanical differences between a pinned basis and its current record: a different content revision or a relevant lifecycle change, such as a supporting assessment being retracted. These are direct-basis review signals, not truth judgments. An archived observation also does not become false merely because it is less visible in default discovery.

The initial implementation checks direct basis references only. It does not recursively invalidate dependent assessments, fetch external sources, recompute conclusions, or generate replacement goals. Ordinary basis metadata changes must not masquerade as new substantive evidence. Since an observation preserves a particular capture, discovering that its external source changed requires a new capture or explicit source relationship; reading the vault alone cannot establish it.

Context retrieval should preserve these signals alongside the conclusion and uncertainty. Traversal of supporting records is bounded by depth/count/byte limits and tracks visited `(item_id, revision)` pairs. A self-supporting or repeated traversal must not fill the context window or imply independent corroboration.

## Implementation scope

The new kind uses the existing services for history, search, change feeds, virtual Markdown, and explicit interchange. Add creation, state transitions, link validation, and retrieval of assessment context through that same host boundary. Update the record/API schemas and examples rather than introducing a separate inference engine.

An assessment edit is a semantic change that an external planner may review through the change feed. The tool reports what changed; the calling agent decides whether its plans should change. This keeps the additional type useful from the first release while preserving the application's deterministic role.
