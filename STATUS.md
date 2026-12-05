# Project status

## Milestone 3 — Retrieval and procedures

The CLI runs revisioned procedures in fresh Monty 1.7.0 sessions. A caller can discover the six built-ins, inspect or copy their source, and guard a run with an expected revision. The execution envelope identifies the source hash and revision on success and on failures after resolution.

### Same-corpus retrieval comparison

Which captured Observations supported this task’s original diagnosis? Starting with only the support task ID, two independent CLI processes followed the pinned goal and Assessment links. The current Assessment had already replaced its basis with a different Observation. Both runs returned the original two bodies and revision 1 of `obs_a0149df8d1585f86bad721d318491ada` and `obs_ebdb2e0e05c8ec51feb701f02f2203a3`. [Structured guest](packages/app/tests/support/retrieve_structured.py) · [Markdown guest](packages/app/tests/support/retrieve_markdown.py)

| Retrieval path | Host calls | Bytes returned to Monty | Final JSON answer |
| --- | ---: | ---: | ---: |
| Structured record reads in a saved procedure | 5 | 4,457 | 266 bytes |
| Markdown reads of lines 1–40 per document | 5 | 2,577 | 266 bytes |

On this corpus Markdown delivered 1,880 fewer bytes for the same answer. The structured measure uses compact UTF-8 JSON and the Markdown measure uses UTF-8 text. The process eval reconciles both totals with vault materialization events by invocation ID. The worker saw “Do not post to Slack. Save a response draft for review.” Its completed task retained the unsent draft, both citations, and the uncertainty about the customer’s payment. The goal remained active. To reproduce the comparison, run `cargo build --offline --locked --bin context-vault` and `python3 -IB packages/app/tests/support/retrieval.py target/debug/context-vault`. Each run creates a fresh corpus with new IDs. [CLI comparison and claim recovery](packages/app/tests/compare_retrieval_paths.rs)

### Assigned checks

| Check | Specs and retained evals | Observed result |
| --- | --- | --- |
| 11 — Write denial | [VLT-027](packages/vault/tests/store_procedure_revisions.rs), [RUN-007–008](packages/runtime/tests/execute_saved_procedures/), [APP-007](packages/app/tests/support/retrieval.py) | A read procedure invoked by a policy caller and a work procedure invoked by a read caller both failed direct, batch and virtual-file writes. The index, Observation list and receipts stayed unchanged. |
| 12 — Saved procedures | [VLT-026](packages/vault/tests/store_procedure_revisions.rs), [RUN-007–009](packages/runtime/tests/execute_saved_procedures/), [APP-007–008](packages/app/tests/compare_retrieval_paths.rs) | Two fresh sessions ran the saved source with distinct invocation IDs and fresh globals. Invalid args and stale revisions failed before guest execution. All six built-ins copied under user aliases. A failed worker brief preserved the committed claim, replay receipt and token for recovery by a fresh process. |
| 13 — Isolation | [VW-004](packages/views/tests/work_context/markdown.rs), [RUN-008](packages/runtime/tests/execute_saved_procedures/retrieval.rs), [APP-007](packages/app/tests/support/retrieval.py) | Direct and virtual reads rejected foreign IDs and traversal. Unsupported OS operations, SQL access and forged host arguments failed. A large Markdown response exceeded its cap and a one-line excerpt succeeded. |

### Verification and scope

- `cargo test --offline --locked --workspace` passed all **154 cases** across vault (72), views (18), runtime (48) and app (16). The 108-case baseline passed before implementation. All four handoff Python guests ran against production services. The Sentry and reliable-continuation CLI suites also passed separately.
- VLT-023–025 cover full-text search on existing and edited records, revision-bound checks including batch rollback, and deduplicated materialization counts. VW-005 covers omissions, byte sizes, dependency outcomes and mandatory guardrails at the reported minimum budget. [Vault evidence evals](packages/vault/tests/continuation/evidence.rs) · [Bounded briefs](packages/views/tests/work_context/bounded_briefs.rs)
- Search accepts a literal token phrase. Markdown reads return up to 64 KiB. `context.read_text` supports inclusive line ranges and `Path.read_text()` serves whole virtual documents. The catalog validates a documented subset of object parameter schemas, including nullable fields. For `builtin.review_due`, an explicit contradicted freshness check marks an Observation due and a later confirmed check clears the signal for that content revision. [Vault spec](packages/vault/SPEC.md) · [Runtime spec](packages/runtime/SPEC.md)
- `CARGO_TARGET_DIR="$PWD/target" fireweed ci origin/main..HEAD` passed module evals, history, boundary checks and scratch doctor canaries. All five milestone changes are archived. Fireweed reported length advisories for VLT-015, VLT-016, VLT-026 and the vault and runtime Decisions sections. `cargo fmt --all -- --check` and the package-source whitespace check passed. The whole-range whitespace check flags generated trailing blank lines in archives 0017 and 0018. [Phase evidence](changes/archive/)

## Milestone 2 — Reliable continuation

The original Sentry work loop and all eleven continuation checks pass through the production services. Workers can reconcile an uncertain reply against a historical receipt and inspect live ownership separately. Planners can commit their effects and an explicit checkpoint together. [Implementation PR #7](https://github.com/lurkshark/kaj/pull/7)

| Checks | Specs and retained evals | Observed result |
| --- | --- | --- |
| 2, 3, 8 | [VLT-015](packages/vault/tests/continuation/work.rs), [RUN-005](packages/runtime/tests/resume_guest_work/operations.rs) | Independent handles advanced an injected clock to the exact deadline. Renewal preserved revisions and the feed. The expired worker could no longer renew or complete but could attach a late Observation to its own attempt. The replacement retained ownership. |
| 9 | [VLT-019](packages/vault/tests/continuation/batch.rs), [APP-006](packages/app/tests/support/continuation.py) | A stale token in the supplied completion batch rolled back the staged evidence, history, events and receipt. The valid batch committed as one request. A separately discarded completion reply replayed its original result and changed arguments conflicted. |
| 10, 14 | [VLT-020](packages/vault/tests/continuation/limits.rs), [VLT-021–022](packages/vault/tests/continuation/invocation.rs), [RUN-006](packages/runtime/tests/resume_guest_work/accounting.rs), [APP-005](packages/app/tests/reliable_continuation.rs) | A failed second call, guest timeout and result conversion failure each returned partial status and an earlier durable receipt. Print, serialized result, memory, mutation-count and receipt-byte limits preserved prior commits. Independent writer contention distinguished BUSY from invocation expiry. A shared-handle read reproduced a 2-second wait under a 40 ms deadline before the fix. The corrected read and in-progress eligibility scan both stopped at expiry. |
| 15 | [VLT-018](packages/vault/tests/continuation/feed.rs), [APP-006](packages/app/tests/support/continuation.py) | Fresh CLI processes advanced over an empty matching page, read two events with identical commit timestamps, and saw a concurrent event in the next window. A planner lost the reply to its effect-and-checkpoint batch and resumed at the saved cursor. Reads left the checkpoint and semantic feed quiet. |
| 16, 17 | [VLT-016](packages/vault/tests/continuation/work.rs), [APP-006](packages/app/tests/support/continuation.py) | Cross-goal dependencies and cycles failed. A cancelled predecessor left its successor ineligible. A planner explicitly revoked a claim and recovered blocked work by goal. Pausing admitted an already-owned completion. Terminal goals rejected new tasks. A separate evaluation recorded the unmet criterion while the external episode remained open. |
| 22, 24 | [VLT-017](packages/vault/tests/continuation/records.rs), [VW-003](packages/views/tests/work_context.rs), [RUN-005](packages/runtime/tests/resume_guest_work/operations.rs) | A stale replacement revision left both Assessments and the feed unchanged. Supersession updated both records together. Retraction and basis replacement preserved pinned history. A fresh reader saw the direct-basis review signal, original conclusion and eligible task. Work-mode calls could not change policy. |

### Verification and scope

- `cargo test --offline --locked --workspace` passed **108 cases** across vault (57), views (8), runtime (33) and app (10). The 48 new cases use the public vault interfaces, real Monty 1.7.0 sessions and fresh CLI processes.
- `cargo test --offline --locked -p app --test reliable_continuation` passed all three new process scenarios. `cargo test --offline --locked -p app --test sentry_work` passed all three earlier scenarios both before and after implementation. An additional CLI race with the same actor and request ID returned one original and one replay.
- `fireweed ci origin/main..HEAD` passed, including all module evals, boundary and history checks, and scratch doctor canaries. Fireweed reported four length advisories for VLT-015, VLT-016 and the vault and runtime Decisions sections. All five [milestone changes](changes/archive/) are applied.
- The runtime completion batch eval resolves the handoff fixture from the active package directory. A repeat verification had exposed a cached test binary pointing into a removed Fireweed scratch checkout. To exercise cache reuse, run `CARGO_TARGET_DIR="$PWD/target" fireweed ci origin/main..HEAD` twice from the workspace root.
- `cargo fmt --all -- --check` passed. The separate `git diff --check` reported a final blank line in Fireweed's generated 0012 archive. The package source and test diff passed that whitespace check.
- The host uses the existing time limit for both guest execution and total invocation time (five seconds by default). Receipts have a separate 64 KiB allowance. The 100-command, 2 MiB batch supports the milestone 2 schema operations. The roadmap assigns explicit check reports (`record_check`), procedure execution and portable interchange to later milestones.

## Milestone 1 — One reliable work loop


Milestone 1, **One reliable work loop**, passes through the Rust CLI, Monty and SQLite. Independent processes ran the unchanged Sentry planner, recovered a lost reply, competed for work and reconstructed the outcome. The final worker recorded a passing synthetic regression. Its goal stayed active until a separate caller recorded that the draft PR criterion was unmet and explicitly abandoned the goal. [Milestone roadmap](ROADMAP.md) · [Sentry guest](handoff/examples/sentry_planner.py)

### Acceptance evidence

All seven assigned checks passed. The process driver launches the built `context-vault` binary separately for each invocation. It supplies synthetic inputs and compares JSON responses without opening the database. [Retained CLI evals](packages/app/tests/sentry_work.rs) · [Process scenarios](packages/app/tests/support/sentry.py) · [Numbered checks](handoff/docs/05-implementation-and-validation.md#required-technical-checks)

| Checks | Executed eval | Observed result |
| --- | --- | --- |
| 4, 5, 6 | APP-002, planner processes | Discarded the first planner reply, recovered its goal receipt and replayed the original guest. Two processes using different request IDs raced on a new business key. Exactly one created each goal and task, and both returned the same IDs. Changed arguments conflicted under a successful request ID. A new ID reported a definition mismatch and preserved the original. |
| 1 | APP-003, worker processes | Two eligible workers raced on one ready task. One acquired it and one received null. A fresh reader saw one attempt, the guardrail, goal criteria and captured evidence. A wrong token left the task claimed. The owner completed it with a synthetic tool Observation. The goal stayed active until explicit evaluation. |
| 7, 21, 23 | APP-004, historical Assessment context | Created a supported Assessment before any goal and cited it from two goals. Intervening reads preserved revisions and freshness through two policy edits. A new reader recovered the original policy instruction and Observation body at their pinned revisions. An empty basis required an explanation. A labeled unsupported hypothesis and its supported competitor stayed distinct and active. |

The same evals also cover separate vaults, denied concern and guardrail writes, distinct capture selectors, reuse within an episode, and a reopened episode. A Trigger can support two goals, and a goal can cite two Triggers. An independent combined CLI run additionally cited the same pre-goal Assessment from the completed task and the evaluated goal.

### Executed Fireweed evals

| Module | Assigned specs | Retained evals | Passing cases |
| --- | --- | --- | ---: |
| vault | VLT-001–002 | [Durable vault binding](packages/vault/tests/bind_local_vault.rs) | 3 |
| vault | VLT-003–005 | [Observation identity, capture and replay](packages/vault/tests/capture_observation.rs) | 10 |
| vault | VLT-006–011 | [Planning, policy, history and scoped receipts](packages/vault/tests/plan_work_from_evidence.rs) | 12 |
| vault | VLT-012–014 | [Eligibility, claims, completion and goal evaluation](packages/vault/tests/claim_and_evaluate_work.rs) | 9 |
| views | VW-001–002 | [Task, goal and Assessment briefs and byte budgets](packages/views/tests/work_context.rs) | 5 |
| runtime | RUN-001–002 | [Observation sessions](packages/runtime/tests/observation_session.rs), [worker selection](packages/runtime/tests/worker_selection.rs), [execution limits](packages/runtime/tests/execution_limits.rs) | 10 |
| runtime | RUN-003–004 | [Work guest calls and exact-revision receipt payloads](packages/runtime/tests/work_loop.rs) | 4 |
| app | APP-001 | [CLI input, authority, output and process isolation](packages/app/tests/execute_local_program.rs) | 4 |
| app | APP-002–004 | [Sentry process acceptance](packages/app/tests/sentry_work.rs) | 3 |

Each provider change records fail-first results and passing implementation verification. The final three app scenarios already passed after the runtime integration at `5354c46`. Running the same driver against the earlier CLI at `3dd059a` failed on the missing `list_items`, `claim_next_task` and `create_assessment` guest calls. The archived app change records that distinction. [Fireweed phase evidence](changes/archive/)

### Reproducibility

- `cargo test --offline --locked --workspace` passed all 60 cases. To repeat just the three process scenarios, run `cargo test --offline -p app --test sentry_work`.
- `cargo fmt --all -- --check` and `fireweed ci origin/main..HEAD` passed. Fireweed reported one advisory on the length of the vault spec’s Decisions section (326 words against a 300-word guideline).
- The runtime and app Sentry evals read fixtures from the active package working directory. Both passed using the same Cargo target directory that reproduced the missing-fixture failure after a Fireweed scratch checkout was removed.
- Verified on macOS arm64 with Rust 1.98.0, Monty client and worker 1.7.0, Fireweed 0.3.1 and cargo-nextest 0.9.150. A query through the locked bundled rusqlite library returned SQLite 3.54.1. The vault uses WAL, foreign keys on each connection and a three-second busy timeout.
- The roadmap selects a Rust host. A real Rust import and callback probe established the client/worker pairing and the need for Rust 1.98. The runtime resolves the worker executable before launching it. The Fireweed hooks support registry dependencies and the system Python used in a clean macOS scratch checkout.
