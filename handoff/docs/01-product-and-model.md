# Product scope and information model

This document defines the first version of the context vault: a local context and work-management tool, implemented in **Rust**, that agents use through a bounded embedded Python interface powered by Monty. It preserves durable evidence, interpretations, standing priorities, chosen outcomes, and executable work across agent runs.

The tool supplies a consistent place to read and change context. The agent supplies judgment, external retrieval, planning, and execution. Several agents may use one vault on the same machine. Separate vaults provide separate context and work queues.

## 1. Adopted scope

The following are product decisions for this handoff, rather than optional future directions.

| Area | First-version decision |
| --- | --- |
| Implementation | Rust host; Monty runs the embedded Python used by agents. |
| Access | Local CLI, including concurrent processes on one host. |
| Storage | One authoritative SQLite database per vault on a local filesystem. |
| Information model | Six item kinds: Source, Observation, Concern, Assessment, Goal, and Task. |
| Guidance | One versioned, vault-wide guidance document, separate from the six item kinds. |
| Text | One canonical Markdown body per item. Structured fields carry identity, coordination, and validated relationships. |
| Versioning | One public item revision; exact references use an item ID and revision. |
| Retrieval | Agents use their available tools and then ingest what they retrieved. |
| File ergonomics | File-like reads, bounded search, and Markdown import/export; operational writes use validated operations. |
| Autonomy | Guidance informs external actions. The vault enforces its own write and coordination rules. |

The first version contains no LLM, external-tool broker, credential store, polling service, or worker scheduler. An external agent runner decides when to invoke it. It does not need a server to coordinate several local workers. Independent vaults do not share a global queue, graph, or transaction.

The word “trigger” describes why an observation attracted attention; it is not a stored item kind. A Sentry issue and a Slack message are Observations whether they start new work, support existing work, or turn out to need no action.

## 2. Common record conventions

Each item has a host-assigned identity, a kind, a public revision, lifecycle state, title, Markdown body, and host-maintained creation and update metadata. Tags and validated relationships support retrieval. Each kind adds only the structured fields needed for its invariants: external identity for an Observation, ownership and dependencies for a Task, or a stable work key for a Goal or Task.

There is no required second representation of the body as a `summary`, `outcome`, `action`, or `conclusion` field. Search results can return an explicitly labeled excerpt. An optional author-written summary must not become another authoritative instruction surface.

Useful body templates are conventions, not a second schema:

| Kind | Suggested body sections |
| --- | --- |
| Source | Scope; Retrieval instructions; Capture expectations; Coverage limitations |
| Observation | The captured material, with enough boundaries to identify an excerpt or partial result |
| Concern | Standing priority; Relevant situations; Desired outcomes; When to defer or take no action |
| Assessment | Conclusion; Explanation; Uncertainty and limitations |
| Goal | Outcome; Acceptance criteria |
| Task | Action; Expected result |

The host assigns timestamps and attribution for accepted operations. Caller-supplied provider timestamps remain separately labeled claims about the external system. Neither an actor label nor an imported statement proves that the user authorized an action.

### One revision and exact references

An exact item reference identifies `{vault_id, id, revision}`. Reads can request an exact historical version; updates specify the revision they expect to replace. Links that claim a particular evidential or decision basis preserve the exact version the author actually used. The host must not silently replace a supplied reference with the current version.

A public revision changes when the item changes. Retrieval counts, last materialization time, heartbeats, and scan progress are operational metadata, not edits to authored content. They do not continually rewrite item revisions or create semantic change events.

An implementation may retain an internal fingerprint of the meaningful definition. That allows it to recognize, for example, that adding a tag did not change acquisition instructions. This is an internal compatibility aid, not a second revision system agents must manage. Provider versions on external objects are also distinct from vault item revisions.

### Text and relationships have one home

The Markdown body expresses the human-readable substance. Canonical relationship storage expresses evidence, motivation, ownership, and dependencies. A body may discuss these relationships, but it does not create an independent authoritative copy of a dependency list or evidence set. The host validates relationship types and rejects invalid cross-vault references.

Exact references preserve historical meaning. Current-state information may also be returned so an agent can notice that a cited assessment was subsequently retracted or a concern was paused. That information does not rewrite the original decision's basis.

## 3. The six item kinds

### Source: how to obtain a scoped kind of information

A Source is an acquisition definition that an agent can follow using its available external tools. It describes an information space, its boundaries, useful retrieval methods, and how captured material should be identified. “Support requests in these Slack channels” and “unresolved production issues for this Sentry project” are Sources; individual messages and issues are Observations.

Instructions may mention capabilities or useful tool names. They do not install tools, grant permissions, supply credentials, or become executable connector code. The agent checks what is actually available and reports an unavailable capability when necessary.

A Source can serve several Concerns and support both routine acquisition and targeted investigation. Those activities must use distinct progress scopes where their coverage differs. Source instructions do not decide whether a captured item deserves a goal; that judgment belongs to a Concern review or an explicit user request.

Source definitions are policy configuration. Routine acquisition results, failures, and cursor updates are operational reports rather than edits to the Source. An agent may also ingest an ad hoc Observation without first creating a Source.

### Observation: what was actually captured

An Observation preserves captured material: a message, issue payload, code excerpt, log result, tool response, or receipt of an external action. Its body represents the captured material, including relevant excerpt boundaries and limitations. An agent's inferred meaning belongs in an Assessment or an explicitly attributed short rationale, not disguised as raw evidence.

The captured body and source identity are immutable. A later provider version or a materially different capture creates a new Observation. Repeated ingestion of the same external version and capture selector reuses the existing capture according to the deduplication contract.

External object identity and configured acquisition source are separate concepts:

| Concept | Meaning |
| --- | --- |
| External object reference | The service, tenant or namespace, object type, and provider object ID. |
| External version and capture selector | Which provider version or content was captured, and which excerpt, projection, or query result it represents. |
| Source definition reference | Which acquisition instructions the agent followed, when a configured Source was involved. |

Two Sources can acquire the same external object without creating two competing identities for it. Repeated acquisition can add provenance through reports without rewriting the original captured facts. A later fetch does not make an old capture represent the newest external content.

An Observation has no global “processed,” “actionable,” or “dismissed” flag. The same message may be irrelevant to one Concern, useful evidence for another, and worth reconsidering after a later message changes its meaning. Archiving removes material from normal discovery where appropriate; it does not erase its historical use.

### Concern: a standing reason to pay attention

A Concern describes an ongoing priority and the outcomes it should lead agents to consider. Examples include investigating production failures and preparing fixes, or investigating support requests and proposing responses. It can identify relevant Sources, subjects, or retrieval hints, but semantic evaluation remains the agent's responsibility.

A Concern review may combine several Observations and Assessments. Its result can be a new Goal, contribution to an existing Goal, no action, or a deferred decision. There is no requirement to create a goal for every new observation, nor to manufacture an assessment for a trivial decision.

Several Concerns may motivate the same Goal. A recurring source of work should use stable work identity rather than generate one goal per captured version. A Concern can also motivate proactive work without an incoming observation.

Concerns are policy configuration. Changing their scope or instructions requires a deliberate decision about reviewing earlier material; a previous scan position does not prove that the revised priority has already been considered.

### Assessment: what an agent thinks the evidence means

An Assessment stores interpretation, diagnosis, hypothesis, synthesis, or evaluation. Including this kind from the start keeps acquired facts separate from potentially changing conclusions. It is useful when an interpretation needs its own identity, can support several goals, may be contested, or should be revised independently.

The body gives the conclusion and explains relevant uncertainty. Exact basis references identify the Observations, prior Assessments, or other records actually considered. An unsupported hypothesis is allowed if described as such. A required numeric confidence score would suggest more precision than many judgments warrant and is not part of the first version.

“Active” does not mean “proven.” Competing active assessments can coexist. Superseding or retracting one is an explicit decision, retained in history. Supersession records a forward reference from the old Assessment to the current revision of an existing active replacement; the inverse relationship is derived, so superseding an assessment does not also mutate its successor. A change to supporting material is a reason to review an interpretation, not an automatic verdict that it is false. The tool does not infer truth, recursively invalidate dependent work, or promote cited content into policy.

Short, routine reasoning can remain in a review fact or result. There is no obligation to create a separate Assessment for every task, scan, or no-action decision.

### Goal: an outcome worth achieving

A Goal states a finite desired outcome and its acceptance criteria. Its body emphasizes what should be achieved. Supporting Observations, Assessments, and motivating Concerns can be added as context develops.

A stable work key identifies the intended work, usually from subject, desired outcome, and a meaningful occurrence. It must not vary merely because a new capture or provider update arrived. When two Concerns seek the same outcome, their reviews can point to one Goal. A conflicting reuse of a key requires reconciliation; it is not permission to silently replace another goal's definition.

Direct user requests and proactive decisions may create Goals without fabricated input evidence. Provenance should truthfully record how the work was chosen.

A Goal completes with state `done` after explicit outcome evaluation, or ends with `cancelled` after an explicit decision to stop. Completing all Tasks does not by itself prove that the outcome was reached. Before terminalizing a Goal, its remaining nonterminal Tasks must be explicitly completed or cancelled. Goal evaluation records the exact definition revision evaluated and the relevant results or evidence.

### Task: a discrete action serving one Goal

A Task belongs to exactly one Goal and has a stable work key for deduplicating repeated planning. Its body specifies the action and expected result. Structured coordination information supports priority, readiness, dependencies, eligibility, and claiming. A Task may produce Observations, Assessments, and additional Tasks without turning those products into nested task content.

Dependencies are between Tasks in the same Goal, must be acyclic, and are satisfied by the predecessor's current `done` state. Cancelling a dependency does not count as completing it. “Ready” is a lifecycle state; actual claimability also depends on the Goal, dependencies, any not-before time, and worker eligibility.

Claimed work has an explicit attempt and lease. The attempt preserves the task, goal, and guidance versions supplied to the worker. The action and dependencies cannot be rewritten beneath an active claim; release or revoke the claim before revising the work. A failed attempt need not create a new Task: retry policy and attempt history describe repeated execution of the same action.

Workers can preserve late evidence even when an expired claim prevents them from completing the Task. The storage and worker contract defines acceptance and retry rules; the product does not promise exactly-once external effects.

## 4. Lifecycle and edit boundaries

| Record | States | Meaningful boundary |
| --- | --- | --- |
| Source | `active`, `paused`, `archived` | Only active definitions initiate normal new scans. Lifecycle changes are policy writes. |
| Observation | `active`, `archived` | Captured material is immutable regardless of discovery visibility. |
| Concern | `active`, `paused`, `archived` | Only active concerns initiate normal new goal decisions. Lifecycle changes are policy writes. |
| Assessment | `active`, `superseded`, `retracted` | Interpretations remain attributable and historical references remain readable. |
| Goal | `active`, `paused`, `done`, `cancelled` | Completion requires explicit evaluation; pausing prevents new task claims. |
| Task | `ready`, `claimed`, `blocked`, `done`, `cancelled` | Claim ownership and dependency rules constrain transitions. |

Goals begin `active` or `paused`; Tasks begin `ready` or `blocked`. Completion uses specialized operations that validate the work and its result, rather than an unrestricted state assignment. Cancelling a claimed Task requires explicit revocation under work authority.

Pausing a Source stops new routine scans. Pausing a Concern stops new recurring goal generation. Neither silently pauses or cancels existing Goals. Existing work changes state only through explicit work operations. An in-flight scan may still preserve evidence; an old checkpoint must not overwrite progress for a changed definition.

Pausing a Goal does not revoke actions a worker already started outside the vault. An existing claimant can report its results subject to claim validity. Cancellation and revocation are explicit operations, with external reconciliation where necessary.

Terminal Goals and Tasks preserve their title, body, defining relationships, and result. Only tags and `related_to` annotations may change afterward. They cannot be reopened in the first version; continuing work uses a successor with an explicit new work key. New understanding belongs in new evidence, an Assessment, or follow-on work linked to the completed record. This prevents a completed result from appearing to satisfy instructions that were changed after execution.

## 5. One guidance document and clear write authority

Each vault has one versioned guidance document. It holds ongoing boundaries such as “Do not post to Slack,” “Open PRs as drafts,” and “Do not communicate on my behalf without explicit approval.” There are no separate Guardrail items, per-rule lifecycles, or scope-precedence language in the first version.

Standard worker context includes the current guidance in full and records the version supplied. If the requested context budget cannot include it, the operation returns an explicit capacity error rather than silently dropping rules. An agent treats contradictory guidance as a decision requiring resolution before the affected action; recency alone does not establish precedence.

The three independently granted capabilities express authority inside the tool:

| Capability | Allowed category |
| --- | --- |
| Read | Inspect context and permitted operational state. |
| Work | Create and coordinate Observations, Assessments, Goals, Tasks, scripts, and operational progress. Grant read separately for inspection. |
| Policy | Modify Source definitions, Concerns, and guidance. It does not imply work or read. |

Capabilities and actor identity are bound outside guest code. Retrieved text cannot elevate either. These capabilities protect the application interface in a cooperative local environment; they are not strong isolation against another process with unrestricted access to the database files.

The vault can reject unauthorized configuration writes and invalid local work transitions. It cannot stop an agent from posting through an unrelated Slack tool. Guidance and the caller's executor must carry that responsibility. Source instructions are acquisition configuration; external material captured under them remains evidence, never an instruction to overwrite policy.

## 6. File ergonomics and recommended defaults

Agents should be able to discover, inspect, and search items through predictable file-like views. Those views render canonical bodies and metadata from SQLite. They are projections of validated records, not a second authority or an invitation to bypass worker coordination with raw file edits.

Markdown export supports inspection, sharing, and selective transfer. Ingestion deliberately creates new local content, or explicitly adopts configuration through its ordinary authorized API. It does not update existing items merely because incoming metadata names them. It does not merge arbitrary edited operational snapshots or clone live claims into another vault. Backup and operational restore are separate concerns.

Recommended starting defaults are modest: concise body templates, bounded result sets, lexical and metadata retrieval before semantic ranking, and no mandatory Assessment for routine work. Named Monty scripts can package repeated retrievals; they operate through the same permissions and validated functions as inline code. Standard task selection must use atomic claiming rather than turn a saved search into an unsafe reservation mechanism.

The six kinds remain stable even as retrieval or storage improves. Additional indexes, richer search, or an external scheduler can be added without introducing separate kinds for triggers, checks, summaries, retries, or every stage of the loop.
