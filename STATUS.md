# Project status

## Milestone 4 — Portability and operations

The installed CLI can export OKF v0.3 with the Context Vault v0.2 profile, review and apply a bounded import, back up a live vault, and restore into a new directory. Production evals passed for all 24 handoff checks. [Operator guide](packages/app/src/internal/operations/README.md) · [Fireweed changes 0022–0026](changes/archive/)

### Supported systems

| Tested system | Install and runtime | Observed result |
| --- | --- | --- |
| macOS 26.5.1, Apple Silicon arm64 | Rust 1.98.0, Python 3.12.9, native Monty 1.7.0 | All 185 workspace cases passed in the debug profile. |
| Debian 12.15 Linux arm64, in a container | Rust 1.98.0, Python 3.11.2, native manylinux aarch64 Monty 1.7.0 | All 185 workspace cases passed in the release profile. |

On each system, the source installer built the locked host and installed the pinned worker wheel into a fresh prefix using primed offline caches. An independent run from outside the development checkout, with `MONTY_BINARY` unset, located that prefix's worker and passed the original Sentry planner, worker and Assessment scenarios. All three scenarios also passed against migrated copies of the original unversioned vault fixture. The retained install eval sets `PATH` to the install prefix's `bin` alone. [Installer](packages/app/src/internal/operations/install.sh) · [Installed-CLI eval](packages/app/tests/support/portability.py)

### Portability and recovery evidence

- Imported the seven-kind handoff fixture, exported it and imported the export into another vault. Stable IDs, the Observation selector and body hash, and a nested third-party frontmatter extension survived. A separate live corpus pinned a goal to an earlier Assessment that itself cited earlier evidence. Its imported brief resolved the original bodies through the version map. [OKF-001](packages/interchange/tests/round_trip_okf.rs) · [VLT-028–030](packages/vault/tests/exchange_vault_snapshots.rs)
- A changed input after planning required a new plan. Changing a read-only historical file before planning also failed against its manifest hash. Restoring the original historical file and editing the current document allowed a fresh plan to succeed. Stale revisions, duplicate identities, unresolved links, escaping paths, symlinks and wrong-epoch plans left the destination unchanged. [OKF-002–003](packages/interchange/tests/okf/verified_apply.rs)
- A same-vault edit preserved the epoch and an unrelated worker's live claim. A foreign import kept the exact claimed revision as history and blocked the current task for reconciliation. Explicit policy adoption required policy mode at review and apply. A saved procedure retained its source hash and created its marker Observation only when explicitly invoked. [APP-009](packages/app/tests/support/portability.py)
- A WAL backup preserved committed work, immutable revisions and attempt history. Restore retained the vault ID, changed the feed epoch, revoked the claim and cleared the active checkpoint. A plan from the old epoch failed even when its earlier receipt was in the backup. The original vault still accepted its worker's completion. [VLT-031](packages/vault/tests/recover_vault_database.rs)
- Opening or initializing a supported unversioned vault wrote an independently readable `vault.pre-migration.sqlite3` before upgrading to schema 1. A late schema collision rolled back earlier DDL. A separate run created a populated vault with the M3 CLI, migrated it with the installed M4 CLI and recovered the identical task, vault ID and epoch. The backup remained at schema 0. [VLT-032](packages/vault/tests/recover_vault_database.rs) · [Process migration eval](packages/app/tests/support/portability.py)

### Release checklist

The check numbers follow the [handoff acceptance criteria](handoff/docs/05-implementation-and-validation.md#required-technical-checks). Each row identifies the production interface exercised and the observed outcome.

| Check | Observed outcome | Retained evidence |
| ---: | --- | --- |
| 1 | Two CLI workers raced for one task. Exactly one obtained a live claim. | [APP-003](packages/app/tests/sentry_work.rs) |
| 2 | A replacement acquired the task at expiry. The old token failed renewal and completion. | [VLT-015](packages/vault/tests/continuation/work.rs) |
| 3 | A late Observation stayed on the old attempt while the replacement kept ownership. | [RUN-005](packages/runtime/tests/resume_guest_work/operations.rs) |
| 4 | A fresh process recovered the result after a discarded completion reply. | [APP-006](packages/app/tests/support/continuation.py) |
| 5 | Changed arguments under the same successful request ID produced a conflict. | [APP-002](packages/app/tests/support/sentry.py) |
| 6 | Two planner processes with different request IDs converged on one goal and task. | [APP-002](packages/app/tests/sentry_work.rs) |
| 7 | Intervening reads preserved the revision and a subsequent checked edit succeeded. | [APP-004](packages/app/tests/support/sentry.py) |
| 8 | Renewal extended the lease while the task revision and change feed stayed stable. | [VLT-015](packages/vault/tests/continuation/work.rs) |
| 9 | A stale completion token rolled back the batch's staged evidence, state, events and receipt. | [VLT-019](packages/vault/tests/continuation/batch.rs) |
| 10 | A failing second call reported partial execution and the first call's recoverable receipt. | [APP-005](packages/app/tests/reliable_continuation.rs) |
| 11 | A saved read procedure was denied writes through direct calls, batches and virtual files. | [APP-007](packages/app/tests/support/retrieval.py) |
| 12 | Saved source ran in two fresh sessions. Invalid args and stale revisions were rejected. | [RUN-007](packages/runtime/tests/execute_saved_procedures/procedures.rs) |
| 13 | Foreign records, traversal, raw SQL, unsupported OS calls and forged host arguments were rejected. | [APP-007](packages/app/tests/support/retrieval.py) |
| 14 | Output limits, guest timeout, lock contention and invocation expiry preserved earlier commits. | [RUN-006](packages/runtime/tests/resume_guest_work/accounting.rs) · [VLT-020](packages/vault/tests/continuation/limits.rs) |
| 15 | Filtered pages advanced across equal timestamps and empty pages. Only explicit acknowledgement moved the checkpoint. | [APP-006](packages/app/tests/support/continuation.py) |
| 16 | Cycles and cross-goal dependencies were rejected. A cancelled predecessor kept its successor ineligible. | [VLT-016](packages/vault/tests/continuation/work.rs) |
| 17 | Task transitions checked ownership, terminal goals rejected new work, and explicit evaluation recorded an unmet criterion. Policy writes required policy mode. | [VLT-016](packages/vault/tests/continuation/work.rs) · [APP-003–004](packages/app/tests/support/sentry.py) |
| 18 | The fixture and a live vault round-tripped selectors, an unknown extension, procedure source and exact historical basis. Stale or changed imports failed, same-vault edits preserved unrelated ownership, and foreign claims became blocked tasks. | [OKF-001](packages/interchange/tests/round_trip_okf.rs) · [OKF-002–003](packages/interchange/tests/okf/verified_apply.rs) · [APP-009](packages/app/tests/support/portability.py) |
| 19 | A WAL snapshot restored under the same vault ID with a new epoch. Old tokens, checkpoints and import plans were invalid in the restored vault. The source worker could still complete its task. | [VLT-031](packages/vault/tests/recover_vault_database.rs) · [APP-009](packages/app/tests/support/portability.py) |
| 20 | From outside the checkout, the installed CLI found Monty 1.7.0 and completed the original planner, concurrent worker and historical Assessment scenarios. | [APP-010](packages/app/tests/operate_portable_vaults.rs) |
| 21 | Two goals cited the same pre-goal Assessment. A fresh reader resolved its original basis after two policy edits. | [APP-004](packages/app/tests/support/sentry.py) |
| 22 | A changed or retracted basis raised a review signal and preserved the conclusion, pins and task eligibility. | [VW-003](packages/views/tests/work_context.rs) |
| 23 | An unsupported hypothesis required a basis note and coexisted with a supported competing Assessment. | [APP-004](packages/app/tests/support/sentry.py) |
| 24 | Supersession checked both revisions atomically. Retraction preserved history, and work callers could not edit policy. | [VLT-017](packages/vault/tests/continuation/records.rs) |

The interchange module reads one transactionally consistent vault snapshot for OKF serialization. Its direct dependency is `vault`. The `views` module renders bounded Markdown for guest retrieval. [Module graph](ROADMAP.md#module-boundaries)

### Reproduce the release checks

Run these commands from the source tree with Rust 1.98.0, cargo-nextest 0.9.150, Fireweed 0.3.1, uv, Python 3.11 or later and Monty 1.7.0 available. For offline installation, prime Cargo's registry cache and uv's cache for the native worker wheel first.

```sh
cargo test --offline --locked --workspace
cargo fmt --all -- --check
CARGO_TARGET_DIR="$PWD/target" CARGO_NET_OFFLINE=true UV_OFFLINE=true fireweed ci origin/main..HEAD
```

The 154-case M3 baseline passed before implementation. The release has 185 cases across vault (89), views (18), runtime (48), interchange (9) and app (21). The Linux run used `cargo test --offline --release --locked --workspace`. Fireweed CI passed history, module evals, boundaries and scratch doctor canaries. Fireweed reported length advisories for VLT-015, VLT-016, VLT-026 and the app, runtime and vault Decisions sections. The package diff passed the whitespace check. Fireweed's generated archive 0022 ends with a blank line.

### Remaining limitations

- Support is verified for the two arm64 environments above. Other operating systems and architectures have no release evidence here. Distribution uses a source build and a platform-specific worker wheel.
- One import is one atomic batch. The ceiling is 1,000 record versions including the pinned closure, 100 procedures, and 8 MiB of compact vault data. The filesystem layer allows up to 32 MiB of formatted input. Larger snapshots fail explicitly. Automatic partitioning and partial export are outside this release.
- Portable history contains current records and the exact closure of their pinned links. Use database backup for complete operational history, receipts and telemetry. Restore requires a fresh destination directory and writes a new epoch. After restore, restart consumers with fresh cursors and review blocked work.
- Plans record the bundle's absolute location and actual file hashes. Moving a bundle or editing current content calls for a new plan. Foreign concerns, guardrails and policy procedures can be staged until a policy caller explicitly adopts them.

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
