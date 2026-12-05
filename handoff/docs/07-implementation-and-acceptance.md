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
