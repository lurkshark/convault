# Context Vault implementation roadmap

The first milestone ends when a new process can explain what happened to a
synthetic Sentry report after two workers competed for it. Build that path through
the actual CLI, Monty and SQLite early. Later milestones make the same work
resumable, easier to retrieve, and portable.

| Milestone | Prerequisite | What a caller can do at the exit |
| --- | --- | --- |
| [1. One reliable work loop](#1-one-reliable-work-loop) | Rust scaffold and the queued `bind-local-vault` change | Ingest, plan, claim, record evidence and evaluate a goal from a fresh process |
| [2. Reliable continuation](#2-reliable-continuation) | The work loop passes | Recover after a lost reply, expired lease or interrupted planner |
| [3. Retrieval and procedures](#3-retrieval-and-procedures) | Receipts, history and cursors work across invocations | Run a revisioned procedure and inspect bounded Markdown or structured context |
| [4. Portability and operations](#4-portability-and-operations) | The callable API, procedure catalog and record views are available | Move work between vaults, restore a backup and run the installed CLI |

The [handoff](handoff/README.md) defines the product and the [acceptance checklist](handoff/docs/05-implementation-and-validation.md#required-technical-checks)
numbers its 24 technical checks. The repository selects a Rust host with Python
guest programs in Monty. Use the v0.2 [contracts](handoff/contracts/README.md),
[Assessment rules](handoff/docs/07-assessments.md) and [synthetic scenarios](handoff/examples/scenarios.md)
when drafting changes. Fireweed's module specs and queued changes carry the
accepted behavior. This roadmap orders that work. Record material departures
from the handoff and evidence for them in [STATUS.md](STATUS.md).

## Module boundaries

Each row is one Cargo package and Fireweed module. The dependency column lists
proposed **direct** dependencies. Only `vault` and `app` have scaffolds today.
Introduce each remaining module with its first consumer.

| Module | Depends on | Retained interface and responsibility |
| --- | --- | --- |
| `vault` | — | Open one vault and expose typed commands, reads and structured failures. Own SQLite, validation and permissions, revisions, claims, receipts, search queries, procedure records, migrations and consistent backup/restore. |
| `views` | `vault` | Assemble bounded task, goal and Assessment context. Render stable Markdown paths, indexes and line ranges. Both direct helpers and virtual file reads use the same materialization and permission path. |
| `runtime` | `vault`, `views` | Bind the guest `context` module to one invocation. Own fresh Monty sessions, host-call dispatch, guest signatures/stubs, procedure execution and resource limits. |
| `interchange` | `vault`, `views` | Encode the OKF profile, manifest and versioned history. Plan and verify imports. Submit validated changes through a bounded vault operation. |
| `app` | `vault`, `runtime`, later `interchange` | Own the `context-vault` binary, argument and input handling, selection of vault/actor/mode, JSON output and exit behavior. Keep process-level evals here. |

Keep domain rules and SQLite code in separate private parts of `vault`. The
public unit of mutation is a semantic operation. For example, claiming work
commits the selected task, attempt, history, event and request receipt together.
Splitting this into publicly callable record and lease writers would make the
caller responsible for atomicity. Keep the database connection and transaction
private. Return plain records across the guest boundary. End every transaction
before returning control to Python or an external worker.

The procedure catalog illustrates another split. The vault validates and saves
source and revisions. The runtime resolves one revision, validates its arguments,
intersects caller and procedure permissions, then runs the source. Import can
therefore store a procedure without executing it. Likewise, share Markdown
rendering between views and export, but let interchange own snapshot provenance,
hashes and conflict detection.

## Running a milestone with Fireweed

Paste the `/goal` block from the desired milestone into a chat in this
repository. Each prompt points back to its scope, exit checks and this workflow
so the agent can resume after a context reset.

1. Read `AGENTS.md`, `SYSTEM.md`, `STATUS.md` and the milestone section.
   Inspect `fireweed status`, `fireweed list` and `fireweed modules`. Resume
   the first unfinished behavior in scope. Use prior milestone evals as the
   baseline. Keep unrelated queued work with its owner.
2. Before authoring changes run `fireweed playbook author-change`. Inspect the
   owning module's spec and `fireweed show MODULE --projected`. Use
   `fireweed new-module NAME --prefix PREFIX` when needed and
   `fireweed new-change MODULE SLUG` for one observable interface change.
   Split a cross-module slice into provider and consumer changes in that order.
   Use change-local `new:<slug>` handles, stamp Modified/Removed entries with
   `fireweed stamp SLUG`, then run `fireweed check`.
3. Keep scaffolding and protected setup in author commits. Declare module
   dependencies through change frontmatter (`set.depends_on`) and matching Cargo
   path dependencies. Classify additional retained files, such as the thin CLI
   binary entry point, in the owning module's zones. Prime the dependency cache
   and update the workspace lockfile when selecting crates. The
   [Rust recipe](.fireweed/recipes/rust-cargo.md) verifies offline.
4. On a clean worktree, run the scoped queue one change at a time with
   `fireweed next`. It runs the configured eval, audit and implementation
   phases. Inspect eligibility first. For a change being implemented on the
   same PR that introduces it, use `fireweed next --allow-unmerged` within
   Fireweed's unmerged-change limit. Split the PR at an eligible review point
   if that limit is reached. For manual phases, claim the eligible change with
   `fireweed start SLUG`, run `fireweed context SLUG` before **each** step,
   follow its playbook, and use `fireweed verify SLUG` and `fireweed done SLUG`.
   Let Fireweed record phase commits. Exercise each assigned spec ID through
   the retained interface in `tests/`, with fail-first evidence for new behavior.
5. After each applied change, check its archived outcome and the milestone
   exit conditions. A successful queue command can mean the queue was empty
   or waiting. At milestone exit, run `fireweed ci origin/main..HEAD`, record
   commands, results, covered check numbers and remaining gaps in `STATUS.md`,
   and open or update the implementation PR with the evidence. If blocked,
   record the specific failing check, last applied change and next runnable step.

## 1. One reliable work loop

**Build order**

1. Apply `bind-local-vault`. Select a maintained SQLite build after checking
   the WAL notes in the [research record](handoff/docs/06-research-and-decisions.md#sqlite-findings).
   Enable foreign keys on every connection, bounded busy handling and short
   transactions. Record the actual engine version.
2. Take one immutable Observation through `init` → `exec` → a real Monty
   host call → SQLite → a read in a fresh process. Verify the Rust Monty
   integration and matching worker together before pinning them. This finds
   worker-discovery or value-conversion problems while the API is small.
3. Extend that path to all seven kinds. Capture selectors distinguish excerpts.
   The host owns metadata. Scope receipts to vault, actor and request ID, with
   a canonical argument hash. Keep source/episode identity and goal/task
   business keys separate. Ensure operations report definition mismatches.
   Keep exact history from the first versioned Assessment link.
4. Add policy-scoped concern/guardrail authoring, explicit triage, task
   eligibility, atomic claim and token-checked completion. Deliver a worker
   brief with the goal criteria, current guardrails, prior attempts and evidence.
   Record a synthetic tool result as evidence, optionally link a reusable
   Assessment, and evaluate the goal separately. Use direct guest calls in
   `exec` until the procedure catalog lands in M3.

**Exit evidence.** Drive the [Sentry planner](handoff/examples/sentry_planner.py)
through the JSON CLI. Replay input after losing a response, then race planners
with different request IDs for one business key. Observe one goal and task.
Reusing a successful request ID with changed arguments returns a conflict.
Race two independent CLI processes for that task and observe exactly one live
claim. In a third process recover the goal, evidence and exact Assessment basis,
including an Assessment created before the goal and cited by multiple work
records. Edit a supporting record and resolve the original pinned revision.
Read between two revision-checked operations and show the edit still succeeds.
Repeated reads preserve content revisions and freshness. Show the task completed while the goal still
awaits explicit evaluation. Demonstrate an isolated second vault, policy
permissions, and a clearly labeled unsupported or competing hypothesis.

```text
/goal Implement milestone 1, “One reliable work loop”, in ROADMAP.md. Follow its Fireweed workflow and build order, starting with the queued bind-local-vault change or its first unfinished consumer. Carry the synthetic Sentry workflow through the real Rust CLI, Monty and SQLite. Finish when the milestone’s exit evidence and assigned checks pass, STATUS.md identifies the executed evals, and the implementation PR is open.
```

## 2. Reliable continuation

**Build order.** Complete revision-checked edits, pinned reads and histories.
Add claim renewal, release, expiry replacement, revocation and late attempt
evidence. Enforce same-goal acyclic dependencies, terminal-goal constraints
and paused-goal completion semantics. Add Assessment basis replacement,
atomic two-revision supersession and retraction, and direct-basis review
signals. Use an injected clock for lease deadlines.

Make recovery work across process boundaries. A replay returns the historical
receipt before checking the current lease. Expose current ownership separately.
Implement the bounded [batch](handoff/contracts/batch.schema.json) with
backward-only references and one outer receipt. Add fixed-high-water change
pages, compare-and-set checkpoints, deferred triage and blocked-work queries.
Return structured guest errors, CLI commit status and receipt references even
when a later call, timeout or result serialization fails.

**Exit evidence.** Lose a completion reply, recover its original result, and
reject reuse with changed arguments. Expire a claim, replace it and accept the
old worker's late receipt while the new owner retains control. Inject a stale
token into the [completion batch](handoff/examples/complete_with_evidence.json)
and verify that the staged evidence, change event and receipt roll back. Fail
the second call of an ordinary program and recover the first call's receipt.
Page filtered changes through identical timestamps and an empty matching page
while new events arrive. Resume a planner from its acknowledged cursor. Reads
and renewals leave the semantic feed quiet. Exercise limits, lock deadlines
and Assessment conflicts through public operations.

```text
/goal Implement milestone 2, “Reliable continuation”, in ROADMAP.md on the passing milestone 1 work loop. Follow the shared Fireweed workflow. Demonstrate recovery with real connections, deterministic lease time, lost replies, atomic batches and explicit checkpoints. Finish when the milestone’s exit evidence and assigned checks pass, the earlier CLI scenario still passes, STATUS.md records the results, and the implementation PR is open.
```

## 3. Retrieval and procedures

**Build order.** Extend `views` to bounded discovery, full-text search, line
ranges, stable virtual paths and task/goal/Assessment briefs. Report omissions
and the minimum budget if mandatory guidance will not fit. Deduplicate content
materialization per item, revision and invocation. Add explicit, revision-bound
check reports for reverified evidence. Use the same capability checks in
direct reads and the read-only virtual filesystem.

Add the revisioned procedure catalog, `describe`, discovery and validated
`args`. Generate or verify guest stubs against runtime signatures. Implement
the six [built-ins](handoff/docs/04-retrieval-procedures-and-interchange.md#initial-built-ins)
under reserved aliases. Pin the invoked source revision and hash, apply its mode
ceiling, and reject nested calls. For `builtin.worker.next`, keep the committed
claim recoverable even when assembling the subsequent brief fails.

**Exit evidence.** Run the [guest examples](handoff/examples/) against the
production services. Run a saved read procedure in two fresh sessions, exercise
a lower-privilege caller and check direct, batch and virtual-file write denial.
On the same task corpus, answer the same question with structured queries and
Markdown reads. Compare returned evidence IDs, bytes and host calls. Include a
support-response draft with the no-post guardrail visible in its worker brief.
Verify traversal rejection, cross-vault isolation and bounded results.

```text
/goal Implement milestone 3, “Retrieval and procedures”, in ROADMAP.md after milestone 2. Follow the shared Fireweed workflow. Use real Monty sessions for saved procedures and exercise structured and Markdown retrieval on the same corpus. Finish when the milestone’s exit evidence and assigned checks pass, prior milestone evals pass, STATUS.md records the comparison and checks, and the implementation PR is open.
```

## 4. Portability and operations

**Build order.** Implement OKF v0.3 export with the v0.2 Context Vault profile.
Include stable IDs, source selectors, typed links, unknown extensions, and the
bounded closure of exact historical revisions. Preserve procedure source and
omit live authority. Implement `import-plan` and bounded `import-apply` with
input hashes, expected revisions and destination vault/epoch checks. Validate
paths and version mappings before applying a batch.

Add consistent database backup and restore, transactional schema migrations
with a prior backup, and packaging for the supported systems. Use the installed
CLI to locate the pinned Monty worker from outside the development checkout.

**Exit evidence.** Start with the [seven-kind bundle](handoff/examples/okf-bundle/),
then export a live vault whose Assessment basis points to an older revision.
Round-trip both and resolve the exact historical content. Exercise a stale plan,
changed file, unresolved reference, duplicate ID and escaping path. Same-vault
import preserves epoch and unrelated claims. New-vault import maps versions
and blocks formerly claimed work for reconciliation. Policy adoption requires
policy capability and imported code runs only on explicit invocation. Restore
a backup with a new epoch and invalidated claims/checkpoints. Migrate an older
database and rerun the M1 workflow with the cleanly installed CLI.

```text
/goal Implement milestone 4, “Portability and operations”, in ROADMAP.md after milestone 3. Follow the shared Fireweed workflow. Prove historical OKF round trips, import conflict handling, restore identity changes, migration and a clean install with the real worker. Finish when the milestone’s exit evidence passes, the release checklist has production evidence for checks 1–24, STATUS.md records supported systems and remaining limitations, and the implementation PR is open.
```

## Acceptance coverage

Use the numbers from the [handoff checklist](handoff/docs/05-implementation-and-validation.md#required-technical-checks).
The table assigns each check to the milestone that closes it. Earlier slices
can exercise part of a later check. All entries currently await production evals.

| Milestone | Technical checks to close | Product scenarios to retain as regressions |
| --- | --- | --- |
| 1 | 1, 4–7, 21, 23 | Duplicate and reopened episodes, shared and split goals, separate excerpt selectors, all tasks done with unmet criteria, independent vaults |
| 2 | 2, 3, 8–10, 14–17, 22, 24 | Late receipts and blocked follow-up, changed or retracted basis, explicit evaluation with an external issue still open |
| 3 | 11–13 | Draft a support response under no-post guidance, inspect historical evidence from structured and Markdown views |
| 4 | 18–20 | Portable content with historical basis, operational recovery, installed CLI running the original work loop |

The [validation record](handoff/reviews/VALIDATION.md) reports ten Python/SQLite
tests and nine grouped Monty smoke checks. The [v0.2 addendum](handoff/reviews/ASSESSMENT_ADDENDUM.md)
reports seven-kind fixture validation and four guest examples in six fresh
sessions with synthetic callbacks. Track production coverage separately in
`STATUS.md` by check number, spec ID, eval and actual result.
