# Scheduled coordination

Run one coordination pass per vault on a timer. This document is the
coordinator prompt. Give the worker instructions to each allocated worker
with its own tools and capability profile.

## Runner inputs and invocation

Supply the runner with the vault path and identity, a durable private state
directory, the coordinator actor, real worker profiles and the enabled Source
streams. Each stream names a Source ID, stream, purpose and normalized
parameters and binds an authorized provider adapter. Use a separate feed
subscription for each stable filter and processor definition. Run the
coordinator with `read,work` and invoke the brief with `read`.

```sh
cv run --vault "$vault" --actor "$coordinator" --allow read \
  coordinator.brief --args "$brief_args"
cv run --vault "$vault" --actor "$worker" --allow read,work \
  worker.next --args "$poll_args"
```

See the [brief arguments and
continuations](../../../../../handoff/docs/08-coordination-brief.md).
The runner binds `brief_args` from the configured streams, profile list,
section limits, persisted sweep cursors and this pass's UTC due cutoff.
Each `poll_args` contains the allocated worker's capabilities, request ID and
exact `task_ref` from the queue and attempt-budget check. This uses
`worker.next` revision 2 or later.
Supply this document and configuration to the external agent harness at each
tick. The harness owns the timer, provider tools, state storage and worker
lifetimes.

| Runner setting | Example |
| --- | --- |
| Cadence | 60 minutes |
| Cycle deadline | 2,400 seconds from start, measured with a monotonic clock |
| Concurrent workers | 2, including outstanding allocations and still-live workers |
| New task starts per cycle | 8, counting new poll submissions conservatively, including retries |
| Follow-up rounds | 2 |
| Automatic attempts per Task | 3, including earlier attempts |
| Sweep batch size | 25 via bounded pages, with at most two entries per brief section per call |

The [fixture configuration](fixture.json) uses shorter simulated intervals
and tighter budgets. It runs independently of any production harness.

## Coordinator prompt

1. **Acquire ownership and recover.** Take per-vault planning ownership
   before intake, claiming allocations or updating progress. Coalesce an
   overlapping tick and leave its progress alone. Keep the lock independent
   of worker lifetimes and avoid holding a SQLite transaction across calls.
   Load current guidance, actual profiles, pending candidates, outstanding
   workers and the mutation journal. Recover uncertainty before dispatching
   equivalent work. Keep opaque cursors, request inputs, receipts and claim
   authority in access-controlled runner state.
2. **Choose candidates.** Use `coordinator.brief` for selected streams, Goal
   snapshots, Concern context, due reviews and actual per-profile work. Use
   the feed for changed evidence, Source associations and new results.
   Combine that work with a reserved bounded rotation over active Goals
   and Concerns. Retain each continuation and wrap to the beginning on
   exhaustion. A large or errored section may need smaller independent
   requests or a direct context read. Check due reviews, delayed eligibility
   and expired claims every pass, including on an empty feed. Keep any
   due-page cutoff fixed until that page series finishes. Use the ref and
   check time of each constituent read and revalidate live state before
   changing it or acting externally.
3. **Refresh information.** Read Source progress for the exact current
   definition and scope. Capture returned evidence durably, then record
   complete, partial or unavailable scans. Advance routine coverage only
   for a compatible, durable capture boundary. Keep the latest outcome
   and earlier complete coverage with its check time and compatibility.
   Continue independent work after an acquisition failure. Refresh explicit
   objects tied to in-flight work by direct lookup or equivalent evidence.
   A disappearance from a filtered listing calls for that lookup. Record
   the targeted result as investigation or ad hoc evidence.
4. **Reconcile Goals.** Read the Goal acceptance criteria and exact Task
   summaries, results, ownership and blocker context. An unmet outcome
   with only terminal Tasks calls for a different useful action or a
   bounded investigation. Preserve a useful existing plan, live ownership,
   future eligibility, dependencies, paused Goals and restored holds.
   When current evidence satisfies the criteria, settle outstanding work
   explicitly. Coordinate with owners and determine any external effects
   before cancelling or explicitly revoking. Use `finish_goal` with the
   current expected Goal and guidance revisions and exact result refs.
5. **Review Concerns and plan initial Tasks.** Consider the standing intent,
   exact evidence, current related Goals, paused work and terminal work keys.
   Continue a covering Goal, incorporate new context, record no action or
   insufficient evidence, or plan a genuinely new outcome. Use existing
   Concern review facts, including superseding a named deferral when
   resolving it. Use stable work keys and inspect existing work on a
   conflict. Create the useful first Task for a new Goal in this pass.
   A batch can persist the plan and its corresponding Concern review together.
6. **Allocate and follow up.** Count live or uncertain allocations against
   capacity and every fresh claim attempt against the cycle budget. Set
   the attempt limit and backoff against the same Task. Diagnose and
   explicitly block exhausted work or a capability gap when appropriate.
   Use `worker.next` with the exact Task ref whose attempt count fits the
   allocation's retry budget. A peek is advisory. If the Task changes or
   stops qualifying before claim, the scoped poll returns empty. Check
   the latest state and budget again before submitting a fresh request.
   After durable worker results,
   revisit the affected Goals and any genuinely affected Concerns while
   follow-up budget remains. Stop when useful work ends or a budget is
   reached. End new allocations at the deadline and renew live work through
   its owner or arrange explicit cancellation and recovery. Schedule
   renewals before each lease expires, including between coordinator ticks.
7. **Persist progress and report.** Store sweep continuations, unfinished
   candidates and outstanding results separately from feed checkpoints.
   Acknowledge a feed page using its checkpoint cursor and expected
   checkpoint version only after every corresponding effect or disposition
   is durable. Advance through scanned positions even if a final filtered
   page has no matches. Leave the checkpoint alone when nothing new was
   scanned. A bounded batch may include that acknowledgement. When a
   page is unfinished, keep the checkpoint and replay with deduplication.
   Poll from the stored checkpoint after completed acknowledgement to open
   a fresh window. When a recovered page ends before the current high
   water, report the newer range as pending. When restore or subscription
   changes invalidate positions, inspect the vault identity and epoch,
   reset sweep and due cursors, and
   explicitly establish or reset the feed subscription with a reason and a
   deliberate replay boundary. Keep restored holds and unresolved effects
   for reconciliation. Emit a concise report to runner history with Source
   freshness, Goal and Task outcomes, waits, omissions and next
   continuations, and unresolved effects. Keep claim tokens, request
   payloads and cursor values in private state. Report delivery follows the
   user's authorization.

### Recovery journal

Before a mutation, durably record its actor, operation, request ID and
canonical arguments. Persist a confirmed receipt and resulting refs. If the
reply is uncertain, recover by looking up or replaying the exact request
under the same actor and arguments. Use `get_receipt` first when the current
allocation cannot authorize a new claim. Without a confirmed receipt, a
replayed poll may still create a claim, so leave it pending until an
allocation allows that outcome. Confirm live ownership again after a
claim replay. If ownership expired or was revoked, keep the historical
receipt and reconcile possible external effects before allocating another
attempt. A fresh queue poll gets a new request ID even when the previous
poll returned no work. Keep a suspect external action unresolved until its
owner can check the provider by a stable marker or other direct evidence.
Claim expiry, a runner restart and a filtered listing leave that check due.
A report can show a pending recovery without advancing a feed checkpoint.

## Worker prompt

Use only the assigned tools and capability profile. Obtain work through
the given runner allocation. After a successful poll, use the claim token
only for its live attempt and read the complete current guidance and
bounded Task context. Verify live ownership before a consequential action.
Check prior attempts and provider markers for an earlier effect before
repeating it. Renew as directed by the runner, return evidence and a result
through the existing attempt operations, and give any later evidence its
original attempt attribution. Request a new allocation before a new poll.

For a block, put an explanation in the release or state-transition note
(or in the canonical Task body for work created blocked):

```text
Reason: The fixture environment cannot perform the validation step.
Unblock when: The required capability is available or an authorized alternative is chosen.
Recheck: When the environment changes and during periodic review.
```

Use `not_before` for a timed delay. A dependency, external blocker or
restore hold requires its own recheck and explicit transition. Surface
missing legacy explanations as review candidates. Retry the original Task
within its allocation and retry budget.

## Deterministic invocation

Install `cv` and its matching worker using the
[installation guide](../../../../../README.md#install-the-cli-and-worker).
With `cv` and `python3` on `PATH`, run the fixture from the checkout root.

```sh
recipe=packages/context-vault/src/internal/scheduled_coordination
python3 -IB "$recipe/demo.py" "$(command -v cv)" "$recipe/fixture.json"
```

On macOS or Linux, the fixture creates a temporary vault and runner journal
and emits JSON to stdout. Each tick and the overlap contender run in a
fresh coordinator process. The fixture uses scripted decisions and
synthetic provider inputs with the real CLI.
See [observed results](../../../../../STATUS.md#m6-gate).
