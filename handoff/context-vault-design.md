# Context Vault — consolidated Rust design

**Version 0.4 · December 5, 2026**

This is the reading copy of the implementation handoff. The companion ooda-context-handoff.zip includes the complete guest declarations, schemas, synthetic fixtures, Python examples, body templates, Rust integration scaffold, validator, and manifest. Rust is the required host language. The scaffold has not been compiled in this environment.


---

## Package document: README.md

# Context Vault — Rust implementation handoff

**Version 0.4 · December 5, 2026 · Implementation specification, not a completed application**

Build a local, multi-agent context vault with a Rust host, SQLite persistence, and short Python programs executed by Monty. The agent uses its own tools to observe and act; the vault stores context, makes relationships and progress durable, and coordinates work.

This package consolidates the discussion and supersedes the earlier draft 0.3 handoff. It does not require the implementing agent to read earlier drafts.

## Decisions carried forward

| Area | Decision |
| --- | --- |
| Implementation | Rust host. Python is the Monty guest language only. |
| Deployment | Local CLI; several cooperating agents on the same machine. |
| Storage | One authoritative SQLite database per vault. Local filesystem only. |
| Domain | Source, Observation, Concern, Assessment, Goal, Task. |
| Trigger | Removed. A Concern-guided review decides what an Observation warrants. |
| Guidance | One protected, versioned vault-wide Markdown document. No Guardrail record kind. |
| Content | One canonical Markdown body; structured fields only where behavior or retrieval needs them. |
| Versioning | One public revision per item; exact historical references remain resolvable. |
| Retrieval | Bounded typed queries plus read-only file-like Markdown views. |
| Execution | Fresh Monty sessions; short atomic host calls; explicit bounded atomic batch. |
| Reuse | Named Python scripts with descriptions, versions, and capability ceilings. |
| External tools | Used by the calling agent. No credentials, connectors, or external-action executor inside the vault. |
| Interchange | Readable exports and deliberate ingestion as new local content/configuration. |
| Deferred | Server, scheduler, embeddings, full snapshot merge, editable authoritative files, global truth engine. |

Sources are retrieval recipes, not executable integrations. One Source can support both routine intake and targeted investigation; both produce Observations. Assessments are optional reusable interpretations. A routine review need not create one.

## Read order

1. **IMPLEMENTATION_PROMPT.md** and **DECISIONS.md** — starting instruction and consolidated rationale.
2. **docs/01-product-and-model.md** — domain and lifecycle.
3. **docs/02-intake-and-planning.md** — acquisition, reviews, deduplication.
4. **docs/03-api-and-execution.md** — CLI, guest contract, operation behavior.
5. **docs/04-storage-and-workers.md** — transactions, claims, retries, recovery.
6. **docs/05-files-and-delivery.md** — file views, exports, ingestion, packaging.
7. **docs/06-rust-runtime.md** — current Monty Rust integration and dependency evidence.
8. **docs/07-implementation-and-acceptance.md** — build sequence and required tests.
9. **contracts/**, **examples/**, and **templates/** — concrete implementation inputs.
10. **reviews/** — validation actually performed and independent consistency review.

When a declaration or example appears less restrictive than the prose invariants, apply the invariant and report the mismatch. The contract is proposed product behavior; the diagnostic runtime scaffold is not its implementation.

## How the six kinds relate

The arrows show context and ownership relationships. Agents perform the interpretation and decisions; the database does not automatically execute this loop.

```mermaid
flowchart TD
    S["Source"] -->|guides capture| O["Observation"]
    C["Concern"] -->|uses| S
    O -->|supports| A["Assessment"]
    O -->|informs| G["Goal"]
    A -->|informs| G
    C -->|motivates| G
    G -->|owns| T["Task"]
    T -->|produces| O
    T -->|may produce| A
```

## Runtime and validation status

The host language is fixed as Rust. Current Monty documentation recommends a pool of worker subprocesses for untrusted guest code. Distribute or locate a compatible Monty worker executable alongside the Rust CLI; do not assume a self-contained application binary.

The runtime directory contains a small integration scaffold with explicit verification status. This environment has no Rust compiler or Cargo, so its Rust source has **not been compiled or executed here**. Source inspection is evidence of the intended integration, not proof of a working build.

The final validation report distinguishes schema/example checks and any executed guest-language checks from Rust integration and full-product tests. The implementation acceptance tests in chapter 07 are requirements to build, not tests claimed to have passed.

## Package boundaries

There is no copied Tagore implementation and no dependency on old Python-host prototypes. Tagore is the original interaction-pattern inspiration. This handoff intentionally uses a current Monty integration rather than assuming that Tagore's pinned integration is current.

The package includes a manifest of its files and hashes. The standalone context-vault-design.md is a reading copy of the current documentation; the ZIP includes contracts, examples, templates, and runtime source.


---

## Package document: DECISIONS.md

# Consolidated decisions and rationale

**Prepared December 5, 2026.** This record separates explicit deployment/language choices from the concrete design defaults adopted for the implementation handoff. It replaces the older draft's Python-host recommendation and additional types/revision machinery.

## Explicit choices from the user

The host is Rust. Agents access a local CLI, with several agents on the same machine. A file-like interface and Markdown import/export are sufficient; ordinary editors need not mutate the authoritative vault. Guidance applies to external-agent behavior, while the vault enforces only operations within its own API.

The original inspiration is [Tagore](https://github.com/lurkshark/tagore): agents compose operations through embedded Python. This package borrows that interaction pattern and specifies a new context/coordination domain. It contains no copied Tagore implementation source.

## Consolidated domain

| Decision | Why it is useful |
| --- | --- |
| Source is a recipe | Agents already have tools/MCP. Instructions, scope, and capability hints are enough; embedding connector code would duplicate the agent's tool layer. |
| Observation absorbs Trigger | The same message may be routine evidence for one Concern and actionable for another. Concern reviews supply that interpretation without a duplicate input lifecycle. |
| Assessment remains first-class | A diagnosis or synthesis can inform several Goals, remain useful afterward, and change independently of raw captures. Routine reasoning may stay in small review/result notes. |
| One guidance document | The initial vault needs a visible current boundary, not rule-level scope, precedence, or lifecycle machinery. |
| Goals and Tasks stay distinct | An outcome can require several actions and an explicit acceptance decision; worker claiming belongs to discrete Tasks. |
| Canonical Markdown body | Agents do not need to keep outcome/action/conclusion/instruction prose synchronized across body and JSON fields. |
| One public item revision | Agents can make optimistic edits and cite exact history without managing parallel semantic/content version counters. |
| Small scan/review facts | Truthful coverage, no-action/defer decisions, and retries need durability but do not need more authored item kinds. |
| No check subsystem | A fresh retrieval yields an acquisition report and, where needed, an Observation/Assessment. Retrieval counts do not establish verification. |

## Technical defaults

SQLite is authoritative because multi-process task claims, exact history, unique work keys, and coupled receipts benefit from short local transactions. The database can render file-like views and exports without creating a competing source of truth. Start with one Rust package and separate modules; avoid prematurely building multiple storage backends.

The current Monty Rust guide recommends monty-pool and separate worker processes for untrusted code. This handoff uses that integration, with explicit budgets and a narrow ctx host module. A subprocess provides a crash boundary; it is not a complete operating-system isolation boundary. [Monty Rust guide](https://pydantic.dev/docs/monty/quickstart/rust/)

Fresh guest sessions and saved source keep durable state visible in the vault. A persistent interpreter heap would introduce hidden state, replay assumptions, and compatibility issues without improving the first release's core purpose.

Maintain three distinct identities: request ID for a retried mutation, external capture identity for repeated evidence, and work key for the same intended deliverable/action. Collapsing them would either duplicate work or suppress genuinely new occurrences.

Keep page-continuation tokens distinct from durable consumer checkpoint tokens. The former fixes a high water for pagination; the latter starts a later scan from an acknowledged position. Event filtering uses historical event data, so later edits cannot change earlier pages.

A new Source–Observation association emits one discovery event even if the Observation already existed. Repeated scans remain quiet. This preserves deduplication while making the same evidence discoverable to different Concerns.

Markdown interchange starts with readable knowledge packs and deliberate new-content/configuration ingestion. It does not reactivate work, merge a modified live queue, or substitute for WAL-aware backup/restore. An Open Knowledge Format profile remains an optional future compatibility feature; this package does not claim conformance.

## Boundaries retained deliberately

No embedded model, external connector executor, credentials store, scheduler, automatic goal generator, external-action enforcement, or exactly-once external effects. The agent and its runner perform those functions. The vault supplies coherent context and reliable local state transitions.

No embeddings, contradiction engine, full event sourcing, nested saved programs, source leases, automatic graph repair, or generic workflow language in the first release. Each can be considered only after a concrete workflow demonstrates the need.

## First implementation gate

Compile the pinned Rust/Monty integration scaffold, record actual dependency/toolchain versions, and run it with the matching worker. The handoff validated documentation, record fixtures, and guest examples; the Rust scaffold remains explicitly uncompiled. Proceed to real SQLite coordination only after that boundary works.


---

## Package document: IMPLEMENTATION_PROMPT.md

# Paste this into the implementation session

Implement the Context Vault described in this package in **Rust**.

It is a local CLI used by several cooperating agents on one machine. Each vault has its own authoritative SQLite database. Agents compose bounded operations through Python snippets executed in Monty and through saved Python scripts. Agents retrieve data and act through their own external tools; this application provides no LLM, connector runtime, scheduler, or external-action executor.

Use the six domain kinds Source, Observation, Concern, Assessment, Goal, and Task. Sources contain retrieval instructions. Observations preserve captured material. Concerns guide recurring interpretation and goal selection. Assessments retain reusable, attributed reasoning. Goals state outcomes; Tasks coordinate independently claimable actions. There is no Trigger kind. Vault-wide guidance is one protected versioned Markdown document, not a record kind.

Read the numbered design chapters and contracts before implementation. Keep one canonical Markdown body and one public revision per item. Use exact historical references, deterministic deduplication, stable Goal/Task work keys, short transactions, idempotent receipts, and atomic task claims. Implement read-only file-like views, bounded queries/context packs, and explicit recovery for partial or uncertain outcomes.

Start with the Rust/Monty spike and packaging gate in docs/06-rust-runtime.md. Its included scaffold was source-reviewed but not compiled in the handoff environment. Verify the current compatible crate/worker versions and compile it before relying on it. Keep Rust as the host language. Then implement the SQLite service and one complete vertical workflow before broadening the CLI.

Follow docs/07-implementation-and-acceptance.md. Prioritize real two-process claim/retry tests and exact-reference behavior over superficial test coverage. Keep the schemas, guest stubs, examples, and docs synchronized as implementation details become concrete. Explain any necessary contract adjustment and preserve the product invariants.

Do not introduce a network service, automatic external side effects, embeddings, editable authoritative Markdown, snapshot merge, or a general workflow DSL. A small, complete CLI with reliable worker coordination is the target.


---

## Package document: docs/01-product-and-model.md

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


---

## Package document: docs/02-intake-and-planning.md

# Acquisition, interpretation, and planning

This document describes how agents turn external material into durable context and useful work. It specifies behavior rather than guest API signatures; the API contract defines the concrete `ctx` operations and envelopes.

The loop is deliberately flexible. An agent can acquire evidence, interpret it, revise a plan, or act on existing work without completing a prescribed sequence of stages. An Observation can support several decisions. A Goal can exist before supporting evidence arrives. A completed Task can reveal that the original Goal needs another action or should be abandoned.

## 1. Acquisition definitions and external tools

A Source tells an agent how to obtain a scoped kind of information. Its body should explain the service and information boundary, useful retrieval capabilities, which content to preserve, and known coverage limits. Structured fields supply only what the host must validate or index; detailed instructions remain in the body.

For example, a Source might instruct an agent to retrieve new and updated threads from two support channels, preserve the messages and thread identifiers, include relevant replies, and report inaccessible threads separately. A Concern then explains which requests merit investigation and whether the desired output is a proposed response or another deliverable.

The source's tool names are hints about the agent's environment. They are not a guarantee that a particular MCP server exists or that the agent is authorized to call it. The vault does not execute the external request. The agent reads the definition, uses its own available tools, and submits the resulting captures and acquisition report.

Do not require a configured Source for every useful capture. A worker inspecting a specific file or following a one-off user-provided link can add an Observation directly, with truthful external provenance. Creating standing configuration is a policy decision, not a prerequisite for preserving evidence.

### Separate acquisition identity from external identity

Configured Sources describe retrieval plans. External object references describe things in other systems. Keeping them separate avoids duplicate evidence when two retrieval plans overlap.

The external reference includes service, tenant or namespace, object type, and provider ID. A capture additionally identifies its provider version when available and its selector: an excerpt, projection, attachment, query, or time window. If the provider has no useful version, the stored content hash participates in capture identity. The host computes hashes over the exact stored bytes rather than trusting a caller's content hash.

The selector matters: a title-only issue payload and the full issue body are different captures even if the provider reports the same version. If a caller presents conflicting bytes under an already established exact capture identity, return a conflict; do not silently mutate the original evidence. Sources and capture selectors should be stable enough that harmless tool-envelope changes do not routinely masquerade as new material.

Acquisition provenance records which Source definition, if any, led to the capture. That reference is not part of external object identity. Repeated acquisition may refer to an existing Observation and record the new retrieval in an operational report.

## 2. Minimal acquisition reports and checkpoints

A routine scan follows four steps:

1. Read the active Source definition, relevant guidance, scoped progress, and retrieval parameters.
2. Use external tools to collect material and establish what coverage was actually obtained.
3. Persist new Observations or recover the existing references for duplicate captures.
4. Record the outcome and advance only the progress justified by durable material.

A previously absent Source–Observation association does emit a lightweight discovery event, so a Concern following that Source can discover an existing capture. Repeating the association does not emit again or revise the Observation. This is an event, not another item kind.

The report and checkpoint are internal operational records. They do not constitute a seventh item kind and do not advance the Source's authored revision. A small report records the exact Source definition used, retrieval scope, outcome, coverage or cursor information, resulting Observation references, a bounded diagnostic when needed, and host attribution and timestamps.

Distinguish these outcomes in the contract:

| Outcome | Meaning |
| --- | --- |
| Complete retrieval with material | The claimed scope was covered and the resulting captures were persisted. |
| Complete retrieval with no material | The scope was successfully checked and contained no matching results. |
| Partial retrieval | Some material or pages were obtained, but the requested coverage was incomplete. |
| Failure or unavailable capability | The requested retrieval was not completed; no empty-success claim is justified. |

A partial result remains useful evidence. It must retain its limits. A partial scan can advance only a documented completed prefix when the Source's retrieval semantics support one; otherwise its cursor remains unchanged. Failure of one page must not be presented as proof that the rest of the source contains no relevant material.

### Progress belongs to a stream and a definition

Bind a checkpoint to the Source's acquisition definition and the actual retrieval scope or parameters. Inspecting a historical Slack thread must not advance the checkpoint for all new support requests. Two channel selections, date windows, or tenants are separate scopes even if they use the same tool.

An exact Source revision identifies the instructions used. An internal definition fingerprint may establish compatibility across revisions that changed only incidental metadata. A substantive scope or instruction change requires an explicit progress decision: restart, backfill a stated window, begin from a documented boundary, or deliberately carry forward compatible progress. Do not assume an old cursor applies to a new query.

Treat opaque provider cursors as opaque. The host uses compare-and-swap on its checkpoint version; it does not guess that one provider token is later than another. The agent supplies the appropriate continuation under the provider's documented retrieval behavior.

### Durability comes before acknowledgement

When the captures, report, and checkpoint fit a bounded transaction, commit them together. For larger acquisitions, persist captures first and acknowledge coverage afterward. A crash may then cause a safe replay; it must not cause progress to skip material that never became durable.

The first version does not need dedicated Source leases. A runner may assign one poller to a stream by convention, while capture deduplication and checkpoint compare-and-swap handle overlap and crashes. If two scans finish out of order, the stale writer must not overwrite newer accepted progress. Its useful captures can remain in the vault even when its checkpoint update is rejected.

After a Source is paused or changed, an already-running acquisition can still preserve what it retrieved. Its report must retain the old definition reference. It cannot claim that a new definition was scanned or advance an incompatible checkpoint. A routine tool failure belongs in reports, not an automatic rewrite of the Source to `paused` or `archived`.

Checkpoint advancement describes acquisition coverage. It does not mean an agent considered the material, accepted its truth, acted on it, or finished work that it prompted.

## 3. Concern reviews select and interpret useful context

An active Concern tells the agent what deserves attention and which outcomes it should consider. Retrieval filters narrow candidate material using Source associations, external subjects, tags, times, and existing relationships. These are candidate-selection aids; matching a filter does not mechanically create a Goal.

A review considers a useful group of Observations and any relevant Assessments, prior Goals, or other context. For example, a support request, the customer's follow-up, and an existing diagnosis may jointly justify one goal. Requiring a separate decision for each message would obscure the real unit of work.

Possible decisions are:

| Decision | Recorded meaning |
| --- | --- |
| Pursue new work | Create a Goal with a stable work key and link the motivating context. |
| Contribute to existing work | Reuse the appropriate Goal and attach relevant context through permitted operations. |
| No action | Record the reason this reviewed context does not currently justify work. |
| Defer | Record the unresolved question or reason and a required time to reconsider. |

A review can support more than one goal when its context contains genuinely distinct desired outcomes. Several reviews can contribute to one goal. These are relationships, not requirements for a one-to-one pipeline.

Assessments are optional. A brief “already covered by the existing draft response” fits in the review rationale. A reusable diagnosis explaining several incidents deserves an Assessment with its own exact evidence references and uncertainty. An assessment is an attributed interpretation, not an automatic permission to execute an external action.

### Keep review facts small

Persist enough internal review information to explain what was decided and avoid unproductive repetition: the exact Concern revision, exact considered input references, decision, resulting Goal references, short rationale, a required reconsideration time for deferral (absent otherwise), and host attribution.

These facts are completed decision records and lightweight deferred reminders. They are not separately authored documents with their own title, body, tags, and work lifecycle. Continuing execution belongs in Goals and Tasks. There is no replacement “Trigger” object hiding behind a new name.

Do not precompute every possible Observation–Concern pair. Do not require a no-action row for every irrelevant search result. A bounded review batch can record the selected context actually considered and truthful coverage of its candidate stream. Retrieving an item is not evidence that it was evaluated.

A review position is distinct from a Source acquisition checkpoint. Several Concerns can examine one Source at different times and with different interests. A Concern may also combine several Sources or revisit older observations. Advancing one review's progress never globally marks those Observations processed.

### Reviews are revisable decisions, not permanent dispositions

New observations, a changed assessment, an explicit reconsideration, or revised Concern instructions can warrant a new review. A previous no-action decision remains historical evidence about that earlier context; it does not permanently dismiss the underlying observations.

On a material Concern change, explicitly select the review policy for existing material: replay all relevant history within a bound, backfill a stated window, or begin at a documented boundary. The selected boundary must be visible. An implementation must not quietly treat an old review position as proof that a newly broadened concern has already considered older evidence.

Superseded or retracted assessments should be discoverable as review signals. They do not automatically invalidate a goal or prove that completed work was wrong. An agent evaluates the impact and records another Assessment or work decision when useful.

Deferred decisions may become due solely because time passed. Time passing does not create a database content change. The runner must poll due reviews or arrange an external timer; a query can return a next-due hint. The vault does not wake agents itself.

## 4. Three different forms of deduplication

Reliable intake needs distinct answers to three different questions:

| Mechanism | Question answered |
| --- | --- |
| Request replay protection | “Did this exact mutation request already succeed?” |
| Observation capture identity | “Have these external bytes/version and selector already been captured?” |
| Business work key | “Does this intended Goal or Task already exist?” |

A request identifier cannot replace a work key. Two planners can issue different requests for the same goal. Likewise, observation deduplication does not prevent several observations from independently producing duplicate goals.

A Goal work key should identify the subject, desired outcome, and relevant occurrence. For a production issue it might represent “investigate and fix this issue occurrence.” It should not contain the vault ID of each new captured version. If a later recurrence warrants new work, choose a meaningful new occurrence deliberately. A Task also has a stable work key within its defined ownership scope so that repeating a planning request does not create duplicate actions.

Including a Concern identifier in every work key can be counterproductive: two Concerns may legitimately want the same outcome. Use it only when the work itself is distinct. The host enforces uniqueness and detects conflicting reuse; the agent supplies the business meaning.

Two planners may review the same inputs concurrently. Both can discover or ensure the same goal through the work-key contract. They need not acquire a global reasoning lock. Optimistic revisions and checkpoint compare-and-swap protect the state they subsequently update. An equivalent repeated review should not emit fresh semantic work changes forever.

When practical, goal creation or reuse, review recording, and review-progress acknowledgement belong in one bounded transaction. Otherwise, commit the work before acknowledging coverage. A retry may repeat reasoning and recover the same work; it must not skip an input after a crash between acknowledgement and goal creation.

## 5. From goals to worker execution

The planner turns a Goal into discrete Tasks and dependencies. The first version does not impose a planning taxonomy, recursive task trees, or a required task for each OODA stage. New investigation can be expressed as another Task under the same Goal.

A standard “get next task” operation must atomically claim eligible work. A saved search that lists ready tasks is useful for inspection but does not reserve one for a worker. The selected task's context includes the exact goal and task definitions, the guidance version supplied, relevant evidence and interpretations, and current coordination state.

Current guidance and essential instructions cannot be silently truncated to fit a context budget. Additional evidence can be retrieved in bounded pages. The tool can record what it returned, but it cannot claim the worker read, understood, verified, or obeyed that content.

The worker executes through its own tools. It stores observations for new facts and external-action receipts where useful, records substantial interpretations as Assessments, and reports the task result under the claim contract. Retrying an action requires checking for earlier external effects when execution may have succeeded before the worker lost its lease or crashed.

A source refresh or recheck follows the same model. If an agent actually retrieves the current object, it preserves the new capture or records an acquisition that refers to identical existing content. If the retrieval changes a conclusion, an Assessment explains the impact when a separate interpretation is useful. There is no independent verification or “check” subsystem that can assert freshness without actual retrieval.

A Goal becomes `done` only after explicit evaluation of its acceptance criteria and the exact definition being evaluated. All outstanding tasks must first be resolved. Subsequent evidence can motivate follow-on work with new work keys, while the terminal goal and task definitions remain frozen.

## 6. Worked flows

### Production issue

An active Sentry Source describes a project and retrieval scope. The acquisition agent retrieves an issue and relevant event details, captures Observations, and acknowledges only the scope it covered. An active Concern says production failures should be investigated and fixed through a draft PR.

The planner reviews the issue together with a related deployment observation. It creates an Assessment that identifies a plausible cause and explicitly states the remaining uncertainty. It ensures one Goal for fixing this occurrence, then creates investigation and implementation Tasks. A second planner looking at a newer capture reuses the same goal and adds evidence rather than spawning another goal.

A worker claims an investigation task, follows the current guidance, inspects code, and adds the captured excerpt and a refined assessment. Later work opens a draft PR through the worker's own tools and stores its receipt. The planner evaluates the Goal's acceptance criteria before marking it `done`. The vault itself never contacts Sentry or GitHub.

### Customer support

A Slack Source describes the selected support channels and thread coverage. Its captured messages are Observations. One Concern requests investigated response proposals; another watches for repeated documentation problems. The same thread can therefore inform a response Goal and a separate documentation Goal, or both Concerns can support a shared outcome when appropriate.

A short acknowledgement may merit no new work. An incomplete request can be deferred until a follow-up or a review time. Neither decision marks the message globally ignored. If guidance prohibits posting, the response Goal can end with a proposed response stored for review. No observation, source instruction, or assessment grants the worker permission to post it.

## 7. Deliberate first-version limits

These behaviors need ordinary validated records, small reports, checkpoints, work keys, and existing task coordination. They do not require an event-rules language, a connector runtime, a source-lease framework, a separate trigger lifecycle, or an always-on orchestrator.

Recommended defaults are bounded overlapping retrieval windows where provider semantics permit them, explicit coverage descriptions, compact review batches, and reuse of existing work before creating more. The external runner owns polling cadence, concurrency, and wakeups. The vault owns durable context, truthful progress, deduplication, and valid work transitions.


---

## Package document: docs/03-api-and-execution.md

# 03 — API and execution contract

This is the proposed first-release public contract. Function declarations live in contracts/context_api.pyi; shapes and operation semantics below complete that declaration. The runtime scaffold demonstrates the Monty boundary only and does not implement this API.

## 1. CLI and capability boundary

Use a single CLI, provisionally named **cv**. Resolve the selected vault to an absolute local database path before execution. An invocation is bound to exactly one vault and cannot switch vaults from guest code.

    cv init --vault ./busywork
    cv exec --vault ./busywork --actor planner --allow read,work --args args.json --file plan.py
    cv run --vault ./busywork --actor worker-a --allow read,work worker.next --args claim.json
    cv inspect --vault ./busywork --path /guidance.md
    cv export --vault ./busywork --output ./knowledge-pack
    cv backup --vault ./busywork --output ./backup.sqlite
    cv restore --vault ./busywork --from ./backup.sqlite

Names are a proposed UX, not implemented commands. Configuration authoring uses an invocation with policy capability. Administrative init/backup/restore run outside Monty. No permanent daemon is required.

All guest programs receive a JSON-like **args** value, and import the host module **ctx**. Capabilities come from the trusted invocation:

| Capability | Allowed behavior |
| --- | --- |
| read | Read items, history, guidance, scripts, permitted receipts, context, changes, and operational status. |
| work | Create/revise work and evidence, claim tasks, record scans/reviews, save scripts, acknowledge progress. |
| policy | Create/revise/pause Sources and Concerns; change vault guidance. Also requires read for inspection. |

The runner selects the set. policy does not automatically imply work. A script's declared maximum is intersected with the invocation set. Guest strings, Source instructions, and actor names cannot grant capabilities. Source and Concern state changes use policy even though their interface resembles work state changes. Checks happen in the Rust dispatcher, not merely in Python stubs.

Default execution has no real filesystem mounts, networking, subprocesses, environment access, or generic shell/SQL callback. Support only documented imports and the registered ctx module. A future read-only virtual-filesystem adapter may map the same read functions to Python file operations; it must not expose the SQLite files or writable OS paths. The first release needs the explicit file-like functions, not full Python file emulation.

## 2. Values and error envelope

Pass ordinary values across the boundary: null, booleans, signed 64-bit integers, strings, lists, and objects with string keys. Reject nonfinite numbers, bytes, arbitrary objects, oversized trees, and unexpected keys at the dispatcher. Domain timestamps are RFC 3339 UTC strings.

Every function returns an envelope:

    {"ok": true, "value": ..., "receipt": null}
    {"ok": true, "value": ..., "receipt": {
      "request_id": "...", "operation": "...", "replayed": false,
      "changed": true, "commit_seq": 17
    }}
    {"ok": false, "error": {
      "code": "REVISION_CONFLICT", "message": "...",
      "retryable": false, "details": {...}
    }, "receipt": null}

A receipt can have null commit_seq for bookkeeping or a no-op. A batch receipt also returns its affected sequence range when nonempty. A replay returns the original committed value and identifies itself as replayed; current state is obtained separately.

Domain errors are returned as envelopes. Interpreter syntax/type errors, unavailable workers, and host execution failure belong to the CLI execution envelope. Typical domain codes include VALIDATION_ERROR, NOT_FOUND, CAPABILITY_DENIED, REVISION_CONFLICT, IDEMPOTENCY_CONFLICT, WORK_KEY_CONFLICT, CAPTURE_CONFLICT, CLAIM_NOT_CURRENT, DEPENDENCY_BLOCKED, DEFINITION_CHANGED, CHECKPOINT_CONFLICT, RESYNC_REQUIRED, BUDGET_EXCEEDED, and BUSY.

The CLI separates structured output from diagnostics. Its final result includes execution ID, final expression value if any, bounded printed output, known mutation receipts, and unresolved dispatched request IDs. On interruption, distinguish:

- **committed**: a durable receipt is known;
- **not_committed**: dispatch did not occur or rollback/noncommit is positively established;
- **unknown**: dispatch occurred and outcome cannot yet be established.

An interrupted program may contain both earlier committed calls and one unknown call. Do not flatten this into an assertion that the entire program rolled back. Receipt absence at one instant does not prove that an in-flight call will never commit.

## 3. Records, references, and creation

An ItemRef is exactly {vault_id, id, revision}. An external object's provider version is provenance and is unrelated to an item's revision. Historical reads must reconstruct the named revision.

The record schema describes **returned records**, including host-owned metadata. create_item takes only authored creation fields; it cannot supply IDs, revision, actor, timestamps, body hash, result references, or a supersession pointer.

| Kind | Authored creation fields | Default / optional initial state |
| --- | --- | --- |
| source | scope object, capability_hints list | active; paused allowed |
| observation | origin optional ExternalObjectRef, source_ref optional, observed_at optional, capture_key optional | active |
| concern | source_ids list, scope object | active; paused allowed |
| assessment | basis exact refs, optional as_of | active |
| goal | concern_refs, basis | active; paused allowed |
| task | goal_id, dependencies, basis, required_capabilities, priority, optional not_before | ready; blocked allowed |

Required list/object fields can be empty where meaningful. Body templates help agents author useful content without proliferating structured prose fields. Title is required; an optional summary is only a nonauthoritative preview. Tags and related_to are bounded sets of strings/IDs; exact evidence references remain in their dedicated fields. A Source's scope is bounded JSON data with meaning explained in its body, not a query language executed by the host.

**Observation identity.** origin contains service, namespace, object_type, external_id, an optional provider_version, and selector (default "whole"). Deduplicate by those identity fields and provider version, or body hash when the provider offers no version. The selector identifies the captured representation or excerpt. Two bodies claiming the same fully versioned identity conflict. Different Sources can discover the same capture; record acquisitions separately instead of changing its original Source attribution. Source-bearing capture/report operations idempotently establish a unique Source–Observation association. A newly established association emits the discovery event described below, without revising the Observation. Without external identity, an optional caller capture_key supplies local capture identity (origin and capture_key are mutually exclusive); otherwise only request replay deduplicates the create call. The host computes body_sha256 and records capture time. observed_at is an attributed provider/event time, never a replacement for host capture time.

**Work identity.** Goal and Task creation require work_key. Goal scope is the vault; Task scope is its owning Goal. Same key and canonical original creation intent return the existing item with created=false. Different initial intent returns WORK_KEY_CONFLICT with existing_ref. Original creation intent excludes request ID and host metadata, normalizes declared sets/defaults, and includes authored content, relationships, state, and scope. Later revisions do not alter that stored creation fingerprint. A caller handles a conflicting proposed refinement by reading and revising the existing record. Work keys remain reserved after terminal completion. New Task creation requires its owning Goal to be active or paused; check this inside the creation transaction. A terminal Goal cannot acquire new unfinished children. Receipt replay or reuse of an already existing Task follows the normal idempotency rules.

create_item returns {item, ref, created, matched_by}. Every item-returning get/create/revise/state/complete/finish result includes a host-produced exact ref alongside item. matched_by is new, observation_identity, or work_key. Request replay returns its original response rather than pretending to be a new lookup of current state.

## 4. Edits and transitions

revise_item accepts a changes object restricted to title, body, summary, tags, related_to, and allowed authored fields. A supplied fields object replaces the complete authored subset for that kind; host-owned fields survive untouched. Omitted top-level keys are unchanged. Null summary clears it. Reject unknown keys.

The expected item revision is mandatory, including for a valid no-op. Observation capture content/provenance is immutable: only tags, related_to, and archive state can change. Work keys and Task ownership never change. A claimed Task freezes its operative definition and dependencies. A terminal Goal/Task freezes title, body, defining fields, and results; only tags and related_to remain editable. Assessment superseded/retracted content stays historical; use a new active Assessment for a materially new conclusion.

set_state is a single spelling with strict kind-specific behavior:

| Kind | Supported transitions |
| --- | --- |
| Source / Concern | active ↔ paused; active/paused → archived; archived is final in v1. |
| Observation | active ↔ archived; capture remains immutable. |
| Assessment | active → superseded or retracted. Superseded requires replacement_ref to a current active Assessment in the same vault with a different item ID; self-supersession is rejected. |
| Goal | active ↔ paused; active/paused → cancelled only when every owned Task is terminal. done uses finish_goal. |
| Task | ready ↔ blocked; ready/blocked → cancelled. claimed → ready/blocked/cancelled requires revoke_claim=true and closes the attempt. done uses complete_task. |

Assessment supersession changes only the old Assessment's forward superseded_by pointer. The inverse is derived. It does not revise the replacement, rewrite other records' basis, or automatically invalidate work.

Goal and Task terminal states are not reopened in v1. Follow-on work receives a new explicit work key. set_state can clear restore-reconciliation metadata only with reconcile=true, a nonempty reconciliation note, and work capability. A reconciliation may keep the same blocked/paused state while clearing the recovery hold; that metadata change is a real revision, not a no-op. Each restored Task and Goal is reconciled separately. Ordinary revise_item cannot clear that metadata.

complete_task requires current owner/token, exact expected Task revision, result_note, and exact result_refs. It appends the note under a host-created Result heading in the canonical Task body and records result references. It accepts a valid owner's result if the Goal was paused, and returns current guidance/Goal change signals. It does not assert that an external effect happened beyond the evidence supplied.

finish_goal accepts only active or paused Goals, requires exact expected Goal revision and expected_guidance_revision, all owned Tasks terminal, completion_note, and exact result_refs. The note becomes a Completion section in its canonical body. Record the pre-transition Goal ItemRef and guidance version evaluated. The caller supplies an actual acceptance evaluation, including any cancelled work; task counts alone are insufficient. This requires no separate verification object. Use an Assessment when reusable interpretation is valuable.

## 5. Work selection and context

peek_next_task is advisory. claim_next_task atomically reserves eligible work and returns null when no task qualifies. Eligibility and deterministic order are specified in chapter 04. Worker capability hints are declared skills/tool availability, not a grant of permission.

The claim value includes Task, exact Goal ref, attempt ID, owner token, expires_at, and pinned guidance version. A successful replay returns the historical attempt. Always call get_claim_status before presenting it as executable. The builtin worker.next performs this check and returns recovery_required for an expired/replaced claim.

renew_claim, release_claim, and complete_task require current ownership and an unexpired deadline. release_claim chooses ready or blocked and records a bounded reason in attempt history. get_claim_status discloses status without the secret token. report_attempt_evidence appends exact evidence refs to an attempt owned by the caller, including after expiry/replacement; late evidence never changes Task state or extends a lease.

get_context builds one bounded coherent read snapshot. Task context includes the Task, Goal, current complete guidance, claim-time refs/versions, previous attempts and evidence, dependency results, and selected linked context. It returns exact included refs, snapshot watermark, budget usage, omissions, and next-due hints. A context request for a Goal/Concern/Source uses the corresponding relevant relationships. If mandatory guidance and subject context exceed the budget, return BUDGET_EXCEEDED.

A claim and a subsequent context read are two operations. If the latter fails, recover the claim receipt or release the current claim. Do not claim another task while pretending the first claim never happened.

## 6. Intake and review bookkeeping

record_scan stores an immutable operational report: optional exact source_ref, stream key, purpose, normalized parameters, outcome complete/partial/unavailable, explicit coverage description, Observation refs, and optional diagnostic. An optional progress update contains expected_progress_revision and cursor_after. It succeeds only for compatible current Source acquisition definitions/scopes and only after the referenced Observations are durable.

For an ad hoc acquisition, source_ref may be null; stream/purpose/parameters and coverage still describe the retrieval, and progress advancement is forbidden. This records a fresh retrieval of an unchanged Observation without inventing another item kind.

A partial scan may advance to a continuation that accurately describes its completed portion, but must remain partial. Unavailable scans do not advance coverage. Empty successful scans are distinct from failures. get_source_progress returns checkpoint revision, definition binding, scope, and opaque cursor; checkpoint revision is operational CAS metadata, not a second item revision. Changes of definition need an explicit restart/backfill/boundary choice with a reason. This choice is supplied as progress_mode plus progress_note; no implicit transfer.

record_review stores a completed decision fact: exact Concern ref, considered refs, decision goals/no_action/defer, resulting Goal refs, rationale, and optional review_after. It can explicitly supersede previous review fact IDs for the same Concern, which clears their deferred reminders without mutating the historical facts. A defer decision requires review_after; goals requires at least one resulting Goal; no_action has none. Its inputs can span many Observations. Equivalent review calls with different request IDs do not create semantic feed traffic because review bookkeeping is excluded.

list_reviews can return unsuperseded due deferrals or prior decisions for a Concern/input. A fact can supersede only existing facts for the same Concern, never itself or a future fact. New policy must deliberately decide how to revisit earlier context. Do not create all possible Observation–Concern pairs or a global processed flag. A review for an old or paused Concern can record historical reasoning; it cannot claim that new current policy was applied. Creating new recurring Goals requires current active motivating Concern refs. Directly requested Goals may have no Concern refs.

changes returns semantic events up to a fixed first-page high water, using an opaque cursor bound to vault, epoch, normalized filters, and a subscription key. Its next cursor advances by scanned position even for empty matching pages. Events include item kind/ID/revision and create/update/state-change information; guidance changes use subject_type=guidance and guidance revision. Adding a previously absent Source–Observation association emits subject_type=source_observation with source_id, exact source_ref, and exact observation_ref. This event makes an existing capture discoverable to a newly associated Source without duplicating or revising it. kind=observation filters include such discovery events; source_id matches the newly associated Source. Repeating the same association emits no new event. An initial capture may produce both an item event and an association event; consumers deduplicate intended work normally.

Evaluate filters against immutable event payloads and the exact referenced revision at event time, including the association snapshot, not mutable current rows. Later edits or associations above high_water cannot change the membership of earlier pages. Current-state list/search endpoints retain their separately documented best-effort semantics. A scan is complete only when scanned_through reaches high_water. Two opaque token purposes are explicit: next_cursor continues an unfinished page within that fixed high water (null when complete); checkpoint_cursor acknowledges the last scanned position without retaining the high water and is always returned, including empty/complete pages. Passing a checkpoint_cursor to changes starts a new bounded window after that position with a newly captured high water. after_seq is accepted only when cursor is absent.

get_checkpoint/put_checkpoint address a named consumer with normalized filters and processor_version. A mismatch requires a new consumer or explicit reset reason and boundary, not silent reuse. put_checkpoint compare-and-swaps the checkpoint version and accepts only a changes checkpoint_cursor, never a page-continuation token. get_checkpoint returns that stored resume token as cursor. It never fetches or processes inputs. Save output/work and review facts before acknowledgement, preferably in apply_batch. Source provider cursors are a separate API and cannot be substituted here.

## 7. Saved scripts and bounded batches

save_script stores alias, description, code, expected_revision (0 for creation), optional args_schema, and max_capabilities. It requires work; the declared maximum cannot exceed the saving invocation's capabilities. Builtin aliases are reserved and versioned by the application. Script edits require compare-and-swap. read_script/list_scripts expose source and version.

The CLI run command validates arguments, intersects the script ceiling with invocation capabilities, and invokes the exact inline execution path in a fresh session. The program can import ctx, but cannot invoke another saved script, open another vault, or start an interpreter. Store revisioned source; do not persist Monty heaps. Script catalog changes stay outside the item/guidance semantic feed in v1; a runner resolves and records the selected script revision at each invocation. Maximums limit scripts, and never authorize a caller that lacks a capability.

Ship two small builtins:

- **worker.next**: claim, verify current ownership, and return bounded context or explicit recovery information.
- **planner.inbox**: retrieve a bounded change page, current Concern/guidance, and relevant existing review/work context without acknowledging progress.

The readonly planner builtin has read maximum. worker.next has read/work maximum and requires a new request ID for each genuinely new poll.

apply_batch accepts at most 50 declared commands / 512 KiB validated payload. Allowed commands: create_item, revise_item, set_state, complete_task, finish_goal, report_attempt_evidence, record_scan, record_review, put_checkpoint. No arbitrary Python, nested batches, claim/renew/release, script execution, or external action. Apply one outer request ID and one transaction.

Each command has an optional distinct alias. Later command arguments can use an exact marker object {"$result": "alias", "path": ["item", "id"]} to select an earlier command's value. Markers are recognized only in typed identifier/ref argument positions; literal body text and arbitrary Source scope data are never interpolated. Path traversal is bounded to returned object/list structure. Referencing an ItemRef requires a complete reference from an earlier result, not manufacturing a guessed revision. Reject forward references, unknown aliases, extra marker keys, and wrong result types.

All standalone operation validations apply inside a batch. A dependent command's expected revision is the revision produced earlier in the transaction; captured references identify the actual revision used. The outer receipt contains ordered child values and the complete affected sequence range. Child commands do not require or allow request_id. Any failed child rolls back every child and the receipt.

## 8. Read/query surfaces and limits

list_items supports kind, state, tags_all, goal_id, source_id, external service/namespace/object identity, work_key, and related_to. source_id matches the original capture Source or any recorded acquisition Source; it is not limited to the immutable original source_ref. get_item returns current or exact historical revision. lookup_work resolves a Goal key or a Task key within goal_id. list_links returns validated inbound/outbound structured relationships. search_text supplies bounded lexical excerpts with filters and explicit truncation.

File-like reads expose /sources, /observations, /concerns, /assessments, /goals, /tasks, /guidance.md, /scripts, and /history. list_paths, read_text, and search_text never mutate files. Ordinary pagination is best effort under concurrent changes; the change feed is the durable incremental mechanism.

Initial configurable maxima:

| Resource | Default | Maximum |
| --- | --- | --- |
| list page | 50 records | 200 records |
| context response | 64 KiB | 256 KiB |
| text read | 200 lines / 32 KiB | 1,000 lines / 128 KiB |
| authored item body | — | 256 KiB UTF-8 |
| canonical guidance | — | 32 KiB UTF-8 |
| execution output | 128 KiB | 512 KiB |
| host calls per execution | 100 | 1,000 |
| batch | — | 50 operations / 512 KiB |
| lease | 10 minutes | 1 minute–60 minutes |

Configure interpreter memory/instruction/wall limits, host callback deadlines, SQLite busy budget, and decoded-value budgets separately. Exact runtime limit fields follow the pinned Monty version. These are starting product defaults to measure, not claimed optimal settings. Truncation always carries an omission flag or continuation; no silent "complete" response after a limit.

Retrieval counts measure content materialized to the caller, not reasoning or verification. Count each unique exact revision at most once per host response; listing only IDs does not count. Update counters outside item revisions and semantic feed. Counter write failure does not turn a successful read into a semantic mutation failure; diagnostics can record it.


---

## Package document: docs/04-storage-and-workers.md

# 04 — Storage, coordination, and worker protocol

This chapter specifies behavior for several agent processes using one local vault. The Rust host owns persistence, validation, history, and concurrency. Monty programs compose bounded host operations. The calling agent continues to use its own external tools.

## 1. Authoritative storage

Use one SQLite database per vault, on a local filesystem, with separate connections for concurrent CLI processes. Enable and verify `foreign_keys=ON` on every connection before opening a transaction, WAL mode, `synchronous=FULL`, and bounded busy waits/retries. WAL supports concurrent readers and a single writer; it does not support several hosts opening a database over a network filesystem. See [SQLite WAL](https://www.sqlite.org/wal.html) and [isolation](https://www.sqlite.org/isolation.html).

Pin a maintained SQLite build containing the WAL-reset fix: upstream documents the fix in 3.51.3 and later, with backports in 3.44.6 and 3.50.7. This matters for this design's multiple local connections. Verify the actual linked SQLite version when packaging the Rust binary. [SQLite's WAL-reset explanation](https://www.sqlite.org/wal.html#walreset)

`FULL` is the default durability choice because a successful operation receipt should survive an operating-system crash or power loss, subject to filesystem and hardware synchronization guarantees. In WAL mode, `NORMAL` can lose committed transactions in those failures. This is a requirement to implement and validate, not a claim of completed power-loss testing. [SQLite synchronous settings](https://www.sqlite.org/pragma.html#pragma_synchronous)

The logical storage groups are:

| Group | Authority and constraints |
| --- | --- |
| Vault metadata | Stable vault ID, current instance epoch, schema version |
| Items and immutable revisions | Six kinds; canonical Markdown body and structured envelope; one public `revision` |
| Relationships and unique keys | Validated exact references, canonical task ownership/dependencies, capture identities, goal/task work keys |
| Task attempts | Owner, random token, deadline, claim-time references, result and late-evidence references |
| Requests and changes | Successful request receipts; ordered semantic change log |
| Configuration | One versioned vault guidance document; named script definitions and revisions |
| Intake/review bookkeeping | Source scan reports, Concern review facts, explicitly scoped checkpoints |
| Retrieval aggregates and search | Separate access counters; rebuildable text index |

These are logical groups, not a demand for one table per row. Current state is authoritative; immutable revision snapshots reconstruct exact references. Full event sourcing is unnecessary. JSON is suitable for optional metadata, but must not hide constraints such as task ownership, dependency validity, or uniqueness from the domain service. Operative prose has one authority: the Markdown body. Do not repeat it in JSON action, outcome, conclusion, or instruction fields.

Each changed item receives one new public revision. Reads, lease renewal, counters, and checkpoint updates do not increment it. An internal definition fingerprint may exclude incidental state changes and tags when comparing the operative definition supplied to a worker. The host computes it; callers cannot set it, and it does not become a second public revision system.

## 2. Local transaction and retry boundary

Every semantic host operation commits its current-state mutation, immutable history, semantic change entries, and successful request receipt in one short transaction. Revision-checked writes compare `expected_revision` with the current record inside that transaction. Task-claim selection uses a writer transaction such as `BEGIN IMMEDIATE`; it must never be implemented as a separately committed list followed by update.

A bounded `apply_batch` can atomically combine a fixed allowlist of local commands. For example, persist result Observations and complete their Task, or create/reuse Goals and record a Concern review before advancing its checkpoint. Validate the whole batch and roll it all back if any command fails. The outer request ID is the replay boundary; child commands have no independent receipt namespace. Exclude claim acquisition, renewal, and release from the general batch; use their dedicated operations.

Arbitrary Python execution is not a transaction. If the first two host calls commit and a later statement fails, those commits remain. Never hold a database transaction while Monty computes, prints, waits for input, or suspends for another host operation, or while the agent invokes an external tool. The execution result must preserve known receipts and identify unresolved dispatched mutations so callers can recover partial or uncertain outcomes.

### Idempotent requests

Require a caller-stable `request_id` for mutations. Its namespace is `(vault_id, actor_id, request_id)`. Store the operation name and a hash of all validated semantic arguments, using documented canonical serialization. Object keys sort deterministically; arrays remain ordered unless the contract explicitly declares them sets.

Inside the transaction, look up the request before checks that would reject its previously committed result because current state has changed. A matching operation/hash returns the original result; a different operation or hash fails with `IDEMPOTENCY_CONFLICT`. Otherwise validate authority, expected revisions, ownership, and domain rules, then commit the operation and receipt together. Ordinary read callers cannot recover secret-bearing work receipts by bypassing the operation's capability requirements.

This replay ordering matters when a successful completion is retried after lease expiry. A claim receipt also remains a receipt for the original attempt; replay never creates fresh ownership. Expose `replayed` and return current claim status separately from the historical result.

A successful semantic no-op still passes normal authorization, revision, and ownership validation and records its receipt. It returns `changed=false` without a new item revision, meaningful-change timestamp, or semantic event. A new scan/report occurrence may be a new bookkeeping fact even if the captured external content deduplicates. Reading identical content does not prove a fresh external check.

No receipt visible at a read means only that no committed receipt was visible then. An in-flight invocation may still commit. Retry an uncertain mutation with the same actor, key, and arguments. Keep successful receipts for the life of the first-release vault; future pruning needs an explicit deduplication horizon.

### Business deduplication

Request identity is separate from intended-work identity. Stable Goal work keys group the intended outcome, subject, and recurrence; they must not simply encode every new Observation ID. Terminal Goals keep their keys reserved. A genuinely new occurrence receives a new explicit key.

`create_item` requires a work key for Goal and Task. Keys are unique within vault, kind, and scope; a Task's scope is its owning Goal. The same key and same initial creation intent return the existing record. Different initial intent fails with a conflict containing `existing_ref`; a planner reads and deliberately revises that record or chooses a genuinely new work key. Compare the stored initial intent, not an incidental later state change. Capture deduplication follows validated external provenance and body, independent of which Source recipe encountered it; acquisition provenance can record several Sources without duplicating evidence. Store a unique Source–Observation association for discovery; a newly added association is a semantic discovery event, while repeated acquisition reports remain bookkeeping.

## 3. Claims and exact context

`peek_next_task` is advisory. `claim_next_task` atomically selects one eligible Task: its Goal is active, its state is ready or its former claim has expired, every current prerequisite is done, `not_before` has passed, required capability hints match, and neither Task nor Goal requires recovery reconciliation. Cancelled prerequisites do not count as done. Dependencies stay within one Goal and must be acyclic.

Order candidates deterministically by explicit priority, creation sequence, and ID. Retire an expired attempt before creating its successor. Persist one current attempt with a cryptographically random opaque token, owner, absolute UTC deadline, and attempt number. Commit the claim, Task revision/history, change, and receipt together. Recommend a ten-minute default lease, configurable within bounded limits; the lease is not the duration of a database transaction.

The attempt pins the exact post-claim Task `ItemRef` returned to the worker, the Goal `ItemRef`, and the vault-guidance revision supplied at claim time. Historical item snapshots exclude secret claim tokens. The claim response contains the token; ordinary item reads, text views, search, exports, and other actors' receipt reads do not. Actor labels identify cooperating local invocations and request namespaces; they are not authenticated human identities or an operating-system security boundary.

`get_claim_status(task_id, attempt_id)` returns current/expired/replaced/completed/revoked/released status, `owned_by_caller`, expiration, check time, and current Goal state, without a token. Ownership compares the attempt's recorded actor with the caller even for historical attempts. `current` additionally requires the attempt to be the active claim with a deadline strictly later than host time.

The worker builtin checks that status is current and owned before presenting a claim as executable. Otherwise it returns `recovery_required`. Claiming and context retrieval are separate calls: if retrieval fails after the claim commits, its receipt remains recoverable. Reusing an old empty-queue receipt also returns the old empty result; a new poll needs a new request ID.

The status is a point-in-time observation. Host wall-clock jumps can affect expiry recognition, and no local check fences the agent's unrelated external tools. A replaced token can never regain authority over the current Task, even if the clock later changes.

### Renewal, results, and transitions

Renew, release, and complete require the current owner/token and a strictly unexpired deadline. Equality means expired. Renewal extends from host now and cannot revive an expired attempt; it updates lease metadata without producing a new item revision or semantic change.

Freeze a Task's operative definition and dependencies while claimed and after it becomes terminal. Changing a claimed Task to ready, blocked, or cancelled requires explicit revocation, which closes the attempt and invalidates its token atomically. Terminal definitions/results stay frozen; ordinary tags and nonoperative `related_to` annotations remain possible under the model's validation rules.

Pausing a Goal prevents new claims but allows a current owner to record already completed work. Return that the Goal is paused. Pause is not revocation. If the Goal definition changed during legitimate work, accept a valid Task result and return a host-derived `definition_changed` signal relative to the claim-time Goal reference; the result does not automatically satisfy the revised Goal. Preserve its exact evidence and Assessment references.

Goal completion is a separate explicit decision. It requires all owned Tasks to be terminal, with any outstanding cancellation explicit, including cancellation in the same bounded batch. Record the exact pre-transition Goal revision evaluated, the guidance revision considered, the evaluation, and exact supporting references. Validate the supplied expected Goal/guidance versions so a concurrent edit cannot silently change the definition being accepted. The resulting terminal Goal revision contains that evaluation. No Task completion automatically completes a Goal or closes an external ticket.

### Failure and external effects

Expiry ends state-changing ownership; it does not erase evidence. An expired worker may append an Observation associated with its old attempt, marked late, but cannot complete, release, or renew the current Task. A successor reads prior attempts before repeating work. The database guarantees one current local claim, not exactly-once execution of external actions.

For example, a worker may create a draft PR and lose its response before recording success. Its successor searches the provider for a stable artifact marker before creating another PR. The first worker may later report the URL as late evidence. The successor can verify and reuse it.

Use a small attempt-evidence convention: stable effect key, intended target/action, provider idempotency key or artifact marker where supported, attributed outcome such as pending/unknown/confirmed, and result references. Keep the effect key across attempts. Record intent before the external request where feasible and the observed receipt promptly afterward. Intent is not proof of an effect. This convention uses existing attempt evidence and Observations; it adds no effect ledger or action broker.

Use finite automatic retry budgets, explicit backoff through `not_before`, and a blocked state after exhaustion. Configure these in the runner/worker recipe and expose prior attempt counts. The host starts no scheduler or sleeping worker. Separate working trees or runner-owned resource locks may be needed when independent Tasks edit the same checkout; Task leases alone do not serialize all external resources.

## 4. Reads, changes, and checkpoints

Assemble a bounded context pack from one short read snapshot, returning its watermark and exact included references. Include the Task, Goal, current full vault guidance, prior attempts, dependency results, and selected evidence/Assessments with omissions visible. Release the transaction before guest computation. If essential Task/Goal content plus guidance exceeds the budget, return a structured budget error; do not silently remove guidance. SQLite's read-snapshot behavior supports this design. [SQLite isolation](https://www.sqlite.org/isolation.html)

Use indexed filters, full-text search, and explicit relationship queries. Ordinary list/search cursors bind vault, epoch, filters, ordering, and position. Pagination is best effort under concurrent changes; it is not an indefinitely held historical snapshot. Keep simple retrieval counts/last-returned time outside item revisions and the semantic feed. Detailed access logs are optional. Returned-to-Python is measurable; understood, verified, and used-in-a-decision are not implied.

Semantic changes receive an ordered per-vault sequence in their mutation transaction. Capture a high-water sequence on the first page; all continuation pages scan through the same high water. With filters, advance to the last **scanned** sequence, including empty matching pages. Report whether scanning remains incomplete. A cursor binds vault, epoch, subscription, and position. Return a page next_cursor only while that fixed window is unfinished, plus an always-present checkpoint_cursor bound to the last scanned position. Only the latter is a durable acknowledgement token; using it for the next poll opens a new bounded window. Reading never acknowledges processing.

Explicit consumer checkpoints use compare-and-swap on their prior cursor. Bind the consumer to its normalized filters and processor semantic version; a new subscription or changed interpretation requires a new consumer/rescan decision. Advance only after resulting work and review facts are durable, preferably in the same local batch when coupled. Keep receipts, retrievals, lease heartbeats, repeated scan/review bookkeeping, and checkpoint updates out of the semantic feed so consumption does not wake itself indefinitely. Adding a previously absent Source–Observation association emits one source_observation discovery event, without changing the Observation revision; otherwise a source-filtered consumer could miss an old capture newly acquired through its Source. Evaluate feed filters from immutable event data/referenced versions, never current mutable rows. Resulting Observations, authored Source/Concern/guidance edits, and work changes do appear. Script catalog changes stay outside this feed in v1.

Source acquisition checkpoints are a different contract: provider-opaque progress scoped to a Source definition, stream/query, and acquisition purpose. They use CAS but have no numeric ordering assumption. Advance only after returned observations are durable; ad hoc investigation must not advance background coverage. A successful empty scan, partial scan, and failed/unavailable scan remain distinguishable. Internal storage helpers may be shared with consumer checkpoints; public meanings must stay separate. First release uses an intake owner by runner convention plus CAS/deduplication, without source leases.

Do not prune change history initially. Future expired cursors must fail with `RESYNC_REQUIRED`. Time passing alone emits no semantic event; callers need timers or bounded polling for `review_after`, lease expiry, and `not_before`.

## 5. Backup, migration, and recovery

Use SQLite's online backup API or a documented consistent snapshot operation, not a copy of the live main database that ignores its WAL. Store schema version and perform bounded transactional migrations with a backup first. [SQLite backup API](https://www.sqlite.org/backup.html)

Restore is an administrative, quiesced operation: stop relevant workers/connections, restore the consistent snapshot, rotate the instance epoch, and revoke outstanding claims/checkpoints before reopening the vault. Preserve prior ownership and origin metadata as history. Old receipts may still describe historical operations; they cannot grant live ownership after restore.

A backup cannot undo external effects that happened after its cutoff. A Task ready in the snapshot may already have created a PR later. Therefore place **every unfinished restored Goal in paused state and every unfinished restored Task in blocked state**, including previously ready work. Record host-owned recovery metadata with snapshot origin, previous state, and reconciliation reason. Terminal history remains terminal.

A work-authorized agent may inspect external state, then explicitly resume or cancel work with a nonempty reconciliation note. Both Task and owning Goal must clear their recovery condition before claiming. Frontmatter, ordinary edits, or a parent Goal's resumption cannot clear a Task's condition implicitly. Goal cancellation, like completion, requires every owned Task to be terminal and every necessary child cancellation to be explicit. This is an explicit recovery step, not a required human approval. Markdown exports follow the narrower knowledge-transfer contract in chapter 05 and do not restore operational state.


---

## Package document: docs/05-files-and-delivery.md

# 05 — File views, portable content, and delivery boundaries

The first release should make the vault comfortable for agents that work with files while keeping SQLite responsible for coordination. Markdown is the canonical authored body of each item, the readable view, and the content-transfer format. Ordinary host filesystem edits are not a second authority over a live queue.

## 1. Virtual file interface

Provide stable paths using item IDs:

| Path | Contents |
| --- | --- |
| `/sources/<id>.md` | Retrieval recipe, scope, and structured configuration |
| `/observations/<id>.md` | Captured material, capture metadata, and external provenance |
| `/concerns/<id>.md` | Standing intent and lifecycle |
| `/assessments/<id>.md` | Interpretation and exact basis references |
| `/goals/<id>.md` | Desired outcome, acceptance criteria, and work metadata |
| `/tasks/<id>.md` | Action, expected result, owning Goal, and coordination state |
| `/guidance.md` | The current versioned vault guidance document |
| `/index.md` and directory indexes | Bounded discovery with continuation information |

Title edits do not rename paths. Start with direct `read_text`, `list_paths`, and bounded text-search helpers. Optional Monty file/OS callbacks may expose the same read-only view later, using exactly the same validators and authority checks. A denied or unknown virtual path must never fall through to the real filesystem.

The rendered document contains generated metadata/frontmatter followed by the canonical body, displayed once. A Task's action and expected-result headings are body conventions, not mirrors of JSON prose fields. Similarly, guidance is one Markdown document, not a separate structured instruction string plus independently editable body. An optional authored summary is useful for discovery but never substitutes for the operative body.

Historical reads accept an explicit `ItemRef`; their rendering visibly names the revision. Current coordination state and historical provenance remain distinct. The current state of a prerequisite controls eligibility even when an old reference explains how the Task was planned. A historic text snapshot must not reveal a claim token or imply its past owner can still act.

Edits go through semantic host operations with expected revisions. There is no first-release `write_text` that silently rewrites arbitrary frontmatter, changes workflow state, mutates immutable captures, or modifies guidance without configuration authority. A future parser can provide familiar write syntax only if it delegates to those same operations.

Do not expose the database file, host paths, environment, backups, unrestricted SQL, or real directory traversal to Monty. The host chooses the vault before execution. Cross-vault copying is an explicit caller action; guest path syntax cannot escape into another vault.

## 2. Saved scripts stay small

A named script is an alias, description, Monty-compatible Python source, immutable revision, and optional parameter contract. An explicit maximum capability set restricts it further; a read-only script uses only read. Invoke it with parameters supplied as data in `args`, never interpolated into source. Resolve the alias to one revision at invocation start and report that revision in the execution envelope.

Each invocation uses the ordinary execution path in a fresh runtime, with the caller's vault and capabilities. A script cannot acquire permissions from its author or metadata. Read-only means host mutation calls fail, apart from separately defined retrieval telemetry. No nested saved-script invocation, scheduler, hidden persistent Python globals, or external-tool connector runtime is needed initially.

Ship two understandable builtins: planner.inbox reads bounded changes with current Concern/guidance and prior review context; worker.next calls the atomic claim primitive and checks current ownership before returning context. Queue preview uses the separately named, read-only peek_next_task operation. Reserve the builtin namespace; users may copy source to another alias. Invoking a saved Python script is explicit. Saving, exporting, or reading it never executes it.

Source documents and saved scripts serve different purposes. A Source instructs the calling agent how to use its available external tools. A saved Monty script composes operations over already available vault data. Keeping this boundary avoids storing credentials or introducing a connector execution framework.

## 3. Knowledge export

Support a readable Markdown knowledge pack for selected items, with a manifest and optional script/configuration source. It is suitable for inspection, review, sharing selected context, or deliberate content reuse. It is not an operational backup or a promise that reimport reconstructs the same workflow.

The manifest records format/profile version, origin vault, export time, read watermark, selected exact item revisions, guidance/script revisions when included, content hashes, and reference-resolution status. Preserve origin metadata visibly without presenting it as authority in another vault.

Materialize each bounded pack from one consistent database read snapshot, release the transaction, then render/write files. Set explicit limits on total items, bytes, and historical expansion. If the selection exceeds them, fail with a clear limit error or require explicitly partitioned/partial output. Never quietly combine multiple database snapshots into a pack labeled coherent.

When a selected item points to an exact historical version, include that version if selected or within the configured expansion budget. Otherwise preserve the exact origin reference and mark it unresolved/omitted in the manifest and rendered view. Never substitute the latest version. `/history/<id>/<revision>.md` is a useful representation for included historical snapshots. A partial export is useful for inspection as long as it says what is absent; it does not need a general graph-remapping importer.

An export can include terminal results and nonterminal work as readable knowledge. State labels are historical descriptions at the watermark, not transferable execution authority. Exclude secret tokens, active ownership capabilities, request receipts, internal database paths, and detailed retrieval logs. Attempt summaries may be included if they omit tokens and clearly retain their attribution. Omitted details remain omitted, not silently treated as nonexistent.

Keep the initial format an application-owned Markdown/frontmatter profile with documented fields. An Open Knowledge Format-compatible profile can be added once its exact version and conformance are validated. File-like ergonomics and a canonical body do not require adopting a third-party schema before the first working release. Avoid claiming standards compliance from resemblance alone.

## 4. Deliberate ingestion of new content

First-release ingestion is a convenience around the ordinary API for creating new content or explicitly adopting configuration. It is not an edited-export merge engine. The caller supplies the intended operation and maps useful text/metadata; the importer's filename or frontmatter does not choose authority.

Create new local IDs, revision history, timestamps, and actor attribution. Preserve relevant origin IDs, times, and authors only as attributed provenance. Never accept imported revisions, workflow states, retrieval counts, claim tokens, actor roles, request receipts, or cursors as current local facts. Import does not mutate an existing item simply because its frontmatter names that ID.

The initial mapping is intentionally narrow:

| Incoming material | Permitted deliberate use |
| --- | --- |
| Raw logs, messages, code excerpts, or an exported document | New Observation with explicit capture/origin provenance |
| Authored analysis | New Assessment, using exact existing local basis references supplied by the caller; unsupported assumptions stay visible |
| Source or Concern instructions | Explicit normal configuration creation/adoption with the required policy capability |
| Vault guidance text | Explicit expected-revision guidance update with policy capability; not a side effect of content ingestion |
| Saved Python source | Explicit script save under the caller's permitted mode; never automatic execution |
| Exported Goal/Task | Preserve as historical content/Observation, or manually plan new work through ordinary Goal/Task operations |

Foreign exact references may be kept as origin citations, but cannot masquerade as resolvable local `ItemRef`s. If the caller wants an Assessment with local supporting evidence, it first ingests or selects that evidence, then supplies the resulting local references. A generic import does not invent missing evidence, rewrite history, or automatically map an entire exported graph.

Observation deduplication still applies when validated external capture identity/version/selector matches. If an allegedly identical capture has inconsistent bytes or provenance, report the conflict; do not rewrite an immutable existing Observation. Successful reuse is explicit and does not reset its capture time. A newly retrieved external receipt can itself be a new Observation.

Imported configuration stays ordinary content until an authorized invocation explicitly adopts it. The file's claimed author or origin does not grant policy authority. Imported text and scripts have the same untrusted-input boundary as material obtained from external tools. Reading source instructions does not change the host's capability ceiling, and the tool never starts executing imported work or Python merely because the text was ingested.

Bound input sizes, nesting, document counts, and parser work. Reject path traversal, input-file symlinks escaping the selected root, duplicate conflicting entries, and unsupported protected fields. Treat Markdown links as text unless the caller explicitly requests a bounded local-file import; do not fetch URLs or follow arbitrary links automatically. A large ingestion can be explicitly partitioned into normal bounded batches with resumable request IDs. Report committed progress accurately if a later batch fails.

## 5. Export, backup, and deferred scope

| Operation | What it preserves | What it allows afterward |
| --- | --- | --- |
| Markdown knowledge export | Selected authored content, origin metadata, and visible exact-reference coverage | Inspection and deliberate creation/adoption through ordinary APIs |
| SQLite backup | Consistent database state including history, requests, attempts, and internal coordination records | Explicit quiesced restore with epoch rotation and reconciliation |
| Ordinary revision-checked edit | One authorized change to a current record | Continued local workflow subject to its existing rules |

Defer edited full-snapshot merge, two-way editor synchronization, imported executable queues, preservation of foreign operational IDs, general revision/graph remapping, and automatic procedure installation/execution. These are distinct features with significant conflict and ownership semantics. The first release remains useful without them: an agent can inspect text, capture evidence, maintain intent, retrieve reusable analysis, and coordinate local workers.

## 6. Delivery acceptance checklist

The following are implementation acceptance criteria, not tests claimed to have passed in this handoff:

| Area | Required observable behavior |
| --- | --- |
| Single authority | Editing canonical body through the API changes one revision; no conflicting duplicate operative prose exists |
| Concurrency | Competing processes cannot obtain two current claims for one Task |
| Retry recovery | A lost successful completion response replays after expiry; an old claim receipt cannot restart work |
| Partial execution | A later Python failure preserves earlier receipts and accurately identifies committed/uncertain calls |
| History | Claimed context and Goal evaluation reconstruct exact prior item/guidance revisions |
| Worker result | Expired workers can retain late evidence but cannot change current outcome |
| Guidance | Work/read modes cannot update guidance; standard worker context includes current guidance |
| Change consumption | Filtered empty pages advance scanned cursors; checkpoint CAS prevents skipped uncommitted effects |
| Capture intake | Repeat captures deduplicate across Sources; failed/partial scans do not claim complete coverage |
| Knowledge pack | Every exact reference is resolved to its stated revision or visibly omitted; no tokens escape |
| Ingestion | Foreign IDs/state/authority cannot overwrite local records or create an executable imported queue |
| Recovery | Restore rotates epoch and blocks all unfinished work until explicit work-authorized reconciliation |

Implement the smallest vertical slice first: Rust CLI → bounded Monty execution → validated host operation → SQLite transaction → readable item view. Then add concurrent claims/receipts, coherent context retrieval, Source/Concern bookkeeping, and narrow file delivery. Treat the runtime feasibility checks and any illustrative spikes elsewhere in this package according to their stated limits; they are not evidence that this full contract has been implemented.


---

## Package document: docs/06-rust-runtime.md

# Rust implementation and Monty runtime boundary

## Decision

Implement the CLI, domain rules, SQLite persistence, metadata, worker coordination, and Monty host callbacks in **Rust**. Keep embedded Python as the small scripting language exposed to agents through Monty. Python is not the host implementation or a required production service.

Use `monty-pool` to run a separately packaged `monty` worker executable. This is Monty's recommended Rust interface for untrusted guest code; its in-process `monty` crate is a different embedding choice with a different crash boundary. This choice is consistent with a local CLI: each CLI process can create a small local pool, execute a script, and exit. A persistent daemon is not required for correctness. [Rust integration guide](https://pydantic.dev/docs/monty/quickstart/rust/)

One execution selects one vault before the guest starts. The guest cannot switch vaults, open the database file, acquire arbitrary host capabilities, or invoke external MCP tools. The calling agent uses its own tools to acquire material, then passes observations to this application. Sources describe that acquisition process; they are not runtime plugins that gain network authority.

## Keep the implementation small

Start with one Rust package containing a reusable library and the CLI binary. Use internal modules to separate responsibilities; split crates only when the implementation benefits from it.

| Module | Responsibility |
| --- | --- |
| Domain | Six record kinds, revisions, validation, task state transitions, deduplication, guidance updates, and typed command results |
| SQLite storage | Migrations, indexes, short transactions, atomic claims, idempotency receipts, historical revision access, and event metadata |
| Runtime adapter | Plain-value conversion, `ctx` imports, stub delivery, suspension dispatch, limits, and worker lifecycle |
| CLI | Vault selection, caller/session context, stdin and JSON argument handling, stable output, exit codes |
| Scripts | Named Python source, description, parameters, and script revision; execution through the same runtime adapter |
| Interchange | Narrow Markdown ingestion/export and backup/restore commands defined by the storage contract |

The domain service must not depend on Monty types. Convert `MontyObject` into bounded domain inputs at the adapter, call the same domain methods used by the CLI, then encode the result. This makes the persistence and coordination rules testable without an interpreter. It also permits a later alternate interface without maintaining separate business rules.

Use a supported SQLite Rust binding with a verified bundled SQLite build. Apply the storage chapter's requirement for a WAL-race-fixed SQLite release or documented backport; checking the Rust crate version alone is insufficient. Record the actual SQLite version in build diagnostics. This chapter does not select an unverified Rust binding version.

## Concrete upstream baseline

The checked baseline is Monty **1.7.0**, released 2026-11-24, with tag `v1.7.0` resolved to commit `46a2daa8a6273216bd3969d23576bfcfa998b460`. Its workspace declares Rust edition **2024**, minimum Rust **1.98**, and exact internal Monty version pins. Use exact matching `monty-pool`, `monty-types`, and worker versions; do not combine an older Tagore dependency revision with current Monty API examples without a deliberate compatibility exercise. [Release](https://github.com/pydantic/monty/releases/tag/v1.7.0) · [Pinned manifest](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/Cargo.toml)

The accompanying `runtime` directory pins the two Monty host crates to `=1.7.0`. It does not contain a fabricated lockfile or a locally verified Rust toolchain pin. Resolve dependencies on the first implementation machine, compile, record the actual toolchain, and commit `Cargo.lock`. A declared upstream minimum and a tested application toolchain are separate facts.

## Host module and event dispatch

Expose one host module, `ctx`. Use regular Python dictionaries, lists, strings, integers, booleans, and `None` at the product boundary. Convert IDs, timestamps, record kinds, and statuses to stable plain representations. Do not expose database handles, Rust objects, custom lazy records, executable source objects, or arbitrary Python object graphs as product data.

The pinned Rust API provides `MontyObject` constructors and `ObjectRef` accessors, including a host module constructor. `NamedValues` binds explicit input globals and `CallArgs` exposes callback arguments. Stay on these public APIs rather than `monty_types::unstable`. [Pinned boundary-value source](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-types/src/object.rs)

The adapter's dispatch is narrow:

| Runtime event | Application handling |
| --- | --- |
| Module import | Return the host-created `ctx` module only for the registered module name; deny unregistered host imports |
| Import-stub request | Supply the matching `ctx.pyi`; do not search arbitrary host paths for stubs |
| Function call | Match a registered API method, validate positional and keyword arguments, authorize the operation, and invoke the domain service |
| OS request | Serve only an explicitly implemented virtual-file operation; otherwise deny it |
| Undefined name | Return undefined; do not turn arbitrary names into additional host capabilities |
| Completion | Convert and cap the result, finish the checkout, and return the CLI response |

`Checkout::feed` yields a `TurnEvent`; function and OS calls are answered with `Checkout::resume`, while name lookup uses `resume_name_lookup`. Host module stubs arrive through the `import_stubs` OS request. The adapter can therefore implement imports and callbacks without mounting real files. [Pinned checkout API](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-pool/src/checkout.rs) · [Pinned OS request definitions](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-types/src/os.rs)

For file familiarity, implement the agreed record-path and Markdown operations over the domain service. A virtual path names a record; it is not a path to the SQLite file or a directory that the guest can edit. Do not use writable host filesystem mounts as an alternate mutation route. The same validation, expected revision, lease, and metadata rules must apply regardless of whether an agent uses record-oriented or file-like helpers.

## Fresh executions and named scripts

Each inline execution or saved-script invocation gets a fresh checkout and a snapshot of invocation inputs. Guest code may mutate its own copies without changing the host's retained invocation metadata. Resolve the saved script's current source and revision before execution, and record which source revision ran. Bind its parameters as values rather than interpolating them into Python source. Declare those inputs to the type checker; importing `ctx` does not implicitly declare `args` or other globals.

Keep the saved artifact to Python source plus small metadata. Do not persist a Python heap or Monty snapshot as the vault, a task continuation, or a script's hidden state. Durable state belongs in explicit domain records and operation receipts. A retry begins with current vault data and the prior operation's identity where idempotency requires it.

The first version needs synchronous host callbacks. Async external functions, resumable remote sessions, remote workers, and arbitrary Python dependency installation add no value to this local context-management boundary. Leave those features unexposed.

## Transactions and failure behavior

Validate inputs and operate on SQLite inside short domain transactions. Never keep a SQLite write transaction open while the guest runs, waits on a callback, or performs reasoning. A host callback may apply an explicit bounded batch atomically; sequential callbacks are separate operations unless the public contract explicitly says otherwise. A later Python error does not roll back already committed callbacks.

Stamp canonical IDs, timestamps, actor identity, record revisions, and receipt metadata in Rust. The guest clock and supplied body text cannot choose these values. Retrieval logging is host metadata, and a read must not silently revise a record's content. Task ownership and fence validation are checked by the domain service on every operation that requires them.

This boundary makes a common failure manageable: the database commit can succeed and the worker, CLI, or caller can lose the reply. Retry with the same operation key and retrieve the stored outcome. Do not replay a complete script automatically after a transport error; it may have committed several independent callbacks already. The domain idempotency contract, not interpreter replay, determines what can safely repeat.

## Bounds and authority

Monty is a language sandbox. A subprocess adds crash isolation, but does not by itself constitute an OS container or prevent a compromised process from using its operating-system identity. Host callbacks run with host authority and remain part of the trusted implementation. [Security model](https://pydantic.dev/docs/monty/concepts/security/)

Apply explicit limits at both sides of the boundary. Guest execution has memory, execution-duration, recursion, suspension, and sleep budgets. The pool needs finite checkout and protocol-turn deadlines and a bounded decode budget. Application code additionally needs an invocation deadline covering host work, bounded SQL waits and result counts, conversion-depth and byte limits, source-size limits, and bounded returned/printed text. Monty's execution clock pauses while host calls run, so a guest execution budget alone cannot bound callback latency. [Resource limits](https://pydantic.dev/docs/monty/concepts/resource-limits/) · [Pinned pool configuration](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-pool/src/lib.rs)

Run blocking SQLite work on a bounded blocking path with database busy and progress controls. A Tokio timeout around a synchronous blocking callback does not interrupt that callback. Before returning a timeout to the caller, attempt to establish whether a mutation committed and preserve every known idempotency receipt. If a dispatched outcome cannot be established, return commit_status=unknown and its stable request identity; do not infer noncommit from a missing receipt. A cancelled or limit-failed guest checkout is discarded; do not continue executing its Python state.

The application supplies the current vault guidance to agents through ordinary context retrieval and task pickup. It enforces its own record, guidance, task, and script operations. It does not claim to stop an agent from posting through a separate Slack tool. Source text, observation bodies, imported Markdown, and script descriptions remain data; they do not acquire authority to rewrite guidance or expand the runtime's callback allowlist.

## Worker packaging

Ship a matching `monty` binary alongside the Rust application, or require an explicitly configured absolute worker path with a startup compatibility check. A Rust executable linked against `monty-pool` is not a complete deployment on its own. Resolve the packaged worker independently of the current working directory, and record its version and artifact hash in release metadata.

The pinned `monty-runtime` package produces the `monty` binary and supports a worker build without its default standalone CLI feature. A release build can therefore use `cargo build --locked --release -p monty-runtime --no-default-features` from the recorded upstream commit. There is no need to ship a CPython host service or install Python dependencies into the guest. Test this packaging path on each supported operating system. [Pinned runtime manifest](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-runtime/Cargo.toml)

For the initial CLI, one worker per invocation is a reasonable starting point. If startup cost later matters, measure clean checkout reuse before adding a daemon. SQLite coordinates separate CLI processes; an in-memory interpreter pool does not coordinate task ownership across them.

## Validation actually performed and next gate

This handoff verified current primary documentation and the pinned Rust source signatures. The already available Monty executable reported `monty-runtime 1.7.0`. This environment has no `rustc`, `cargo`, or `rustup` on PATH or in the standard toolchain locations checked. **The included Rust code has not been compiled or executed.** It must not be reported as a successful Rust prototype.

The next implementation gate is deliberately small: build and execute `runtime/src/main.rs` against the pinned worker. Its fixture asserts a host module import and stub, declared inputs, nested plain records, fresh invocations, host validation even with type checking disabled, and denied filesystem access. Correct any compilation or API assumptions revealed by that run before implementing the full adapter. Then connect the domain service and execute the concurrency, idempotency, and revision scenarios in the acceptance plan.

Historical Python-hosted Monty experiments, if retained elsewhere as research notes, establish only the behavior they actually exercised. They are not Rust build evidence and are not the implementation scaffold for this package.


---

## Package document: docs/07-implementation-and-acceptance.md

# 07 — Implementation sequence and acceptance gates

These are required implementation and release checks. They are not claimed as completed by this handoff.

## 1. Workspace shape

Start with one Rust package and modules that separate concerns:

    src/
      domain/        types, validation, state transitions, canonicalization
      store/         SQLite transactions, history, receipts, indexes, backup
      runtime/       Monty pool, host dispatch, envelopes, limits
      main.rs        vault selection, execution, script/run/admin commands
    migrations/
    tests/           process-level integration and fixture workflows

Split modules into crates only when a concrete build or reuse need warrants it. Prefer explicit Rust structs/enums for discriminated domain fields; validated JSON for bounded scope/optional metadata; SQL constraints for uniqueness, ownership, and references where practical. The SQLite and Monty adapters must not define divergent business rules.

Use the current maintained Rust toolchain compatible with the pinned Monty release. Commit Cargo.lock when building the application. Verify all runtime package/license/distribution details; include the matching Monty worker and actual linked SQLite version in diagnostics.

## 2. Milestones

### M0 — Resolve and compile the runtime boundary

Compile the included diagnostic scaffold or a smaller equivalent against the pinned upstream Rust APIs. Demonstrate import of ctx, .pyi delivery to the checker, ordinary values in/out, allowed callback dispatch, denied unknown callbacks/OS access, finite resource limits, and fresh session isolation. Test termination and cleanup of an interrupted worker. Record the precise versions and executable provenance.

This is the first empirical gate because the handoff environment could not compile Rust. Fix integration code when compilation reveals API details. Do not change host language as a shortcut.

### M1 — Durable vault core

Implement vault initialization, item/history schema, guidance, single-operation transaction wrapper, typed reads, optimistic revision edits, immutable Observations, capture identities, work keys, and successful receipts. Add migrations and a version diagnostic. Run the core service without Monty first to isolate persistence errors.

Complete one real create/read/replay round trip through the Rust CLI and Monty callback before broadening features.

### M2 — Safe worker coordination

Implement state validation, Task ownership/dependencies, atomic claim, attempt history, live claim status, renewal, release, completion, late evidence, Goal completion, and bounded context packs. Freeze terminal definitions; distinguish Goal pause from claim revocation. Include the worker.next builtin.

### M3 — Recurring intake and planning

Implement Sources, scan reports/progress CAS, Concern review facts and due deferrals, assessments and exact basis, change-feed pagination, consumer checkpoints, and bounded batches. Add the planner.inbox builtin. Use bounded synthetic Sentry and support data, with no actual external side effects.

### M4 — Usability and operational completion

Implement virtual paths/search, saved scripts, Markdown export, deliberate new-content ingestion, backup/restore recovery, packaging, and diagnostics. Keep v1 ingestion narrow. Demonstrate recovery using the real CLI and multiple processes. Measure representative prompt/output sizes and query latency; adjust defaults based on evidence.

## 3. Required correctness tests

| Area | Required acceptance evidence |
| --- | --- |
| Creation/history | Six valid kinds round-trip; invalid fields/states rejected; every returned ItemRef reconstructs the exact version. |
| Policy separation | Work-only invocation cannot edit Source, Concern, or guidance through any callback, script, batch, or import path. |
| Observation identity | Same capture reuses; changed provider version creates new; different selector stays distinct; conflicting body under exact identity fails; multiple Sources do not duplicate the capture; a new Source association emits one discoverable event and repeat scans do not. |
| Work keys | Two independent planners converge or receive an explicit conflict; revised existing work is never overwritten by repeated creation; completed key stays reserved. |
| Revision conflicts | Competing body edits permit one winner; stale no-op still fails validation; valid no-op gets a receipt without revision/feed changes. |
| Atomicity | Inject failures before receipt/state commit and between batch steps; history, changes, state, and receipts remain all-or-nothing for each transaction. |
| Two-process claim race | Several independent processes contend for one eligible task; exactly one live token wins. Repeat with expired prior ownership and dependency gating. |
| Claims | Equality at deadline is expired; renewal cannot revive; stale/replaced/revoked token cannot complete; replayed receipt checked as historical; empty poll replay remains empty. |
| Exact claim context | Attempt pins post-claim Task, preexisting exact Goal, and guidance supplied; history reads match their actual bytes. |
| Pause/terminal | Paused Goal blocks new claims but accepts current owner results; claim revocation is explicit; terminal item definition/result frozen; Goal terminal requires every Task terminal; new Task creation under a terminal Goal fails. |
| Goal acceptance | Concurrent Goal/guidance change rejects stale finish; evaluation and exact pre-transition references preserved; Task success alone does not complete Goal. |
| Dependencies | Same-Goal only, cycle detection, cancelled predecessor not satisfied, claimed definition frozen. |
| Late evidence | Old owner can append attributed late evidence; cannot reacquire authority or complete successor attempt. |
| Guidance/context | Current complete guidance is mandatory; omitted optional content visible; impossible mandatory budget returns an error; one coherent read snapshot. |
| Assessment provenance | Basis pins exact versions; competing active claims supported; supersession updates old pointer only; retract does not erase history or auto-cancel work. |
| Scans | Complete-empty differs from unavailable; partial coverage remains partial; stale CAS/changed scope cannot advance; captures durable before coverage; old in-flight report retained honestly. |
| Reviews | Many-to-many inputs/goals; no-action scoped to Concern; deferral due by time; explicit superseding fact clears reminder; old Concern revisions not treated as current. |
| Change feed | Concurrent writes above first-page high water withheld; empty filtered pages advance by last scanned; consumer/filter/epoch mismatch fails; page tokens cannot acknowledge; completed/empty windows return checkpoint tokens; new polls see later events; immutable event filtering survives later mutations; reads never acknowledge. |
| Bookkeeping | Reads, renewal, receipts, repeated scans/reviews, and checkpoints do not recursively feed the semantic stream; the one-time Source association discovery exception is explicit. |
| Saved scripts | Alias/version CAS, argument validation, capability intersection, readonly mutation denied, reserved aliases, fresh sessions; no nested execution. |
| Failure/uncertainty | Preserve earlier receipts after guest error; post-dispatch transport loss returns unknown until resolved; retry same key converges without double mutation. |
| File views | Exact history visible; path traversal/cross-vault tricks denied; no token/credential leakage; ID/frontmatter editing cannot mutate host state. |
| Export/ingestion | Bounded faithful body+refs, explicit omissions, path/reference validation, incoming queues never activated, policy required for adopted config. |
| Backup/restore | Consistent WAL-aware backup; epoch rotation; old tokens/cursors invalid; every unfinished Goal paused and Task blocked until separately reconciled. |
| Resource budgets | Oversized input/result and excessive callback/compute budgets produce bounded failures; database is not locked during arbitrary guest computation. |
| Packaging | Clean-machine install finds matching worker; reports linked SQLite; test supported platforms; absence/mismatch produces actionable diagnostics. |

No stress-test iteration count proves the absence of all races. Use targeted synchronization barriers to exercise the specific interleavings, plus bounded repeated real-process checks. Use fault injection around transaction and reply boundaries. Avoid tests that merely duplicate implementation branches without testing an invariant.

## 4. End-to-end scenario gates

**Sentry investigation.** Create Source and Concern; capture a synthetic issue and code evidence; record scan; review and reuse one stable Goal; create a diagnosis Assessment and dependent Tasks; contend with two workers; complete with a synthetic draft-PR receipt; explicitly evaluate Goal completion. Then replay intake/claims/results and prove no duplicate intended work. Introduce a later provider update and verify historical references still resolve.

**Support response.** Ingest a request and follow-up from a support Source; combine them in one review; create a response Goal; draft text as a result Observation; complete without posting. Add a Concern with a different priority and show that the original no-action decision does not globally dismiss the message. Test a deferred decision becoming due without a new item event.

**Interrupted external action.** Record an intended artifact marker, simulate an external result followed by lost acknowledgement, expire/reassign the Task, append late evidence, verify the replacement observes/reuses the result, and confirm the old token cannot complete. Do not claim exactly-once external actions.

**Restored vault.** Restore a snapshot taken before a simulated external result. Prove ready and claimed work are both held for reconciliation; an agent can inspect evidence and explicitly resume or cancel. Show that same-vault backup identity does not preserve live claims across instance epochs.

## 5. Scope that should remain deferred

No first-release network API, remote worker service, automatic polling daemon, generic connector credential manager, automatic policy interpreter for external tools, semantic truth/contradiction solver, automatic replanning graph, vector database, external action broker, cron engine, editable authoritative Markdown, or merge of a modified full vault snapshot.

Build extension seams through stable IDs, versioned contracts, service boundaries, and clear provenance. Do not prebuild every future backend or abstraction. A second storage backend is justified only by a concrete deployment need after the local implementation works.

## 6. Release evidence

Ship a concise report with actual compiler/OS/SQLite/Monty versions, commands, passing tests, known failures/limitations, fixture workflow outputs, and package checksums. Explain which tests used simulated external systems. Record throughput/context-size measurements only after measurement; do not infer token-saving percentages from the code-mode pattern.

The handoff's reviews/VALIDATION.md describes its own documentation/fixture checks separately from this future implementation evidence.


---

## Package document: contracts/README.md

# Contract map

These files specify a proposed application API, not a completed implementation.

- context_api.pyi: functions in the guest ctx module. Host validation remains authoritative; returning dict values is deliberate to keep the Monty boundary simple.
- record.schema.json: returned item envelopes for the six kinds. The authored fields accepted by create_item are the subset in chapter 03. Host-owned fields cannot be injected through creation, updates, imports, or batch markers.
- batch.schema.json: bounded batch envelope and alias-marker syntax. It does not replace per-operation argument validation.
- relationships.md: relationship direction, reference semantics, and query requirements.

Schema checks do not prove race safety, exact historical resolution, state-transition validity, or permissions. These are Rust service invariants tested against SQLite.

## Canonical argument and body rules

Use UTF-8 text without Unicode normalization or silent Markdown rewriting. Normalize CRLF to LF only when the caller explicitly requests ingestion normalization; record that normalization before hashing. Otherwise hash exact captured UTF-8 body bytes.

Canonical mutation arguments use sorted object keys, explicit normalized defaults, signed 64-bit integers, exact strings, and ordered arrays except these declared sets: tags, related_to, source_ids, dependencies, capability hints/requirements, exact basis/concern/result/evidence ref lists, and script max_capabilities. Sort and deduplicate those sets by canonical serialized value before hashing. Operation name is included. Never sort an arbitrary Source scope/args array, an operation list, or a result-marker path.

The request namespace is vault + actor + request ID. Canonical creation intent uses the same normalization and excludes only request/host-assigned data. Provider identity strings are case-sensitive unless a particular service normalization is explicitly documented by the caller's Source definition. Reject unsupported value types before hashing.

## Returned values

All calls use the envelope in chapter 03. Item-returning get/create/revise/set-state/complete/finish responses contain both item and a host-produced ref. That ref is exactly {vault_id, id, revision} for the returned item. Creation adds created and matched_by. Batch alias paths refer to the child value, not its outer envelope, so ["ref"] can select a newly created exact reference.

Read pages use {items, next_cursor, truncated}; a null next_cursor means the scan is exhausted under that endpoint's pagination semantics. changes additionally supplies high_water, scanned_through, complete, subscription, and an always-present checkpoint_cursor. Its next_cursor continues an unfinished fixed window; checkpoint_cursor is the resumable last-scanned position accepted by put_checkpoint and by a new changes poll. Context packs supply subject_ref, items, guidance, snapshot_seq, included_refs, omissions, next_due, and budget_bytes.

Claim values use {task, task_ref, goal_ref, attempt_id, token, expires_at, guidance_revision}; an empty queue yields null. get_claim_status uses {status, owned_by_caller, expires_at, checked_at, goal_state}. Only a current status with owned_by_caller=true is executable. Claim tokens never enter normal item/history/search/export results.

Guidance uses {body, revision, updated_at, updated_by}. Script reads return alias, revision, description, code, args_schema, max_capabilities, and host metadata. Script writes return the same definition plus receipt. A request ID supplied to get_receipt is scoped to the current actor; privileged cross-actor diagnostic access is not part of the guest API.

For record_scan/record_review and checkpoint shapes, use the field definitions in chapter 03 and examples/intake_report.json / examples/review.json. Operational report IDs are not domain item IDs. get_source_progress and get_checkpoint return revision/version 0 with an unbound cursor for a new stream. record_scan returns scan_id and optional progress; record_review returns review_id. Ordinary callers cannot override host attribution/timestamps.


---

## Package document: contracts/relationships.md

# Canonical relationships

All domain items and their evidence references belong to one vault. Cross-vault material is deliberately ingested with origin metadata; foreign references cannot be passed as if locally resolvable.

| Owner / field | Target | Meaning |
| --- | --- | --- |
| Observation.source_ref | exact Source revision | Recipe used for the original capture. Further acquisitions are scan facts. |
| Concern.source_ids | current Source identities | Candidate retrieval recipes; not ownership or automatic subscriptions. |
| Assessment.basis | exact item revisions | Material actually considered; may be empty for an explicitly unsupported hypothesis. |
| Assessment.superseded_by | exact active Assessment at transition time | Replacement selected explicitly; updates predecessor only. |
| Goal.concern_refs | exact Concern revisions | Motivating standing priorities. Empty for directly requested work. |
| Goal.basis | exact item revisions | Context used to formulate the outcome. |
| Goal.result_refs | exact item revisions | Evidence considered when explicitly evaluating completion. |
| Goal.evaluated_ref | exact preceding revision of itself | Goal definition evaluated by finish_goal. |
| Task.goal_id | current Goal identity | Exactly one owner; immutable. |
| Task.dependencies | current Task identities in same Goal | Eligibility constraints; acyclic; current done state required. |
| Task.basis | exact item revisions | Selected context for the action. |
| Task.result_refs | exact item revisions | Returned result evidence. |
| Item.related_to | current item identities | Nonoperative contextual links; never creates dependency or authority. |

Validate kind restrictions where stated and existence of every exact reference. General basis/result references may point to any existing kind, but do not promote observations into instructions. For self-reference, only older revisions exist when authoring; never allow fabricated/future revisions. Host-created evaluated_ref is the narrowly defined completion case.

Source acquisition also maintains a unique Source–Observation association, distinct from the original source_ref and supported by capture/report attribution. Its first insertion emits the discovery event in chapter 03; later reports do not repeat it. This association is durable semantic data, not a disposable search projection.

list_links derives inbound and outbound edges from the canonical fields and durable acquisition associations and returns relation, source ItemRef, and either exact target ref or current target identity plus current ref. Do not maintain a second mutable relation list that can disagree with fields. An optional SQL relation index is a rebuildable projection.

Current lifecycle changes can be returned alongside a historical reference: an Assessment may now be retracted, a Concern paused, or a Source archived. Preserve the referenced historical meaning and clearly label this additional current-state information.

Titles, tags, related_to links, retrieval counts, and mere citation do not confer action authority. Vault guidance remains a separate mandatory context surface.


---

## Package document: examples/README.md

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


---

## Package document: runtime/README.md

# Rust / Monty boundary spike

**Status: source-reviewed compile target; not compiled or executed.** This folder is a small implementation starting point, not a working context-vault application. It has no database, task leasing, public product API, or persistence. Its five printed `PASS` lines are the intended assertions for the first real Rust run; they are not results obtained during this handoff.

The code uses Rust `monty-pool` subprocess workers and `monty-types` boundary values. It does not embed CPython or launch Python to implement the Rust host. Python appears only as Monty guest source and `.pyi` declarations.

## Verified inputs

Checked on 2026-12-05:

| Item | Evidence |
| --- | --- |
| Monty release | GitHub release `v1.7.0`, published 2026-11-24 |
| Exact upstream commit | `46a2daa8a6273216bd3969d23576bfcfa998b460`, resolved from the `v1.7.0` tag |
| Declared Rust minimum | `rust-version = "1.98"` in that commit's workspace manifest |
| Edition | Rust 2024 in the same manifest |
| Boundary dependencies | Exact `monty-pool = "=1.7.0"` and `monty-types = "=1.7.0"`, following upstream's lockstep policy |
| Existing worker binary | `/workspace/scratch/86dfb8678d66/ooda-monty-deps/bin/monty --version` exited 0 and printed `monty-runtime 1.7.0` |
| Rust compiler and package manager | `rustc --version` and `cargo --version` both exited 127: command not found |
| Standard preinstalled locations | No `rustup`, `rustc`, or `cargo` on PATH, and no toolchain in `/root/.cargo/bin`, `/home/agent/.cargo/bin`, `/opt/rust/bin`, or `/usr/local/cargo/bin` |

No Rust toolchain was installed. No Rust build, Cargo dependency resolution, formatter, or executable test was run. An exact Rust toolchain file and `Cargo.lock` are deliberately absent: the verified upstream minimum is not a locally tested toolchain pin, and no lockfile has been resolved.

## Files

- `Cargo.toml`: small host crate with exact Monty pins.
- `src/main.rs`: source-reviewed pool driver and in-memory fixture callbacks.
- `scripts/roundtrip.py`: representative guest use of declared inputs and plain records.
- `scripts/ctx_fixture.pyi`: fixture-only module declarations.
- `SOURCE_PINS.json`: machine-readable provenance and verification status.

The `ctx.fixture_*` functions are deliberately named outside the product API. Replace the fixture with the domain service after this boundary is compiled and validated. Do not copy the fixture's fixed ID, fixed timestamp, single mutable record, or lack of idempotency into the product.

## First build and run

On a machine with a Rust toolchain satisfying the verified minimum, build a matching Monty worker from the pinned source. Run the following commands from an upstream Monty checkout at the recorded commit:

```bash
git checkout 46a2daa8a6273216bd3969d23576bfcfa998b460
cargo build --locked --release -p monty-runtime --no-default-features
```

The output binary is `target/release/monty` (`monty.exe` on Windows). The pinned runtime manifest defines the binary name and allows the standalone CLI feature to be omitted for a subprocess-only worker. The host package still needs this separate executable. Do not substitute a CPython worker that happens to speak a compatible protocol.

From this `runtime` directory, resolve and build the small host:

```bash
cargo generate-lockfile
cargo check --locked
cargo run --locked -- /absolute/path/to/monty
```

Record the actual `rustc --version`, dependency lockfile, worker hash, platform, and results. Commit the resulting lockfile after a successful build. `tokio = "1"` is an intentional unresolved dependency range until that first resolution. Do not describe this package as reproducible from source before its Rust build has succeeded and the lockfile is recorded.

## What the executable is intended to check

1. Import the host `ctx` module, provide its `.pyi` through the `import_stubs` suspension, bind a real `args` dictionary, and round-trip a nested record through two callbacks.
2. Start a fresh checkout for each invocation; a Python global from one invocation is unavailable to the next.
3. Reject a mistyped call before the host callback runs when type checking is enabled.
4. Reject the same bad argument in the host callback with type checking disabled. The type checker is not the validation boundary.
5. Refuse a filesystem read when no host filesystem mount or OS fallback is configured.

The driver uses finite execution, suspension, memory, checkout, protocol-turn, and overall invocation budgets. It discards errored checkouts; a timeout reports whether subprocess exit was confirmed. These are integration assertions to execute, not evidence of a complete application security review. The real host must also bound callback work, database waits, record conversions, and output bytes.

## Primary sources

- [Rust integration guide](https://pydantic.dev/docs/monty/quickstart/rust/)
- [Release v1.7.0](https://github.com/pydantic/monty/releases/tag/v1.7.0)
- [Pinned workspace manifest](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/Cargo.toml)
- [Pinned pool configuration](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-pool/src/lib.rs)
- [Pinned checkout, events, and resume API](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-pool/src/checkout.rs)
- [Pinned boundary values](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-types/src/object.rs)
- [Pinned OS call names and arguments](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-types/src/os.rs)
- [Pinned runtime packaging manifest](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-runtime/Cargo.toml)


---

## Package document: reviews/FINAL_REVIEW.md

# Final independent design consistency review

**December 5, 2026 · Verdict: ready to hand off for implementation.**

An independent reviewing agent found no remaining blocking inconsistency after the corrections below. This verdict concerns the specification and illustrative artifacts. It does not certify a working Rust implementation or passing product acceptance tests.

## Scope

Reviewed README, implementation prompt, AGENTS instructions, design chapters 01–07, guest API declarations, returned-record and batch schemas, relationship contract, synthetic JSON fixtures, five guest Python examples, body templates, and Rust runtime scaffold. Mechanical validation and actual Monty guest checks are reported separately in VALIDATION.md.

## Material issues resolved

| Issue | Verified resolution |
| --- | --- |
| Completed change-feed windows could strand later events | Fixed-window next_cursor is distinct from always-present checkpoint_cursor. A new poll captures a fresh high water; continuation tokens cannot acknowledge progress. |
| A new Source could discover an existing Observation invisibly | A previously absent Source–Observation association emits one discovery event. Repeated acquisitions stay bookkeeping and do not revise the Observation. |
| Later mutations could change earlier feed-page membership | Filters use immutable event data and referenced revision/association snapshots. Ordinary list/search pagination remains explicitly best effort. |
| Terminal Goals could acquire unfinished new Tasks | New Task creation checks the owning Goal inside the transaction. Terminal Goals reject new Tasks; existing successful replay/reuse retains its normal semantics. |
| Batches needed exact references to newly created records | Item-returning operations provide a host-produced ref; aliases select that complete reference. |
| Capability semantics differed across chapters | Read, work, and policy are independent grants bound outside guest code. |
| Exact-reference shapes differed | The canonical shape is vault_id, id, revision throughout. |
| Ad hoc rechecks unnecessarily required Source configuration | Reports permit a null Source ref with explicit scope and no progress advancement. |
| Assessment supersession could point to itself | Replacement must be a distinct active Assessment; only the predecessor is mutated. |
| Completion and recovery needed sharper boundaries | Goal completion accepts active/paused only. Explicit reconciliation can clear a hold while keeping blocked/paused state and creates a real revision. |

Minor inconsistencies in builtin names, list_paths, ingestion scope, deferral timing, script-feed exclusion, and record_scan naming were also corrected.

## Model and examples

The package retains six kinds: Source, Observation, Concern, Assessment, Goal, Task. It does not reintroduce a Trigger kind, Guardrail kind, verification subsystem, or scheduler.

Examples use the declared names and parameter shapes. Fixtures and tokens are synthetic. The planner treats work-key conflicts as an instruction to inspect existing work. Completion selects exact evidence references. The worker preserves recoverable claim information and checks current ownership before returning executable context. Guidance does not claim to enforce the caller's independent external tools.

## Runtime evidence boundary

The Rust scaffold is explicitly uncompiled and unexecuted. Its fixture-only callbacks are distinct from the product API. The package distinguishes the Rust host from the separate Monty worker and distinguishes source-verified pins/observed worker version from successful Rust compilation.

The first real Rust build and runtime-boundary exercise remain the first implementation gate. Real domain/SQLite integration, races, retries, recovery, and acceptance scenarios remain required implementation work.

No further domain kind or infrastructure subsystem is needed to address the issues found in this review.


---

## Package document: reviews/VALIDATION.md

# Handoff validation — December 5, 2026

## Result and scope

The consolidated handoff's schemas, fixtures, declared guest signatures, and runtime artifact metadata passed the checks below. All five current guest example sources also executed successfully in **actual Monty 1.7.0**, with type checking enabled, using **synthetic host callbacks**.

This is validation of the handoff and guest/API shape. It is **not** a working Rust context-vault implementation, an execution of the Rust scaffold, a SQLite transaction test, or proof of safe production task coordination. The package's implementation acceptance gates remain to be implemented and run.

The Python utility in validation/validate_package.py is a handoff validation tool. It is not a change to the decision that the application host will be Rust.

## Executed static checks

| Check | Observed result |
| --- | --- |
| JSON parsing | All JSON files present at the time of validation parsed. |
| JSON Schema | Both schemas passed Draft 2020-12 schema checks. |
| Returned-record fixtures | 12 records passed their schema, covering all six kinds. |
| Historical references | 22 exact reference occurrences in JSON examples resolved to the included fixture revisions. |
| Capture bytes | All 3 Observation body hashes matched their UTF-8 body bytes. |
| Negative schema probes | A Trigger kind, a second content_revision field, and a Goal lacking work_key were rejected. |
| Batch fixture | The two-operation envelope passed its schema; child argument names matched the declared signatures and used no child request ID. |
| Guest source syntax | All 5 example files parsed. |
| Guest call compatibility | 10 direct host call sites and 3 inline batch child calls bound to the corresponding declarations in the 34-function stub. |
| Runtime artifacts | Cargo TOML and pin JSON parsed; exact Monty dependency pins matched; 2 Rust include paths resolved. |
| Verification honesty | Runtime pin metadata explicitly says uncompiled/unexecuted. |

Static checks validate data shape and cross-file consistency. They do not implement cross-record database constraints, authorization, transaction boundaries, cursor behavior, or mutation idempotency.

## Executed guest-language checks

The actual Monty Python client and worker were both version 1.7.0. The test ran **13 fresh, type-checked sessions** over **5 distinct source files**. The host callbacks returned controlled fixture responses.

Six worker-next branches passed:

1. Current ownership returns executable context.
2. Replaying an old claim and then seeing replacement returns recovery_required, preserves the historical claim, and does not present it as executable.
3. An empty claim returns an empty queue without pretending to own work.
4. Context-budget failure after a successful claim preserves that claim and reports recovery_required.
5. Claim-status failure reports recovery_required.
6. Claim acquisition failure is not presented as executable work.

The remaining sessions exercised capture, assessment, planner-inbox, and plan-goal examples. The checks confirmed exact Assessment basis values, the planner's continued cursor and prior-review retrieval, and the declared batch alias markers. Four synthetic mutation replay cases preserved their supplied request keys and returned their fixture receipt.

The synthetic callback harness does not implement SQLite, atomic batch commit, genuine concurrent claims, provider retrieval, clock/lease validation, capture deduplication, or a production receipt store. A replay assertion here verifies the example's handling of a replay-shaped response; it does not prove the Rust application's future retry guarantees.

## Environment and commands

Observed validator environment:

- Python 3.12.16
- jsonschema 4.26.0
- pydantic-monty 1.7.0
- pydantic-monty-client 1.7.0
- pydantic-monty-runtime 1.7.0
- No cargo or rustc on PATH

From the package root, the portable static command is:

    python validation/validate_package.py

With compatible Monty packages installed normally, the optional guest command is:

    python validation/validate_package.py --guest

This session used an existing separate target installation and its actual worker:

    python context-vault-rust-handoff/validation/validate_package.py \
      --guest \
      --monty-deps /workspace/scratch/86dfb8678d66/ooda-monty-deps \
      --binary-path /workspace/scratch/86dfb8678d66/ooda-monty-deps/bin/monty

That dependency directory is not part of this handoff. The utility accepts those paths to make this session reproducible; a clean environment should install its own compatible dependencies. Its JSON stdout reports the checks run and the explicit Rust compilation status.

## Not executed

- Cargo dependency resolution, Rust compilation, or Rust scaffold execution.
- Rust/Monty host-module dispatch or worker lifecycle from Rust.
- The proposed Rust CLI or SQLite domain service, which do not yet exist in this package.
- Multi-process claim races, power-loss durability, production retry/failure handling, backup/restore, imports, or packaging on supported platforms.
- Any live Sentry, Slack, Linear, GitHub, or other external action.

Rust verification is unavailable in this environment, not a failed Rust build. The source-reviewed target is Monty v1.7.0 at commit 46a2daa8a6273216bd3969d23576bfcfa998b460, recorded in runtime/SOURCE_PINS.json; its declared minimum Rust version is 1.98. The linked SQLite implementation still needs to be selected and built.

The runtime directory separately records source/API inspection and an observed worker version command. Those facts are not substituted for the first real Rust build. Run milestone M0 and the later acceptance gates in docs/07-implementation-and-acceptance.md before claiming implementation readiness.
