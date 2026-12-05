# Context Vault implementation roadmap

Start by proving that a Rust host can run one bounded Python program against
the matching Monty worker. Then take a single capture through the CLI into
SQLite and read it back from a fresh process. Every later milestone extends
that path. Chapter 7 sets the [acceptance gates](handoff/docs/07-implementation-and-acceptance.md).
Record implementation evidence in [STATUS.md](STATUS.md).

| Milestone | Depends on | What an agent can demonstrate at exit |
| --- | --- | --- |
| M0. Rust and Monty | Fireweed baseline | Run a typed callback, interrupt a worker, and run a clean session afterward |
| M1. Durable vault core | M0 host dispatch | Replay a lost capture and read its exact revision from another process |
| M2. Safe worker coordination | M1 history and receipts | Recover interrupted work, then explicitly evaluate the Goal against pinned evidence |
| M3. Recurring intake and planning | M2 work lifecycle | Restart a planner and finish the Sentry and support scenarios without duplicate work |
| M4. Files, scripts, and recovery | M3 stable operations | Install the CLI with its worker, transfer knowledge, and reconcile a restored vault |

## Module boundaries

The Cargo recipe gives each Fireweed module its own package. The handoff calls
for one deployable CLI and one Rust package, so start with one Fireweed module,
`context-vault` (prefix `CV`). Organize code within it by the responsibilities
below. A later crate split needs a consumer or build constraint that justifies
a second public interface. [Workspace design](handoff/docs/07-implementation-and-acceptance.md)

| Rust boundary | First used | Owns | May call |
| --- | --- | --- | --- |
| Runtime | M0 | Worker discovery, fresh sessions, typed `ctx` stubs, value limits, dispatch and execution outcomes | A narrow host-operation interface supplied at invocation, initially a fixture |
| Domain | M1 | Six item kinds, canonical intent, exact refs, capabilities, relationships and transition rules | Pure Rust values and an explicit clock value |
| Store | M1 | Vault identity/epoch, migrations, SQLite connections, history, receipts, claims, feeds, coherent reads and backup/restore | Domain validation using state read within the operation's transaction |
| CLI | M0 probe, M1 product | Select vault/actor/grants, bind inputs, wire runtime to store, return envelopes and exit status, expose admin commands | Runtime, store, and later the file adapter |
| Files | M4 | Stable virtual paths, bounded Markdown rendering, export manifests and deliberate ingestion mapping | Store snapshots and ordinary authorized operations |

Keep the retained entry points in `packages/context-vault/src/lib.rs` and the
implementations under `src/internal/`. Add a thin `cv` binary target when the
first CLI behavior needs it. The domain owns the rules for a valid transition.
The store is the sole writer and checks those rules against live rows before
committing. The runtime releases control to the guest only after the host call
ends. The file adapter renders snapshots after the read transaction closes.
Exercise each boundary through its observable service or CLI outcome.

## Working through a milestone

1. Read [SYSTEM.md](SYSTEM.md), [STATUS.md](STATUS.md), the selected gate, the
   [module spec](packages/context-vault/SPEC.md), and its projected version
   (`fireweed show context-vault --projected`). Inspect `fireweed status` and
   `fireweed list`. Resume the first unfinished behavior. The baseline has
   an empty queue.
2. Run `fireweed playbook author-change` before writing a change. Use
   `fireweed new-change context-vault SLUG`. Describe the outcome visible to a
   caller, including distinguishable failures and what remains durable. Use
   change-local `new:<slug>` handles for additions and `fireweed stamp SLUG`
   for modified or removed clauses. Scope each change to one testable behavior.
3. Run `fireweed check` and commit the authored change with any required
   scaffolding. When adding a dependency, resolve the workspace lockfile and
   prime the Cargo cache before offline hooks run. Put spec-linked integration
   evals in `packages/context-vault/tests/` and use the retained API or real
   CLI. See the [Cargo recipe](.fireweed/recipes/rust-cargo.md).
4. From a clean worktree use `fireweed next` for the next eligible change.
   When intentionally implementing an authored change on its own branch,
   `--allow-unmerged` enables that workflow. Fireweed drives eval, audit and
   implementation. If stepping manually, claim with `fireweed start SLUG`,
   run `fireweed context SLUG` before each step, and follow its phase playbook.
   Let Fireweed record the phase commits.
5. At milestone review run `fireweed ci origin/main..HEAD` on the implementation
   branch. Exercise the gate below and the assigned chapter 7 checks. Record
   spec IDs, evals, commands, environment, observed results, and outstanding
   limits. Keep prior milestone evals passing.

## M0. Rust and Monty

Start with `fireweed new-change context-vault roundtrip-monty-callback`.
Use the [pinned scaffold](handoff/runtime/README.md) as a fixture. Resolve
the exact Monty 1.7.0 host crates and matching worker, update the workspace
lockfile, and record the compiler, platform, upstream commit, worker path,
version, and hash. Keep the handoff files intact.

**Exit evidence.** Through the Rust host, import `ctx`, supply its stub, bind
`args`, and round-trip a nested value. Show a mistyped call stopped by the
checker and invalid input rejected by the host with checking disabled. Exercise
unknown callbacks, denied OS access, excessive computation or output, isolated
globals, and an interrupted worker. Record the cleanup outcome and run a new
session successfully. Fixture callbacks are sufficient for this gate.
[Runtime contract](handoff/docs/06-rust-runtime.md)

```text
/goal Implement M0, “Rust and Monty”, in ROADMAP.md. Follow the Fireweed workflow, starting with roundtrip-monty-callback or its first unfinished successor. Run the pinned host and matching worker together. Finish when the M0 gate passes and STATUS.md records the tested versions, worker provenance, spec IDs, commands, and results.
```

## M1. Durable vault core

1. Implement local initialization, reopen, schema version and migrations. Check
   the linked SQLite build against the handoff's WAL fix requirement. Verify
   WAL, FULL synchronization, foreign keys and bounded busy handling on real
   connections.
2. Carry one Observation through `cv exec`, Monty and SQLite. Couple state,
   exact history, events and the successful request receipt in one transaction.
   Inject a failure before commit and a lost reply after commit. A fresh
   invocation recovers the original outcome with the same actor and request ID.
3. Add the six kinds, one versioned guidance document, typed reads, exact
   relationships, revision checks and independent read/work/policy grants.
   Distinguish request replay, external capture identity (including selector
   and provider version), and original work intent. Preserve terminal work
   keys and expose conflicts with the existing reference.

**Exit evidence.** Reopen the vault in another process and reconstruct old
bytes after a subsequent edit. Race independent planners for one work key and
writers for one revision. Reusing a capture across Sources adds one discoverable
association. A stale no-op fails, a valid one records only its receipt, and
a later guest error leaves earlier committed calls recoverable. Simulate
post-dispatch loss and resolve an unknown result using the same key. Exercise
policy denial on the direct API, then repeat it as new adapters arrive.
[API](handoff/docs/03-api-and-execution.md) · [Storage](handoff/docs/04-storage-and-workers.md) · [Contract shapes](handoff/contracts/README.md)

```text
/goal Implement M1, “Durable vault core”, in ROADMAP.md after M0. Follow the Fireweed workflow from local vault initialization through one real CLI capture and replay, then cover all six kinds and their identity rules. Finish when the M1 checks and prior evals pass and STATUS.md records evidence from independent processes.
```

## M2. Safe worker coordination

Implement same-Goal dependencies, eligibility and atomic claim. Pin the
post-claim Task, preexisting Goal, and guidance version in the attempt. Add
renewal, release, explicit revocation, late evidence, completion, and separate
Goal evaluation. Serve a bounded context pack from one snapshot, including
complete current guidance, prior attempts, dependency results and visible
omissions. Ship the reserved `worker.next` path here. It rechecks live ownership
and returns recovery information if the claim or subsequent context read fails.

**Exit evidence.** Race independent CLI workers at a barrier with one eligible
Task. Use a controlled clock at the exact expiry boundary, replace the claim,
and replay old and empty polls. Simulate a lost draft-PR acknowledgement and
verify the successor reuses the artifact marker and late evidence. Exercise
finite retry/backoff in the runner. Pause a Goal while a worker holds a claim,
then exercise revocation separately. Reject stale Goal/guidance evaluation,
new Tasks under a terminal Goal, and an impossible mandatory context budget.
[Worker protocol](handoff/docs/04-storage-and-workers.md) · [Worker example](handoff/examples/worker_next.py)

```text
/goal Implement M2, “Safe worker coordination”, in ROADMAP.md after M1. Follow the Fireweed workflow and demonstrate the interrupted external-action scenario with independent CLI workers, exact historical context, and a simulated provider. Finish when M2 and prior evals pass and STATUS.md links the race, recovery, and Goal evaluation results.
```

## M3. Recurring intake and planning

Separate provider scan progress from consumer feed checkpoints. Bind scans
to Source definition, stream and scope, and advance coverage only after captures
are durable. Record immutable Concern reviews, exact Assessment basis, competing
interpretations, due deferrals and explicit supersession. Implement fixed-high-
water change pages using immutable event-time filters. Only a checkpoint cursor
can acknowledge a scanned position and open a fresh window. Ship the read-only
`planner.inbox` builtin.

Add bounded `apply_batch` with one outer receipt, a command allowlist and typed
backward references to earlier results. Couple intended work, review and
checkpoint when the caller requests it. Inject a failure after staging evidence
and before task completion to prove whole-batch rollback. A failed later
ordinary callback preserves earlier successful receipts.
[Planning](handoff/docs/02-intake-and-planning.md) · [Batch fixture](handoff/examples/complete_with_evidence.json)

**Exit evidence.** Run the chapter 7 Sentry and support workflows with synthetic
provider data. Show two planners converge, a later provider update preserves
the prior evidence, and a new Source association wakes its consumer once. A
no-action review applies only to its Concern. A deferral becomes due by time
alone and clears on explicit supersession. Deliver a response draft without
posting. Restart a planner across an empty filtered page with concurrent writes,
then resume from its durable checkpoint and observe the later events.

```text
/goal Implement M3, “Recurring intake and planning”, in ROADMAP.md after M2. Follow the Fireweed workflow. Run the synthetic Sentry and support scenarios through the CLI and prove batch rollback, restartable intake, scoped reviews, and checkpoint recovery. Finish when M3 and prior evals pass and STATUS.md links each scenario and check to its evidence.
```

## M4. Files, scripts, and recovery

Expose bounded paths, exact history and lexical search over the store.
Resolve named scripts to a revision, bind arguments as values and intersect
caller grants with the saved ceiling. Run the two builtins and user scripts
through the same fresh-session path. Produce bounded Markdown packs from one
watermark. Resolve exact refs or mark their omission. Ingest selected content
through ordinary operations with local attribution and explicit policy adoption.

Implement WAL-aware backup, backup-before-migration, and quiesced restore with
epoch rotation. Hold every unfinished Goal paused and every unfinished Task
blocked, including work that was ready at backup. Require separate reconciliation
of both before claiming. Package the CLI with a matching worker or support an
explicit absolute worker path. Report linked SQLite and worker provenance.
[Delivery contract](handoff/docs/05-files-and-delivery.md)

**Exit evidence.** Install into a clean environment on each supported platform
and invoke from outside the checkout. Exercise missing/mismatched worker
diagnostics. Run the supplied guest examples, compare typed and Markdown reads
of the same evidence, and record response sizes and latency. Ingest exported
work as historical content. Verify token redaction, path containment, policy
checks, script limits, and absence of automatic execution. Restore a backup
taken before a simulated external effect, reject old tokens and cursors,
reconcile both ready and claimed work, and demonstrate explicit resume or cancel.

```text
/goal Implement M4, “Files, scripts, and recovery”, in ROADMAP.md after M3. Follow the Fireweed workflow. Exercise files, scripts, deliberate ingestion and restored-vault reconciliation using the installed CLI and matching worker. Finish when all chapter 7 gates and prior evals pass and STATUS.md records the release commands, artifact hashes, platform results, measurements, and remaining limitations.
```

## Acceptance coverage

Use the named rows in [chapter 7, sections 3–6](handoff/docs/07-implementation-and-acceptance.md).
The table assigns the first proof and identifies checks that span milestones.

| Gate | Correctness rows and follow-through |
| --- | --- |
| M0 | Resource budgets at the guest/host boundary. M1 adds callback and database waits, M4 measures installed behavior. |
| M1 | Creation/history, policy separation, Observation identity, work keys, revision conflicts, atomicity, failure/uncertainty. M3 adds transactional batch faults and discovery through the feed. M4 tests policy on scripts and ingestion. |
| M2 | Two-process claim race, claims, exact claim context, pause/terminal, Goal acceptance, dependencies, late evidence, guidance/context. Run the interrupted external action scenario. |
| M3 | Assessment provenance, scans, reviews, change feed, bookkeeping. Run the Sentry investigation and support response scenarios. Test policy checks on batch children. |
| M4 | Saved scripts, file views, export/ingestion, backup/restore, packaging. Run the restored vault scenario and collect the release evidence in section 6. |
