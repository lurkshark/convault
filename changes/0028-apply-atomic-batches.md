---
module: context-vault
---

## Motivation

A planner needs one commit for work, its review and the checkpoint. A worker needs its result capture and completion to succeed together.

## Interface

Expose apply_batch through checked ctx and direct dispatch following handoff/contracts/batch.schema.json and chapter 03. Validate 1–50 commands and at most 512 KiB, distinct aliases and the exact allowlist. Resolve typed backward result markers at declared ID/ref and dependent revision positions only. Preserve literal body text and opaque scope data. Validate each child against the transaction's staged state, requiring its normal grants, revision and ownership checks. Return ordered child values and the full affected sequence range with one recoverable outer receipt. Enforce the required child grants on replay and receipt lookup, including mixed work/policy batches, without changing existing standalone receipt behavior. No child request IDs. Reuse existing store mutations and migration rules. Exercise the completion fixture with a failing completion after staging evidence, then a valid retry and a lost reply. Verify state, history, feed and receipts after rollback through independent callers. Exercise planner work+review+checkpoint coupling, non-batch partial success and policy denial.

## Added

### new:apply-atomic-batches
apply_batch MUST atomically commit its allowed commands and one outer receipt or roll back every child and sequence. Typed markers can reference only earlier named results. Authorization and domain checks apply to each child. Matching retries recover the entire ordered outcome.

## Modified

## Removed

## Decisions
