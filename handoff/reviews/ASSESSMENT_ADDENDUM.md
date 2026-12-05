# Assessment extension: design review and validation addendum

Date: 2026-12-04. Scope: the proposed draft 0.2 extension adding `assessment` as the seventh item kind. This addendum updates the Assessment-related conclusions and fixture counts in the historical draft 0.1 reports; it does not retroactively expand their executed test coverage.

## Disposition and review scope

**The revised package is suitable as an implementation handoff draft. No unresolved blocking inconsistency was found in the Assessment extension after the corrections recorded below.** The extension remains a design and contract proposal, with a synthetic runtime compatibility example. A production Assessment service has not been implemented or validated.

The reviewer is separate from the agent integrating the package, and authored `docs/07-assessments.md`. Accordingly, this is an integration review with independent fixture checks, not a wholly independent review of that chapter's authorship. The review covered the integrated model, API contract and type stub, Assessment chapter, retrieval and interchange rules, seven-kind record fixture, completion batch fixture, Markdown bundle, and runtime compatibility scope. The parent integration agent and runtime research agent supplied the final real-Monty execution results identified below.

The seventh kind is a useful addition for the stated workflow: a reusable interpretation can exist before a goal, inform several goals, or explain completed work. Observation continues to represent captured material, while an Assessment represents an attributed conclusion about material. Short goal rationale, task results, and goal evaluations remain inline; creating an Assessment is not mandatory at every transition. These are recommended draft defaults, not a claim that the user individually confirmed every detailed rule.

## Integrated semantics reviewed

The minimal Assessment adds `conclusion`, `scope`, `uncertainty`, and `basis_note` to the shared record envelope. Its concise body explains the conclusion. Canonical supporting references are exact-version `based_on` links; there is no second `payload.basis` collection to synchronize. Empty basis is allowed only with an explicit explanatory note. Empty uncertainty means unspecified uncertainty, rather than certainty.

Consumers declare the Assessment revision they actually used through `assessment_refs` or an exact-version `informed_by` link. Inputs may include observations, earlier Assessments, or other existing record revisions. Their content remains attributed input and never becomes instruction authority through an Assessment. A tag may distinguish a hypothesis, diagnosis, or synthesis without adding a required subtype enum or unsupported confidence score.

States are `active`, `superseded`, and `retracted`. Active does not mean proven. Revision-checked edits can refine the same scoped proposition; competing propositions may coexist. Supersession is explicit and atomic. Retrieval reports direct-basis content or relevant lifecycle changes without automatically declaring the conclusion false, recursively invalidating downstream work, fetching external sources, or replanning.

## Findings corrected during integration

| Finding | Correction verified in the draft |
| --- | --- |
| Basis could drift between a payload array and the shared relationship representation. | `create_assessment` accepts basis references as input but stores only canonical `based_on` links. The runtime callback fixture now returns this same canonical shape. |
| A minimal evidence requirement could encourage invented citations for an early hypothesis. | No-basis Assessments are permitted with a nonempty `basis_note`; retrieval exposes the absence of recorded support. |
| Append-only relationship operations would leave no clear way to repair a mistaken basis. | An active Assessment can replace its basis through `update_item`'s validated `basis` input patch. Basis changes advance content revision and preserve prior versions. |
| Optional consumer IDs could resolve to a newer Assessment version than the agent actually read. | Goal creation, task completion, and goal completion accept explicit `assessment_refs` containing item ID and revision. The host must not substitute current content. |
| Supersession changes both the old Assessment and its successor. | `set_assessment_state` requires both `expected_revision` and `expected_replacement_revision` for supersession, validates both in one transaction, creates the successor's link, and returns both updated records. |
| Generic linking could bypass lifecycle or content-change rules. | `based_on` requires an active Assessment origin and a pinned target; `informed_by` requires an Assessment target and pinned version. Assessment `supersedes` links are reserved to the lifecycle operation. |
| The prior inline field name `assessment` could be confused with the new kind. | Draft 0.2 names goal justification `rationale` and the goal completion verdict `evaluation`; concise inline use remains supported. |
| Export of current records alone could lose the exact evidence underlying a conclusion. | Interchange includes necessary referenced historical snapshots, bounded version-aware closure, and explicit failure or requested partial-export reporting. Import resolves or rejects missing references and maps origin versions to destination versions without silently choosing latest. Imported snapshots carry provenance and no restored live claims, approvals, or execution receipts. |

## Validation performed for draft 0.2

The reviewer independently executed the static and fixture checks below. The integration agent also reported matching fixture checks.

| Check | Observed result and limit |
| --- | --- |
| Record and batch schema meta-validation | Both Draft 2020-12 schemas passed meta-validation. |
| Record instances | All seven kinds passed their schema with date-time format checking. |
| Internal record references | All fixture target IDs exist and exact target revisions resolve. The Assessment payload contains no duplicate basis array. |
| Observation integrity | The recorded body hash still matches its unchanged body. |
| Four Assessment shape cases | Empty basis with empty note was rejected; a nonempty note allowed unsupported interpretation; state `proven` was rejected; a basis link without `target_revision` was rejected. |
| Atomic completion example | The existing batch fixture passed its schema. This is envelope validation, not execution of the proposed batch service. |
| Markdown interchange fixture | All eight manifest entries passed hash, frontmatter, and internal-target checks. Every included record is revision 1; this does not exercise historical export/import mapping. |
| Python syntax | All nine supplied `.py` and `.pyi` sources parsed successfully. |

The runtime research agent and integration agent reported a final compatibility run on **real Monty 1.7.0: four distinct guest examples in six fresh sessions passed**, using the updated API stub. The Assessment example reads the pinned observation revision 1 on both invocations, creates once, and replays the same request. The Sentry planner replay remains covered. The final Assessment callback uses the canonical payload and `based_on` links rather than a flat, duplicate basis representation.

That harness uses synthetic host callbacks. It establishes that the supplied guest sources and declared interface work across the tested Monty boundary; it does not establish production storage, lifecycle, authorization, or concurrency behavior for Assessments.

The **10 SQLite tests and nine grouped Monty smoke checks** in the draft 0.1 validation report remain historical evidence for that earlier scope. They were not rerun or expanded as part of this Assessment addendum. Their results must not be described as seven-kind semantic coverage.

## Remaining implementation verification

Production work should exercise pinned reads and consumer links; revision-checked basis replacement; content-revision and telemetry separation; atomic supersession with a conflict on either record; generic link and permission routes; and preservation of exact historical inputs across export/import, including bounded and unresolved-reference cases. These belong in the implementation acceptance work, alongside the existing CLI and worker coordination milestones.

No new scheduler, truth-maintenance engine, confidence calibration system, mandatory thought log, or external-action enforcement is required by this extension. The additional kind fits the existing deterministic context service and leaves interpretation and replanning with the calling agents.
