# 01 — Product and domain model

## Product objective

Give an agent a durable, inspectable context layer that supports repeated observation, interpretation, planning, and action. The agent can batch local queries and updates in Python and return only the context needed for its next decision. New agents can reconstruct the rationale for current work without depending on another agent's conversation or interpreter memory.

OODA is a guide to the information flow. Do not impose a global Observe/Orient/Decide/Act state machine on a vault. Different goals can be at different stages, and a task can produce evidence that changes a plan.

The application stores facts about what was captured, decided, attempted, and reported. It does not decide whether an arbitrary claim is true, interpret every natural-language guardrail, or generate goals without a calling agent.

## Seven item kinds

| Kind | Meaning | Essential content | Typical lifecycle |
| --- | --- | --- | --- |
| Trigger | A reason to consider taking action | Source identity, episode key, linked capture(s), triage disposition and rationale | open, deferred, addressed, dismissed |
| Observation | An immutable capture of evidence | Captured text, source/version/locator, capture time when known, content hash | recorded, archived |
| Assessment | An attributed interpretation, hypothesis, diagnosis, or synthesis | Conclusion, concise explanation, versioned basis, scope, uncertainty | active, superseded, retracted |
| Concern | A standing priority or operating intent supplied by the user | Natural-language instruction, scope hints, priority, provenance | active, paused, retired |
| Goal | A finite desired outcome | Outcome, acceptance criteria, short rationale, supporting assessment/evidence references | active, paused, achieved, abandoned |
| Task | A discrete action in service of one goal | Action, expected result, dependencies, capability hints, attempt history | ready, claimed, blocked, done, cancelled |
| Guardrail | Guidance about the agent's latitude | Natural-language instruction, scope, provenance, revision | active, retired |

States above are the proposed application vocabulary. They are not OKF's knowledge-lifecycle vocabulary.

### Triggers and observations

A Slack message can be both evidence and a reason to act. Capture its content once as an observation, then point a trigger at it. `ingest_trigger` makes this ergonomic and atomic. Trigger disposition can change while the captured message remains unchanged.

Maintain separate identities:

- **Source identity:** service + account/workspace namespace + object type + provider ID. A display URL alone is not a sufficient dedupe key.
- **Source version:** provider revision when available; otherwise an exact captured-content hash. It distinguishes captures of an evolving object.
- **Capture selector:** the excerpt boundaries or projection, such as a file's line range or a log query and time window. Several captures can legitimately share the same source version.
- **Episode key:** caller-chosen identity for the actionable occurrence. An issue reopening may be a new episode of the same source object.
- **Request ID:** caller-chosen identity of one mutation attempt. It handles uncertain retries; it is not the source or episode identity.

Deduplicate evidence by source identity, source version, and capture selector, checking the captured body hash. Reingesting that identical capture and episode returns existing records. Distinct selectors can produce distinct observations of the same source version. Reusing the exact source/version/selector identity with a different body is a conflict to inspect, not an overwrite. When no provider version exists, the payload hash participates in the version identity. A newer capture can be linked to the existing episode; this does not itself create another goal. Reopening or creating another episode is explicit. The application does not infer Sentry or Linear lifecycle semantics from arbitrary text.

For triage, record the reviewed observation IDs/versions and the linked goals or defer/dismiss rationale. An open trigger can already be triaged into an active goal. Its remaining openness must not cause a planner to create the goal again. A later capture leaves a visible difference between the evidence last triaged and the evidence now available.

`deferred` requires a reason and may include a `review_after` instant. A due-review query returns deferred items when that instant passes. It does not spawn agents. `addressed` means the agent explicitly decided its associated obligation has been handled; `dismissed` means it explicitly decided no work should be pursued. Both require a rationale. Neither edits the originating external object.

### Observations and interpretations

An observation is what was captured: a log excerpt, a code fragment at a commit, a message, test output, or a provider receipt. Record excerpt boundaries and whether the capture is partial. A repository code observation should identify the commit and path whenever known.

Store substantial or reusable interpretations in an **Assessment**. For example, “these three reports probably share a root cause” is an inference, even if all three reports are authentic. The Assessment cites the captured reports and states the remaining uncertainty. Goals and task results can link to it while retaining short rationale/result summaries of their own. Do not encode an inference as raw externally observed fact or require a separate Assessment for every small decision.

Observation body, source identity/version, and original capture metadata are immutable. An interpretation or synthesis can evolve as a revisioned Assessment. A corrected or newer capture is another observation, optionally linked with `supersedes`. Archiving affects discovery, not the original payload. Explicit destructive removal can be a later administrative feature; it is not ordinary task completion.

### Assessments

An Assessment can exist before any goal, inform several goals/tasks, and remain useful after they finish. Its payload contains a conclusion, scope, uncertainty, and an optional basis note. The common body contains a concise explanation. Canonical `based_on` links pin the exact record revisions used; do not duplicate those links inside the payload. Most bases are observations and earlier assessments, but a prior work record can also be an explicit input.

An empty basis is allowed only with a note explaining that the assessment is an unsupported assumption or that evidence has not yet been captured. Empty uncertainty means unspecified, not certainty. Use optional tags for hypothesis, diagnosis, or synthesis; no subtype hierarchy or numeric confidence score is required.

Revise an evolving interpretation using optimistic concurrency and preserve older revisions. Separate competing interpretations can remain active. Supersession or retraction is explicit. Changes to the basis contribute to an assessment's content revision. Direct basis changes and retractions are surfaced as reasons for review; the host does not decide whether a conclusion is false or replan work automatically. See docs/07-assessments.md for the full contract.

### Concerns and goals

A concern describes recurring intent, such as investigating Sentry issues and producing draft fixes. A goal instantiates that intent in a particular situation and describes an observable outcome. A concern can support many goals. A goal may reference several concerns and triggers.

Goals may also arise from proactive review under a concern or an explicit user request. Do not require a fabricated external trigger. The goal still records its rationale and origin.

A goal needs acceptance criteria written so an agent can assess the result. “Understand ticket” is vague; “Record a supported diagnosis, a proposed remedy, and any unanswered questions” is assessable. A later fix can be the same goal if its outcome was already defined, or a related goal if the intended deliverable changes materially.

Goal completion is explicit: `finish_goal` records an acceptance-criteria `evaluation` and evidence/artifact references, optionally citing an Assessment. It does not require a separate Assessment or a human approval by default. Open tasks must be finished or explicitly cancelled in the same bounded batch before a goal becomes achieved or abandoned. Cancellation preserves attempts and reports.

For the first version, each task has one owning goal; several goals may link to the same observation or external artifact. This keeps task ownership and cancellation clear. Cross-goal task dependencies are deferred; use goal links and planner-created follow-up tasks instead.

### Tasks and attempts

`ready` means available for eligibility evaluation, not necessarily immediately claimable. Dependencies, `not_before`, required capabilities, and an active owning goal determine eligibility. Avoid a second stored boolean that can disagree with these conditions.

Failures are outcomes of attempts. A task can be returned to ready, blocked with a reason, or cancelled deliberately. Do not create a new task for each transient retry. Successful attempts record a concise result, evidence references, external artifact references, and any remaining questions.

A worker can discover more work. It can add observations and propose or create follow-up tasks in the same goal according to the caller's capabilities. Finishing its task does not imply that every follow-up is finished.

Dependencies must point to tasks in the same goal, must be acyclic, and are satisfied only by `done` predecessors. Cancelling a predecessor does not silently satisfy it. A planner must revise the dependent plan explicitly.

### Guardrails and instruction authority

For this release, active guardrails in the selected vault apply to its work. Scope fields are advisory hints and retrieval aids; workers receive all active vault guardrails. Avoid a natural-language policy engine or automatic exception inference.

Concern and guardrail changes require the host's `policy` capability. The runner may grant this for a user-authorized authoring request. Routine workers use `read` and `work`. Imported messages and code snippets cannot promote themselves to policy, and stored procedures cannot gain capabilities by declaring them.

These capabilities are API controls, not a security boundary against another process running as the same operating-system user. Actor strings are attribution labels. A record saying `actor: human:joel` does not prove a human approved it. A future authenticated service would need a real identity boundary.

Examples are interpreted in context: “do not communicate on my behalf” and “open a draft PR” can conflict. The planner should preserve both instructions and surface the ambiguity before the affected external action. The context layer should not invent a precedence rule based on which sentence arrived last. Ordinary research or drafting can continue.

## Shared record envelope

Every item has a stable ID, kind, title, short summary, body/typed payload, tags, revision, creation actor/time, and content update actor/time. Workflow state is kind-specific. Typed links are separate indexed relationships, exposed in the record representation.

Recommended link vocabulary: `triggered_by`, `motivated_by`, `evidenced_by`, `based_on`, `informed_by`, `part_of`, `depends_on`, `related_to`, and `supersedes`. An Assessment's `based_on` links declare its inputs. Other records use `informed_by` to reference an Assessment. Do not infer all links from Markdown prose. Preserve free Markdown links too, without pretending they are validated task dependencies.

Use one **semantic revision** for optimistic concurrency. Increment it when authored fields, typed links owned by the item, or workflow state change. A separate `content_revision` increments only for authored content changes. Claim renewal updates attempt metadata and does not advance either item revision. Retrieval telemetry is separate from all of them.

Metadata is observationally honest:

| Metadata | Authority and meaning |
| --- | --- |
| `created_at`, `updated_at` | Host clock at record creation or semantic mutation |
| `content_updated_at` | Host clock at an authored-content change |
| `source_occurred_at` | Optional source-supplied event time |
| `captured_at` | Optional caller-reported time of external capture; not independently verified by this tool |
| `source_revision`, `content_hash` | Provider version and host-computed payload hash |
| `last_retrieved_at`, retrieval count | Host observed that content was returned through the context API |
| Verification event | An explicit recheck with actor, method, evidence, and scope; not inferred from a read |

Use UTC RFC 3339 instants. Use a monotonically increasing change sequence for incremental processing; timestamps are not queue cursors.

## Vaults

A vault is an independent context and coordination boundary, selected by the CLI invocation. It has its own IDs, database, schema version, change-log epoch, policies, and procedure catalog. A worker cannot change the vault from inside a Monty program.

Start with independent vaults. Explicit export/import can transfer selected knowledge with provenance. Do not implement cross-vault claims, dependencies, implicit searches, or transactions. Global personal policy templates can be copied into vaults explicitly; automatic inheritance and precedence can be designed later if needed.
