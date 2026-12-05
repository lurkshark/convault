# Project status

Milestone 1 is in progress. The applied `bind-local-vault` change gives each explicitly selected directory durable identity and its own change-log epoch. The remaining Fireweed queue follows the Observation path through Monty and the CLI, then adds planning, claims, evidence, briefs and goal evaluation.

## Executed verification

| Scope | Spec IDs and eval | Result |
| --- | --- | --- |
| Durable binding | VLT-001, VLT-002 in `packages/vault/tests/bind_local_vault.rs` | Three fail-first cases, then three passes in `fireweed verify bind-local-vault` and `fireweed done bind-local-vault`. Includes a child-process reopen, competing directories and missing vaults. |
| Observation capture and receipts | VLT-003–005 in `packages/vault/tests/capture_observation.rs` | Ten fail-first cases, then all ten passed along with the three binding evals in Fireweed and `cargo test --offline -p vault --tests`. Covers selectors, immutable reads, independent-process replay, conflicts, scope, prior vaults and concurrent receipt arbitration. |
| SQLite selection | `SELECT sqlite_version()` through the locked bundled rusqlite library | 3.54.1 on macOS arm64. Vault initialization selects WAL. Connections enable foreign keys and a three-second busy timeout. |
| Bound Monty session | RUN-001–002 in `packages/runtime/tests/` | Four host-call and six isolation/limit evals failed on the stub and passed with the real worker. |
| JSON CLI | APP-001 in `packages/app/tests/execute_local_program.rs` | All four fail-first process evals passed after implementation. An independent CLI probe initialized a vault, captured a Sentry Observation, and returned its exact revision and body in a separate reader invocation. |
| Runtime selection | Standalone Rust checkout/import/callback probe against `monty-runtime 1.7.0` | monty-pool 1.7.0 imported context, suspended at read_item and returned a dictionary whose revision the guest read. The worker needed a resolved path. The Rust client requires Rust 1.98, now pinned in the workspace. |

The foundation passed `fireweed ci origin/main..HEAD`, including the doctor canaries. The boundary hook handles the macOS system Python used in scratch.

## Acceptance

Production checks 1, 4–7, 21 and 23 await the process-level work-loop evals. The [prototype validation](handoff/reviews/VALIDATION.md) and [Assessment addendum](handoff/reviews/ASSESSMENT_ADDENDUM.md) describe separate handoff experiments.

The first CLI Observation round trip passes. The work-loop acceptance probe reaches the first unfinished host call, `create_policy_item`. The next queued change is `plan-work-from-evidence`. The Fireweed boundary hook now accepts Cargo registry dependencies whose metadata omits the path field. The restored vault implementation passed the corrected hook.
