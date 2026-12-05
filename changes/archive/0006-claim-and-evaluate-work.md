---
audit_rounds: 1
module: vault
phase: applied
run: 20261205T043037-3adb58ece8990231593290c9
set:
    interface:
        - src/lib.rs
        - src/records.rs
        - src/planning.rs
        - src/work.rs
---

## Motivation

Two workers see one investigation. A later process needs to know who claimed it, what its evidence supports, and whether the goal's acceptance criteria were met.

## Interface

Extend the typed vault API with claim_next_task, peek_next_task, complete_task and finish_goal from the guest contract. Provide scoped reads of work, attempts and linked record versions so views can assemble briefs. Keep transaction handles private. Use host time for eligibility and expiry. Accept typed Rust requests and return typed claim, attempt, task and goal results. Preserve freeform JSON only inside the contract's open-ended result and external-reference fields. Reuse planner record types. The host validates guest dictionary conversion.

Expose the contract's revision-checked set_goal_state operation for active and paused goals, with reason and request ID. This gives planners a way to stop claims for a ready task and resume them later.

## Added

### VLT-012
A claim MUST select a ready task with an active owning goal, satisfied done predecessors, due not_before, and required capabilities contained in the worker's capabilities. Rank eligible tasks by priority with deterministic tie breaking. One short write transaction commits claimed state, actor, opaque token, attempt, bounded expiry, history, event and replay receipt. Independent claimants cannot both acquire the same live task. Return task, attempt and token, or None when idle.

### VLT-013
Only the current worker presenting its live token MUST be able to complete the claimed task. Atomically save the result summary, validated Observation and pinned Assessment references, external artifact references and attempt outcome, advance the task to done and close the claim. Rejections preserve the attempt and task. Task success preserves the owning goal's state, the linked Trigger's open episode and its recorded triage decision.

### VLT-014
finish_goal MUST require a matching revision, explicit achieved or abandoned decision, nonempty evaluation against the criteria and valid local evidence references. Reject terminal evaluation while tasks remain open. Preserve observation and exact informed_by links, keep the recorded evaluation available to fresh readers, and leave the Trigger disposition alone. All worker and goal writes follow vault actor-scoped replay and mode checks.

## Modified

## Removed

## Decisions

Use the host-supplied clock for eligibility, not_before, token expiry and completion. Read it after acquiring the writer lock when mutating work. The normal entry points use SystemTime::now. The expiry eval advances the same clock to the exact lease boundary across reopened vaults.

The typed Rust reads read_task_execution and read_goal_resolution expose lifecycle data alongside the planner definition at the same item revision. The guest adapter can assemble the v0.2 task payload (claim_summary and result) and goal payload (resolution) from these reads using the revision of the returned record, including when replaying a receipt.

## Notes

All eight new claim_and_evaluate_work cases failed against the worker stubs. The cases cover eligibility and rank, concurrent claims and replay, lease bounds, unclaimed completion, atomic completion, lease replacement, and explicit achieved and abandoned goal evaluations.
## Audit

No findings; checked VLT-012, VLT-013, VLT-014
## Provenance

- evals 2026-12-05T04:44:35.314865Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=33 failing=8 passing=25
- audit 2026-12-05T04:46:37.611761Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-05T04:47:24.403706Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=34 failing=9 passing=25
- audit 2026-12-05T04:48:10.735941Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T04:54:15.66562Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=48 failing=0 passing=48

