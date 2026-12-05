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
