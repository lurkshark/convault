---
module: context-vault
---

## Motivation

A worker can finish work after its Goal is paused, lose an external acknowledgement, or discover evidence after another worker takes over.

## Interface

Implement renew_claim, release_claim, complete_task, report_attempt_evidence and explicit revoke_claim on set_state through the checked CLI and direct service. Use the handoff parameter names, independent grants, exact ref validation, and existing atomic mutation/receipt protocol. Append Result to the canonical Task body and preserve result_refs. Compare operative Goal definition to the claim-time version, excluding pause/tags/annotations; report current Goal state and guidance change. Renewal extends from host now without changing Task revision or feed. Release records a bounded reason and ready/blocked disposition. Revoke atomically closes the attempt when explicitly moving a claimed Task to ready, blocked or cancelled. Record append-only owner-attributed evidence and whether it arrived late, including for replaced attempts, without changing Task ownership. Make this history available to the following context pack change. Check wrong actors and tokens, exact expiry, completion replay, paused work, definition edits and revocation separately.

## Added

### new:settle-worker-attempt
Only the current owner and token strictly before expiry MUST be able to renew, release or complete. Explicit revocation closes the attempt atomically. A paused Goal prevents new claims and accepts an already owned result. Completion pins exact evidence, validates the expected Task revision and reports Goal definition and guidance changes without completing the Goal. An attempt owner can append attributed late evidence after replacement without regaining authority. Renewal leaves public revision and semantic feed unchanged.

## Modified

## Removed

## Decisions
