# Project status

Milestone 1, **One reliable work loop**, passes through the Rust CLI, Monty and SQLite. Independent processes ran the unchanged Sentry planner, recovered a lost reply, competed for work and reconstructed the outcome. The final worker recorded a passing synthetic regression. Its goal stayed active until a separate caller recorded that the draft PR criterion was unmet and explicitly abandoned the goal. [Milestone roadmap](ROADMAP.md) · [Sentry guest](handoff/examples/sentry_planner.py)

## Acceptance evidence

All seven assigned checks passed. The process driver launches the built `context-vault` binary separately for each invocation. It supplies synthetic inputs and compares JSON responses without opening the database. [Retained CLI evals](packages/app/tests/sentry_work.rs) · [Process scenarios](packages/app/tests/support/sentry.py) · [Numbered checks](handoff/docs/05-implementation-and-validation.md#required-technical-checks)

| Checks | Executed eval | Observed result |
| --- | --- | --- |
| 4, 5, 6 | APP-002, planner processes | Discarded the first planner reply, recovered its goal receipt and replayed the original guest. Two processes using different request IDs raced on a new business key. Exactly one created each goal and task, and both returned the same IDs. Changed arguments conflicted under a successful request ID. A new ID reported a definition mismatch and preserved the original. |
| 1 | APP-003, worker processes | Two eligible workers raced on one ready task. One acquired it and one received null. A fresh reader saw one attempt, the guardrail, goal criteria and captured evidence. A wrong token left the task claimed. The owner completed it with a synthetic tool Observation. The goal stayed active until explicit evaluation. |
| 7, 21, 23 | APP-004, historical Assessment context | Created a supported Assessment before any goal and cited it from two goals. Intervening reads preserved revisions and freshness through two policy edits. A new reader recovered the original policy instruction and Observation body at their pinned revisions. An empty basis required an explanation. A labeled unsupported hypothesis and its supported competitor stayed distinct and active. |

The same evals also cover separate vaults, denied concern and guardrail writes, distinct capture selectors, reuse within an episode, and a reopened episode. A Trigger can support two goals, and a goal can cite two Triggers. An independent combined CLI run additionally cited the same pre-goal Assessment from the completed task and the evaluated goal.

## Executed Fireweed evals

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

## Reproducibility

- `cargo test --offline --locked --workspace` passed all 60 cases. To repeat just the three process scenarios, run `cargo test --offline -p app --test sentry_work`.
- `cargo fmt --all -- --check` and `fireweed ci origin/main..HEAD` passed. Fireweed reported one advisory on the length of the vault spec’s Decisions section (326 words against a 300-word guideline).
- The runtime and app Sentry evals read fixtures from the active package working directory. Both passed using the same Cargo target directory that reproduced the missing-fixture failure after a Fireweed scratch checkout was removed.
- Verified on macOS arm64 with Rust 1.98.0, Monty client and worker 1.7.0, Fireweed 0.3.1 and cargo-nextest 0.9.150. A query through the locked bundled rusqlite library returned SQLite 3.54.1. The vault uses WAL, foreign keys on each connection and a three-second busy timeout.
- The roadmap selects a Rust host. A real Rust import and callback probe established the client/worker pairing and the need for Rust 1.98. The runtime resolves the worker executable before launching it. The Fireweed hooks support registry dependencies and the system Python used in a clean macOS scratch checkout.
