---
module: context-vault
---

## Motivation

In the interrupted draft run, the replacement worker could follow the prior owner's marker and URL. Its context listed the old attempt but exposed only the replacement's claim-time references. After an intervening Goal or guidance edit, the successor needs the original versions to interpret the recovered draft.

## Interface

Include claim_pins on every returned prior_attempts entry in Task get_context. Use the same task_ref, goal_ref and guidance_revision shape as the pack's current claim_pins. Read the pins recorded for that specific attempt within the pack snapshot. Apply the existing byte budget and omission accounting. The successor can pass those references to get_item and read_guidance from a fresh CLI invocation. Exercise a replacement with different Task, Goal and guidance revisions, and verify the predecessor's exact original bytes and token redaction.

## Added

### new:prior-claim-pins
Each prior attempt returned in a Task context pack MUST identify its own exact post-claim Task, preexisting Goal and guidance revision. A successor can use these references to reconstruct the context under which its predecessor acted after the current Goal and guidance have changed. Prior attempt entries remain token-free and subject to the pack's byte budget.

## Modified

## Removed

## Decisions
