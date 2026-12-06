# Context Vault implementation addendum: scheduled coordination

**Applies to:** the initial Context Vault Rust handoff, version 0.4, and the implementation already in progress.

**Audience:** the coding agent that has the full original handoff and repository context.

Implement the changes below incrementally. Inspect the current implementation first, map these requirements to the APIs already built, and preserve completed work. This document supplements the baseline; it takes precedence only for the workflow and read-contract additions stated here. The original domain model, permission boundaries, transaction/claim rules, storage decisions, and deferred scope continue to apply. The main baseline touchpoints are chapters 02 (intake/planning), 03 (API and saved scripts), 04 (workers/checkpoints), and 07 (acceptance).

This is a focused implementation update, not a replacement specification. It does not assert that the current repository has reached any particular milestone.

## 1. Intended operating model and deliverables

Support an external scheduled agent that runs a coordination cycle for a vault, initially about once per hour:

1. Acquire new or changed information.
2. Review active Goals for completion, adequate plans, and blockers.
3. Review Concerns for gaps in existing Goals.
4. Execute eligible Tasks and review their results within a bounded budget.

The governing rule is:

> Every unresolved active Goal should have a useful next action, work already underway, or an explicit explanation of what it is waiting for.

The hourly interval is a wake-up cadence. A single invocation may progress through investigation, follow-up action, and Goal completion. It need not wait another hour between Tasks.

### Required implementation changes

| Deliverable | Change |
| --- | --- |
| Coordinator operating recipe | Add a checked-in agent prompt/runbook implementing the cycle in section 2, with explicit budgets and recovery behavior. |
| Coordination brief | Add the read-only saved builtin **coordinator.brief**, following section 6. |
| Read-response completeness | Where absent, expose Source scan summaries and Goal work/attempt/blocker summaries through existing read surfaces. |
| Blocking convention | Include a reason and an unblock condition in worker/coordinator instructions, and make the existing notes retrievable. |
| Runner-facing material | Document a portable invocation/configuration example and concise run report. Integrate an existing external harness if the repository has one. |
| Validation | Add targeted tests/fixtures for the new reads and workflow cases in section 8; update affected stubs and documentation. |

The scheduler, agent execution, external tool access, worker spawning, and run budgets belong to the external runner. The Rust vault remains agent-free. This update does not require a vendor-specific scheduler or model integration, a new daemon, another domain kind, a new Goal state, or an internal action executor.

Goal-review timestamps and persistent next-review metadata are **deferred**, as explained in section 7. They are not prerequisites for this update.

## 2. Coordinator cycle

Use one coordinator planning pass per vault at a time, enforced by the runner. Workers may run concurrently and may remain active across hourly invocations. This is runner-level exclusion, never a SQLite transaction held across agent reasoning or external calls.

### A. Establish context

Select the vault and read current guidance, available worker profiles, active configuration, pending work, and prior unresolved execution outcomes. Invoke coordinator.brief to identify candidates.

Use the normal read/work capabilities for routine coordination. It does not need policy authority to review existing Sources and Concerns. It must not rewrite standing intent or guidance merely because execution encountered a blocker.

Treat the brief as a candidate view. Retrieve exact Goal/Task context and revalidate current state before mutations or consequential external actions.

### B. Refresh information

Perform two kinds of acquisition:

- **Routine intake:** new and changed material from active Sources, using the established stream, scope, pagination, and progress rules.
- **Active-work refresh:** relevant external objects associated with active Goals, when current information is needed to assess their outcomes or blockers.

Examples of active-work refresh include issue state, PR feedback or merge state, CI results, or a reply to a request for information. This can use an investigation-purpose Source or an ad hoc acquisition report. It must not advance an unrelated routine-intake checkpoint.

A query returning only unresolved issues cannot, by itself, establish what happened to an issue that disappeared. Fetch the relevant object or obtain equivalent evidence before interpreting the disappearance as completion.

Persist captures before acknowledging coverage. Record complete, partial, and unavailable acquisition honestly. A successful re-fetch of unchanged content reuses its Observation and records the fresh acquisition; a vault read alone does not establish external freshness.

Continue useful independent work when one Source is unavailable. Report the affected coverage as unknown or incomplete. Do not automatically create an identical “repair the Source” Goal each hour.

### C. Reconcile existing Goals

Review selected active Goals using their acceptance criteria, current context, Task results, and refreshed external evidence. Use these decisions:

| Observed situation | Coordinator response |
| --- | --- |
| Acceptance criteria are satisfied | Record supporting evidence, explicitly resolve unnecessary outstanding Tasks, and invoke the existing Goal completion operation. |
| Useful work is claimable | Preserve the plan and dispatch within capacity. |
| A valid worker claim exists | Preserve ownership; do not create a duplicate action because no unclaimed Task is visible. |
| No unfinished Tasks remain but the outcome is unmet | Create the next useful Task or refine the plan. |
| Acceptance is uncertain | Acquire targeted evidence or create an investigation/validation Task. |
| Work is waiting on time, dependencies, or an external condition | Preserve the wait; identify its condition and how it will be revisited. |
| Repeated attempts fail or no configured worker can perform the action | Diagnose the blocker and identify a concrete next decision or capability need. |

“No claimable Tasks” does not prove that the Goal lacks a plan. Count ready, claimed, and blocked work; account for future not_before values, dependencies, capabilities, recovery holds, and Goal state.

Completion remains explicit. Provider status and completed Task counts are evidence, not substitutes for evaluating the Goal's outcome. If someone else achieved the outcome, the coordinator may recognize that without redoing the work.

An active claim cannot be completed on another worker's behalf. Coordinate with the owner or explicitly revoke/cancel work under the baseline rules, checking possible external effects before treating it as unnecessary. A valid outstanding claim or unresolved external action must not be hidden by prematurely terminalizing the Goal.

Paused Goals remain paused until an explicit authorized decision resumes them. Review may surface them as attention items; it does not automatically generate or dispatch new work for them. Preserve the baseline restore-reconciliation holds.

### D. Review Concern coverage

For each selected active Concern, ask whether the available evidence and current Goals adequately address its standing intent. Outcomes include:

- Existing Goals cover the need.
- An existing Goal should incorporate new context.
- A genuinely new outcome warrants a Goal.
- No additional work is currently justified.
- Available information is insufficient to judge coverage.

“No work warranted” is a successful review outcome. A standing Concern does not require a permanent backlog.

Use the existing Concern review facts, deferrals, exact references, and work-key behavior. Check paused existing Goals and terminal work keys as well as active work when evaluating coverage. Do not create equivalent work to route around an intentional pause. A genuinely new occurrence or outcome needs the same explicit work-identity decision as in the baseline. A coverage gap is an agent judgment; the helper must not label every observation without a linked Goal as an unhandled obligation. Missing or stale acquisition must not be described as complete coverage.

### E. Ensure new Goals have initial Tasks

Goals created during Concern review must be considered for initial planning in the same invocation. Otherwise the ordering of Goal review before Concern review would add an unnecessary hourly delay.

Create only enough Tasks to make useful progress. Reuse stable work identity. Handle work-key conflicts by inspecting the existing work, not by generating a fresh key to bypass deduplication.

### F. Execute and perform bounded follow-up

Dispatch workers through the existing atomic claim path and worker.next behavior. Each worker uses its own capability profile, tools, current guidance, and lease. Store results and evidence through existing APIs.

When workers return results, revisit the affected Goals and any genuinely affected Concerns. Complete satisfied Goals, refine plans, or start newly eligible work while budget remains. Do not re-scan every Source or review the whole vault after every result.

Stop when there is no useful eligible work, no new result requiring follow-up, or a run limit is reached. Persist all completed effects and report remaining work. Do not run until every standing Concern is “satisfied.”

## 3. Blocking, waiting, and stuck-work conventions

“Stuck” is initially a derived diagnosis, not a new Goal lifecycle state.

Useful signals include repeated unsuccessful attempts, missing capabilities, an unresolved blocker, or repeated reviews with no meaningful progress. Last-read time, lease heartbeats, annotation changes, and item age alone are not reliable measures of progress.

Whenever the bundled coordinator/worker recipe blocks work, preserve a concise explanation:

    Reason: The integration test environment cannot reach the required database.
    Unblock when: Access is restored, or an authorized alternative validation path is chosen.
    Recheck: On a relevant access update; otherwise include in the periodic review.

Use existing state-transition or attempt notes. For a Task created directly in blocked state, an explicit section in its canonical body is sufficient. Expose the most recent applicable authored note or relevant body excerpt and its provenance in current context; do not require agents to reconstruct a blocker from unbounded history. The host returns existing text, not an inferred explanation. It need not semantically parse Markdown or manufacture structured meaning from legacy prose; an absent or unclear explanation remains unknown for the agent to review.

This is a required behavior of the shipped recipes. It does not introduce mandatory Task JSON fields or retroactively invalidate older records. Missing explanations should be visible as a review candidate.

Use not_before for a timed execution delay. Its expiry affects eligibility only for an otherwise eligible Task; it does not automatically unblock a blocked Task. An external blocker needs an explicit recheck and state transition when resolved. Cancelled prerequisites do not satisfy dependencies.

Retry the same intended Task when appropriate. Repeated failed attempts do not justify a new Task for the same action merely to reset retry accounting. Expose the attempt history so the coordinator can stop ineffective automatic retries.

## 4. Incremental review plus fair periodic coverage

Prioritize changed evidence, new results, due Concern deferrals, expired claims, and apparent planning gaps. Also perform a bounded periodic sweep of active Goals and Concerns, including items with no new events.

For small vaults, reviewing every active item each cycle is acceptable. For larger vaults, retain a runner-owned rotation position and continue across invocations. Never repeatedly inspect only the first page. Under a stable finite set of items, every active Goal/Concern must eventually be reconsidered.

Ordinary list/sweep continuations and change-feed checkpoint tokens remain different mechanisms. Reset invalidated cursors explicitly after restore or subscription changes. Store rotation progress and unresolved candidate references in runner state; do not add another authored vault item to represent an hourly run.

Time passing alone emits no semantic change. Each cycle must therefore check time-sensitive eligibility and due deferrals even when the change feed is empty.

Acknowledge a change-feed page only after the corresponding work/review effects or explicit dispositions are durable. If the cycle cannot finish a page, keep its acknowledgement unadvanced and rely on normal replay/deduplication when revisiting it. Recording a run summary does not acknowledge that page.

Advance the checkpoint when a completed page scans additional positions, including a final filtered page with zero matches. Leave the checkpoint version unchanged when the poll scans no new positions.

## 5. Runner lifecycle, limits, and report

The runner owns cadence, concurrency, deadlines, task-start limits, and retry policy. An illustrative starting configuration is:

    cadence_minutes: 60
    max_cycle_seconds: 2400
    max_concurrent_workers: 2
    max_tasks_started_per_cycle: 8
    max_followup_rounds: 2
    max_automatic_attempts_per_task: 3
    sweep_batch_size: 25

These are example defaults, not new vault schema fields or hard-coded product requirements. Adapt them to the existing harness and workload. Existing workers count against concurrency capacity. Count new claim attempts, including retries, against the relevant start/attempt budgets. Workers must obtain further work within the runner’s current allocation; an independently running worker must not keep claiming Tasks after its allocation ends.

A cycle deadline stops new claims. Let active workers continue under the runner's worker-lifecycle policy and renew their leases, or use an explicit cancellation/recovery path. Do not blindly kill a worker and immediately repeat an action that may already have succeeded externally.

A genuinely new queue poll uses a fresh request ID. Recovery of an uncertain mutation uses the original actor, request ID, and arguments. Preserve known receipts and unresolved outcomes in runner recovery state. Replaying a claim response requires checking live ownership again.

For a Task allocation, pass the exact `task_ref` checked against the attempt budget to `worker.next` revision 2 or later. If the Task changes or becomes ineligible before the claim, an empty response calls for a fresh eligibility and budget check before a new allocation.

Use a new coordination pass only after any overlapping coordinator has released runner-level ownership. An hourly tick can be skipped/coalesced if necessary; the runner must later resume pending intake/review without pretending coverage advanced. Do not serialize all workers behind a planning lock.

End with a concise structured report, suitable for a human-readable rendering:

- Sources checked; complete/partial/unavailable coverage and freshness limitations.
- Goals completed, created, changed, waiting, or needing a decision.
- Tasks completed, blocked, still claimed, and remaining eligible.
- Budget or acquisition omissions and the next continuation points.
- Unresolved external effects or mutation outcomes requiring recovery.

The report is runner output/history. Do not automatically ingest every run report as a new Observation and thereby create a feedback loop. Notifications through external services remain subject to existing guidance and authorization.

## 6. Coordination brief: required helper and minimal read extensions

Add the saved builtin **coordinator.brief** with a read-only maximum capability set. It gathers facts for the coordinating agent; it does not reason about whether a Goal is satisfied, create work, claim Tasks, or advance progress.

The script must call host functions directly. It cannot invoke planner.inbox, worker.next, or another saved script because the baseline forbids nested saved-script execution.

### Inputs and output obligations

Accept the selected routine Source stream definitions, the actual worker profiles/capabilities, bounded selection limits, a due-review cutoff, and continuation information for the selected sections. Parameters are data. The runner chooses cadence and scope; the helper does not infer executable provider queries from Source prose.

Return:

| Section | Minimum useful facts |
| --- | --- |
| Guidance | The current complete guidance document and revision, or an explicit capacity error. |
| Source streams | Source ref/state, exact requested stream/scope, latest scan outcome, latest complete coverage where known, and definition compatibility. |
| Goals | Exact Goal refs/state; exact Task-state aggregates or explicit unknowns; live/expired claim summaries; selected recent results/blocker notes; apparent planning-gap signals. |
| Concerns | Selected current refs, relevant existing Goal links, due deferrals, and review context needed to choose deeper inspection. |
| Work availability | Candidate work and eligibility for each actual worker profile; blocked/waiting/capability-gap candidates. |
| Coverage | Per-section timestamps, continuations, truncation/omission flags, and unexamined scope. |

Neutral signals such as “no unfinished Tasks” or “all unfinished Tasks blocked” are appropriate. “Goal definitely needs a new Task” and “Concern fully satisfied” are conclusions for the agent.

Eligibility is evaluated per worker profile. The union of two workers' separate capabilities does not make either worker eligible for a Task requiring both. Results for overlapping profiles are not additive counts of distinct work. Capacity and dispatch remain runner responsibilities.

### Reuse and extend existing read contracts

Prefer existing equivalents in the implementation. Do not add a broad new host primitive merely to mirror the helper.

1. **Source stream status:** extend get_source_progress, if necessary, with a bounded latest-scan summary and latest-complete-coverage summary for the requested Source/stream/purpose/normalized parameters. Include scan identity, outcome, host time, exact Source ref used, coverage description, and whether that definition remains compatible. Preserve the existing checkpoint fields and behavior.
2. **Goal context:** extend get_context for a Goal, if necessary, with exact totals across all its Tasks, current claim/attempt summaries, and the latest applicable blocking notes. Aggregates must come from the host's validated state, not the first page of returned Task records.
3. **Eligibility:** reuse peek_next_task per Goal/profile or an existing host aggregate using the same eligibility rules as claiming. Do not reimplement a competing eligibility algorithm in the saved Python.
4. **Due Concern reviews:** reuse list_reviews with the due cutoff and its existing deferral/supersession semantics.

Ad hoc scans with no Source may appear as evidence associated with the relevant work, but cannot establish routine Source coverage. A recent partial/unavailable scan does not erase knowledge of an earlier complete scan; return both facts. Historical coverage under incompatible instructions must be clearly labeled and cannot be presented as current complete coverage.

These are read-response additions over existing operational data. They do not create new item revisions, semantic feed events, or policy writes. Existing retrieval telemetry behavior remains applicable.

### Consistency, budgets, and pagination

A saved script composing several host reads does not produce one global database snapshot. Return the constituent exact refs and per-section/per-Goal check times. Preserve the baseline coherent snapshot within each get_context response. Re-read/revalidate before writing; the brief never grants ownership.

Counts across all Tasks must be authoritative aggregates, or be explicitly unknown/partial. A truncated Task list cannot establish that no unfinished Task exists. If detailed attempts, results, or blocker context do not fit, include a visible omission and a usable path to inspect further.

Use existing execution/output limits. Bound work per call and return independent section continuations, or require explicit section selection when a combined brief cannot fit. Omission is not completion. Mandatory guidance cannot be silently removed to fit the response.

Keep this helper useful before optimizing it. A small bounded number of existing host reads is sufficient initially. If an aggregate host query becomes necessary for performance, retain the same meaning and permission/consistency boundaries.

## 7. Goal-review bookkeeping remains optional

The baseline record_review operation is Concern-specific. This update does not silently generalize its input or outcomes to Goals.

Initially use the periodic active-Goal sweep, existing Task/results context, and runner-owned rotation/report state. Do not require an Assessment or Goal edit merely to record “reviewed this hour; no change.”

If measurements later justify efficient due-Goal selection, add lightweight last-reviewed/next-review operational metadata in a separate change. It should not become another domain kind, a second item revision, or an automatic claim that the Goal's outcome was verified. It is outside the acceptance criteria below.

## 8. Incremental implementation and acceptance

First inspect the current implementation and reuse equivalent reads, summaries, runner hooks, and tests. Preserve established public names where an equivalent capability already exists; document the mapping. Implement the smallest missing read projections, the coordinator.brief saved procedure, and the coordinator prompt/runbook. Add a sample runner configuration/report.

If the repository already has an external runner, wire the recipe into that boundary. Otherwise deliver the portable prompt/runbook and a deterministic demonstration using fixture agent/tool results; do not add a model SDK or scheduler to the vault to manufacture a runnable hourly service.

Update affected guest stubs, response documentation, examples, and targeted tests together. Do not repeat completed initial milestones merely because this addendum exists.

### Required observable cases

| Case | Expected behavior |
| --- | --- |
| Newly uncovered Concern need | A Goal and useful initial Task can be produced in one invocation; no artificial hour-long planning delay. |
| Worker produces useful evidence | The affected Goal receives a bounded follow-up review and can advance or complete in the same invocation. |
| All Tasks terminal, outcome unmet | The coordinator plans the next useful action or explicitly investigates; it does not infer Goal completion. |
| Valid claim, future execution time, or legitimate external wait | No duplicate action is created solely because nothing is currently claimable. |
| External resolution | Targeted refresh captures evidence; Goal acceptance is evaluated; remaining Tasks/claims are handled explicitly before completion. |
| Unavailable or partial Source | The brief/report retains unknown/incomplete coverage and earlier known coverage separately; it does not report a healthy empty inbox. |
| New Source association for an existing Observation | The existing discovery event reaches the relevant review path; intended work still deduplicates. |
| Deferred/time-based work with no new events | The scheduled cycle still revisits due reviews and eligibility. |
| Repeated failure or missing capability | The coordinator surfaces a blocker with a reason/condition; it does not retry forever or evade limits by creating equivalent Tasks. |
| Split worker capabilities | No Task is labeled eligible solely because the pool's union satisfies its requirements. |
| More items than one page/budget | Omitted scope is visible; sweep rotation eventually covers a stable set; incomplete work is not acknowledged as processed. |
| Read-only brief | It cannot mutate/claim/acknowledge; no claim tokens appear; counts are complete or explicitly unknown; it makes no global-snapshot claim. |
| Next hourly tick while workers run | Runner overlap policy and live claims prevent duplicate coordination/execution; existing workers consume capacity. |
| Cycle limit or uncertain outcome | Stop new claims, retain continuations/receipts, and preserve live or uncertain work for explicit recovery. |

Use deterministic agent decisions and synthetic external responses to exercise workflow wiring without waiting a real hour. Label those demonstrations accurately: they validate integration behavior, not the model's ability to always make correct judgments. Keep existing real claim/idempotency tests as the authority for concurrency, adding focused coverage only where this update changes a path.

### Completion report from the implementing agent

Report the files and contracts changed, how the external coordinator is invoked, which existing mechanisms were reused, the targeted checks actually run, and any remaining runner integration requirement. Distinguish implemented behavior from examples or deferred work.

The intended result is a vault that is convenient to operate through a scheduled coordinating agent, with clear coverage, understandable waiting work, and bounded progress during each invocation.
