---
module: runtime
set:
  depends_on: [vault, views]
---

## Motivation

The planner and workers use direct calls from fresh Monty guest programs to coordinate, record results and reconstruct context.

## Interface

Extend the bound context module with the M1 operations in the vault and views specs. Use their retained interfaces and add the matching views path dependency. Keep SQL, policy decisions, claim selection and brief assembly in their owners.

## Added

### new:direct-work-calls
Monty programs MUST be able to use the implemented planner, worker, policy and brief calls with their v0.2 guest signatures. Pass the invocation's authority, actual actor and selected vault on every call. Convert the complete result, including pinned links and attempt evidence. Preserve distinguishable host failures and capture prints. The supplied sentry_planner.py must run unchanged with a concern_id in args.

## Modified

## Removed

## Decisions
