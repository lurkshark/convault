# Project status

Milestone 1 is in progress. An Observation can be captured and recovered across fresh Rust CLI and Monty invocations. The vault also supports planning across all seven record kinds.

## Executed verification

| Scope | Spec IDs and eval | Result |
| --- | --- | --- |
| Durable binding | VLT-001, VLT-002 in `packages/vault/tests/bind_local_vault.rs` | Three fail-first cases, then three passes in `fireweed verify bind-local-vault` and `fireweed done bind-local-vault`. Includes a child-process reopen, competing directories and missing vaults. |
| Observation capture and receipts | VLT-003–005 in `packages/vault/tests/capture_observation.rs` | Ten fail-first cases, then all ten passed along with the three binding evals in Fireweed and `cargo test --offline -p vault --tests`. Covers selectors, immutable reads, independent-process replay, conflicts, scope, prior vaults and concurrent receipt arbitration. |
| SQLite selection | `SELECT sqlite_version()` through the locked bundled rusqlite library | 3.54.1 on macOS arm64. Vault initialization selects WAL. Connections enable foreign keys and a three-second busy timeout. |
| Bound Monty session | RUN-001–002 in `packages/runtime/tests/` | Four host-call and six isolation/limit evals failed on the stub and passed with the real worker. |
| JSON CLI | APP-001 in `packages/app/tests/execute_local_program.rs` | All four fail-first process evals passed after implementation. An independent CLI probe initialized a vault, captured a Sentry Observation, and returned its exact revision and body in a separate reader invocation. |
| Planner and history | VLT-006–011 in `packages/vault/tests/plan_work_from_evidence.rs` | All 12 new cases failed first and passed after implementation. They cover capture and episode identity, policy authority, pinned and competing Assessments, business-key arbitration, triage, scoped receipts, and bounded reads. All 39 vault, runtime and app evals passed. |
| Claims, completion and goal evaluation | VLT-012–014 in `packages/vault/tests/claim_and_evaluate_work.rs` | Nine new fail-first cases passed. They exercise concurrent claimants, paused-goal eligibility, deterministic lease expiry and replacement, token ownership, evidence, and separate explicit goal evaluation. Fireweed verified 48 passing evals across the workspace. |
| Work briefs | VW-001–002 in `packages/views/tests/work_context.rs` | Five fail-first cases passed. Task briefs include active guardrails, evidence and attempts. Goal briefs distinguish task completion from evaluation. Assessment briefs resolve exact support revisions. Compact JSON budgets reject mandatory guidance that cannot fit. |
| Runtime selection | Standalone Rust checkout/import/callback probe against `monty-runtime 1.7.0` | monty-pool 1.7.0 imported context, suspended at read_item and returned a dictionary whose revision the guest read. The worker needed a resolved path. The Rust client requires Rust 1.98, now pinned in the workspace. |

The foundation passed `fireweed ci origin/main..HEAD`, including the doctor canaries. The boundary hook handles the macOS system Python used in scratch.

## Acceptance

Production checks 1, 4–7, 21 and 23 await the process-level work-loop evals. The [prototype validation](handoff/reviews/VALIDATION.md) and [Assessment addendum](handoff/reviews/ASSESSMENT_ADDENDUM.md) describe separate handoff experiments.

Both the planner implementation at `7eee0fb` and the claim implementation at `ec4a45e` passed `fireweed ci origin/main..HEAD` in a clean checkout. The early CLI fails the Sentry acceptance probe at its first policy guest call. The views implementation at `b5265fb` passed its Fireweed verification. Guest dispatch and fresh-process work-loop acceptance remain in the queue.
