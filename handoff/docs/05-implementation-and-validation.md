# 05 — Implementation plan and validation

## Recommended stack

Use a Python 3.12+ host for the first production implementation, SQLite, and a pinned Monty package. The real runtime spike used `pydantic-monty==1.7.0`, with matching client/runtime 1.7.0. Choose a maintained SQLite distribution and record the actual runtime engine version; the semantic spike used SQLite 3.53.1.

Python is a recommended implementation choice, not a user requirement. It allows direct reuse of the verified Monty Python API and a small SQLite domain layer. If a compiled distributable becomes important, a Rust host using `monty-pool` is a sound alternative. Keep the API, data model, and acceptance tests independent of host language.

The guest programs still execute in Monty. Do not use host Python `eval`/`exec` to execute untrusted procedure source. No web server, MCP server, vector database, or agent framework is necessary for the confirmed local CLI use case. A future MCP adapter can call the same application service.

## Suggested package structure

| Module | Responsibility |
| --- | --- |
| `cli` | Invocation parsing, JSON output, stdin/file inputs |
| `domain` | Types, transitions, validation, dedupe semantics |
| `storage` | SQLite transactions, schema/migrations, history, search |
| `service` | Host operations, capabilities, request receipts |
| `runtime` | Monty sessions, host module, limits, error translation |
| `procedures` | Catalog, revisioning, input schemas, built-ins |
| `rendering` | Virtual Markdown paths and stable renderings |
| `interchange` | OKF profile, manifests, import plans, export |
| `backup` | Consistent backup and restore identity/claim handling |

Keep the domain layer callable without Monty so concurrency and transactional behavior can be tested directly. Also test the real guest-to-host path; passing domain tests alone does not prove sandbox integration.

## Milestones

### 1. One reliable work loop

Implement vault creation/selection, observations, Assessment records with versioned basis, trigger ingestion, concerns/guardrails authoring, idempotent goal/task creation, claims, evidence reporting, completion, and a task context view. Expose them through a small Monty host module and JSON CLI.

Use the synthetic Sentry scenario. Run two independent CLI processes against one task. Finish it with evidence and a linked Assessment when the interpretation is reusable, then reconstruct the goal in a fresh process. Add explicit goal acceptance evaluation and trigger triage. This establishes useful behavior before broad import/export or interface polish.

### 2. Reliable continuation

Add item histories, semantic change feed, explicit checkpoints, expected-revision writes, stable error codes, receipt recovery, prior-attempt reconciliation guidance, and blocked/deferred work queries. Verify failures after commits and errors inside a bounded atomic batch.

### 3. Reusable retrieval and agent ergonomics

Implement stored procedures, input validation, read/work capability intersection, protected built-ins, discovery documentation, and generated Python stubs. Add bounded file-like reads and text search. Compare a direct query workflow with a virtual Markdown workflow using the same task corpus.

### 4. Portability and operational completeness

Implement stable OKF export, bounded import plans/application, consistent backup/restore, schema migrations, and packaging. Import claims as blocked work needing reconciliation. Test round trips and conflict reports. Verify clean installation and Monty worker discovery on supported systems.

## Product acceptance scenarios

| Scenario | Required result |
| --- | --- |
| Reingest identical Sentry episode | Same trigger/capture; no duplicate goal |
| Reopen issue | Explicit new episode or reopening; old work preserved |
| Two reports describe one bug | Several triggers can link to one goal |
| One message requests two outcomes | One trigger can link to separate goals |
| Two excerpts at one commit | Distinct capture selectors coexist |
| Worker discovers uncertainty | Evidence and assessment recorded; task blocked or follow-up created |
| Support request under no-post guardrail | Proposed response saved as deliverable; external posting remains the agent's separate responsibility |
| All tasks done but criterion unmet | Goal remains active until an explicit acceptance evaluation resolves it |
| Goal achieved while Linear issue open | External issue remains unchanged unless a distinct permitted action occurs |
| Separate project and busywork vaults | No implicit cross-vault search, mutation, or session reuse |

## Required technical checks

1. Race two actual connections/processes for one eligible task; exactly one receives a current claim.
2. Replace an expired claim and reject the prior token for renewal/completion.
3. Preserve a late external receipt without changing current task ownership.
4. Replay a committed request after a simulated lost reply; return its original result without duplicates.
5. Reject reuse of a successful request ID with different arguments.
6. Run two planner processes with the same business key and different request IDs; one goal exists.
7. Perform a read between a record read and revision-checked edit; telemetry does not cause a conflict.
8. Renew a claim without advancing the semantic feed or item revision.
9. Fail atomic completion after staging evidence; evidence/state/events/receipt all roll back.
10. Fail a multi-call program after an earlier commit; report partial execution accurately.
11. Deny semantic writes from a read-mode procedure, including indirect paths through batch or virtual filesystem operations.
12. Execute a saved procedure in a fresh session with validated `args` and no hidden globals.
13. Reject cross-vault paths, traversal, unsupported OS operations, arbitrary SQL access, and attempts to forge host metadata.
14. Exercise print/result limits, host-call deadlines, database busy handling, and resource errors without claiming rollback of already committed work.
15. Page changes with identical timestamps and filters; no missed events, false acknowledgments, or read-induced wakeups.
16. Reject task-dependency cycles and prohibit cancelled dependencies from silently satisfying successors.
17. Enforce task-state transitions, terminal-goal constraints, policy capabilities, and goal outcome evaluation.
18. Round-trip OKF content/extensions, reject conflicting edits, keep source identities/selectors, and never restore live claims through Markdown import.
19. Restore a database backup with a new epoch and invalidated live claims/checkpoints.
20. Verify a clean install can locate the pinned Monty worker and run real host functions.
21. Create an Assessment before any goal, link it to several work records, and retrieve its exact historical basis after edits.
22. Surface a changed/retracted direct basis without declaring the Assessment false, rewriting old links, or automatically blocking tasks.
23. Allow a clearly labeled unsupported hypothesis, reject an empty basis without its explanation, and keep competing active assessments distinct.
24. Supersede/retract an Assessment atomically with revision checks, preserving history and policy authority boundaries.

Use deterministic injected time for lease tests; avoid sleeps. Use real database concurrency for the claim test. Test the current pinned runtime, not an emulation of its external-function mechanism.

## Experiments included in this package

- `prototype/monty_smoke.py` checks real Monty host-function/module exchange, metadata validation, retrieval telemetry, fresh-session procedure source, read-only virtual files, denied OS access, and a memory limit. See `prototype/MONTY_SPIKE.md` for exact versions and setup lessons.
- `prototype/vault_core.py` with `prototype/test_vault_core.py` checks a deliberately small SQLite implementation of mutation/claim/retry behavior. See `prototype/README.md` for exact implemented methods and omissions.
- `prototype/check_examples.py` type-checks and executes the proposed guest examples in real Monty with synthetic callbacks, including a repeated planner invocation. This checks example compatibility, not the complete domain service.

The two experiments are independent. They do not yet constitute a full CLI or an end-to-end Monty-plus-SQLite application. Their checks are evidence for individual architectural seams, not a production security audit or full acceptance suite. The production backlog remains the checklist above.

## Non-goals for the first release

External source connectors; an internal LLM; continuous autonomous scheduling; multiple-machine direct database access; cross-vault transactions; an external-action policy broker; semantic policy inference; automatic bidirectional filesystem synchronization; full event sourcing; a mandatory embedding pipeline; durable arbitrary interpreter snapshots; automatic execution of imported code.

## Decisions to revisit only if requirements change

| Change in requirement | Reconsider |
| --- | --- |
| Native standalone binary distribution | Rust host and Monty worker packaging |
| Agents on several machines | Service transport/authentication; database remains local to its owning service |
| Several writable service replicas | Database/server topology and stronger coordination |
| Direct editing in editors/Git becomes primary | File authority, reconciliation, and multi-file transaction design |
| Hard restrictions on external tools | Enforcement integration at the external tool executor |
| Reusable analyses need claim-by-claim behavior | Consider finer structure within Assessment; the first version already has the type |
| Shared global policy across vaults | Explicit inheritance, revision propagation, and conflict rules |

Do not add these systems solely because they might be useful later.
