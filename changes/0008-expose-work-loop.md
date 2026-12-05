---
module: runtime
set:
  depends_on: [vault, views]
---

## Motivation

The planner and workers use direct calls from fresh Monty guest programs to coordinate, record results and reconstruct context.

## Interface

Extend the bound context module with the M1 operations in the vault and views specs. Use their retained interfaces and add the matching views path dependency. Keep SQL, policy decisions, claim selection and brief assembly in their owners.

Use read_task_execution and read_goal_resolution at the returned record revision to populate task payload.claim_summary, task payload.result and goal payload.resolution. Keep caller-provided JSON such as external artifact data opaque. Include the vault's set_goal_state operation for pausing and resuming claim eligibility.

## Added

### new:direct-work-calls
Monty programs MUST be able to use the implemented planner, worker, policy and brief calls with their v0.2 guest signatures. Pass the invocation's authority, actual actor and selected vault on every call. Convert the complete result, including pinned links and attempt evidence. Preserve distinguishable host failures and capture prints. The supplied sentry_planner.py must run unchanged with a concern_id in args.

### new:historical-work-results
Current and exact-revision task and goal reads MUST expose the saved execution or evaluation fields in the v0.2 payload. A replay and its receipt MUST return the same guest-visible record as the original operation, including when the task has since completed. Public task records expose only the claim summary. The successful claimant receives the token in its claim result.

## Modified

## Removed

## Decisions
