---
module: runtime
phase: applied
run: 20261205T050321-a57ec0d69b26f4cbf39392be
set:
    depends_on:
        - vault
        - views
---

## Motivation

The planner and workers use direct calls from fresh Monty guest programs to coordinate, record results and reconstruct context.

## Interface

Extend the bound context module with the M1 operations in the vault and views specs. Use their retained interfaces and add the matching views path dependency. Keep SQL, policy decisions, claim selection and brief assembly in their owners.

Use read_task_execution and read_goal_resolution at the returned record revision to populate task payload.claim_summary, task payload.result and goal payload.resolution. Keep caller-provided JSON such as external artifact data opaque. Include the vault's set_goal_state operation for pausing and resuming claim eligibility.

## Added

### RUN-003
Monty programs MUST be able to use the implemented planner, worker, policy and brief calls with their v0.2 guest signatures. Pass the invocation's authority, actual actor and selected vault on every call. Convert the complete result, including pinned links and attempt evidence. Preserve distinguishable host failures and capture prints. The supplied sentry_planner.py must run unchanged with a concern_id in args.

### RUN-004
Current and exact-revision task and goal reads MUST expose the saved execution or evaluation fields in the v0.2 payload. A replay and its receipt MUST return the same guest-visible record as the original operation, including when the task has since completed. Public task records expose only the claim summary. The successful claimant receives the token in its claim result.

## Modified

## Removed

## Decisions

## Notes

- Fail-first verification with the Fireweed runtime eval hook and Monty 1.7.0 passed 10 existing evals and failed all four new evals. RUN-003 failed because `ingest_trigger` was absent and the policy call returned a missing-attribute guest error instead of the capability diagnostic. RUN-004 failed because `read_item` returned `NOT_FOUND` for a task seeded through the vault interface and `ensure_task` was absent from the guest module.
- The boundary check and all 39 vault and views evals passed. The RUN-002 unsupplied-operation probe now uses `save_procedure` because this change exposes `ensure_goal`.
- The implementation-writable adapter is `packages/runtime/src/internal/context.rs` for both IDs. It already owns guest operation dispatch and record conversion, with JSON conversion support in `packages/runtime/src/internal/values.rs`.
- Independent CLI processes ran the unchanged Sentry planner, raced planners and workers, and recovered historical Assessment basis. The same three scenarios failed against the earlier Observation-only binary. The runtime manifest and lockfile record the declared views dependency in the author setup commit.
## Provenance

- evals 2026-12-05T05:08:02.309392Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=14 failing=4 passing=10
- audit 2026-12-05T05:08:21.244256Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T05:14:24.909711Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=18 failing=0 passing=18

## Audit

No findings; checked RUN-003, RUN-004
