---
module: context-vault
---

## Motivation

Workers sharing a vault need one owner for each eligible Task, including when an expired owner is being replaced.

## Interface

Implement peek_next_task, claim_next_task and get_claim_status through direct dispatch and checked cv exec with the handoff signatures. Use the host clock inside the transaction and provide a host-only deterministic test clock usable by separate CLI workers. Serialize selection, retirement, new attempt, revision, event and receipt. Match capability hints, active Goal, ready/expired Task, not_before, reconciliation holds and all current prerequisites done. Use priority descending, creation order then ID. Validate same-Goal dependencies and reject cycles on create and edit. Preserve the checked-in caller defaults and require a positive bounded lease. Keep read and work independent. Include attempt number, owner, id, opaque unpredictable token, absolute expiry and claim-time refs in the claim. Status returns current Goal state, time and historical ownership without leaking tokens. Freeze claimed definitions including dependencies while allowing tags and related_to. Use synchronized independent CLI processes at a barrier to exercise contention, expiry/replacement and dependency gating. Check original exact bytes after edits using ordinary history reads.

## Added

### new:claim-eligible-work
Concurrent CLI claimers MUST produce one current owner of an eligible Task. Peek and claim use the same eligibility and deterministic order. Same-Goal prerequisites must form a DAG and all be done. A claim pins the post-claim Task, preexisting Goal and guidance revision and freezes the Task definition. At exact expiry a successor may replace the attempt. Status distinguishes historical ownership from live authority. Receipt replay returns the original claim or empty poll. Public item history and status exclude tokens.

## Modified

## Removed

## Decisions
