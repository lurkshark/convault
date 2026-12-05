---
module: vault
set:
  interface: [src/lib.rs, src/records.rs, src/planning.rs, src/work.rs]
---

## Motivation

Two workers see one investigation. A later process needs to know who claimed it, what its evidence supports, and whether the goal's acceptance criteria were met.

## Interface

Extend the typed vault API with claim_next_task, peek_next_task, complete_task and finish_goal from the guest contract. Provide scoped reads of work, attempts and linked record versions so views can assemble briefs. Keep transaction handles private. Use host time for eligibility and expiry. Accept typed Rust requests and return typed claim, attempt, task and goal results. Preserve freeform JSON only inside the contract's open-ended result and external-reference fields. Reuse planner record types. The host validates guest dictionary conversion.

## Added

### new:eligible-claim
A claim MUST select a ready task with an active owning goal, satisfied done predecessors, due not_before, and required capabilities contained in the worker's capabilities. Rank eligible tasks by priority with deterministic tie breaking. One short write transaction commits claimed state, actor, opaque token, attempt, bounded expiry, history, event and replay receipt. Independent claimants cannot both acquire the same live task. Return task, attempt and token, or None when idle.

### new:evidenced-completion
Only the current worker presenting its live token MUST be able to complete the claimed task. Atomically save the result summary, validated Observation and pinned Assessment references, external artifact references and attempt outcome, advance the task to done and close the claim. Rejections preserve the attempt and task. Task success preserves the owning goal's state, the linked Trigger's open episode and its recorded triage decision.

### new:goal-evaluation
finish_goal MUST require a matching revision, explicit achieved or abandoned decision, nonempty evaluation against the criteria and valid local evidence references. Reject terminal evaluation while tasks remain open. Preserve observation and exact informed_by links, keep the recorded evaluation available to fresh readers, and leave the Trigger disposition alone. All worker and goal writes follow vault actor-scoped replay and mode checks.

## Modified

## Removed

## Decisions
