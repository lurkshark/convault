---
module: context-vault
---

## Motivation

In the M2 CLI review, finish_goal with a 180,017-byte terminal body returned an execution-level BUDGET_EXCEEDED after committing the done revision. JSON escaping expanded the result beyond the host callback budget. The retry and get_receipt paths used the same bounded transport and could not return that committed result. Worker transitions need a deliverable receipt to recover interrupted work.

## Interface

For new worker coordination writes (claim, renew, release, revoke, report attempt evidence, complete_task and finish_goal), verify that the full success envelope and the standard get_receipt read envelope fit the existing fixed host callback byte limit before committing staged effects. Use the actual compact serialized representation, including escape expansion, receipt fields and wrappers. Apply this rule consistently through direct and checked dispatch. An oversized envelope yields domain BUDGET_EXCEEDED with no receipt, semantic event, state change or new authority. The caller can retry with adjusted inputs. Preserve historical receipts and replay ordering. The caller's separate final guest result limit continues to govern guest output after a valid commit. Exercise the real CLI path with a legal UTF-8 body and note whose combined compact reply cannot be delivered, and a smaller successful retry and replay. Validate formatting and strict Clippy.

## Added

### new:deliver-worker-receipts
A new worker coordination mutation MUST only commit if its successful response and receipt lookup fit the fixed host callback byte budget. Oversized serialized replies return BUDGET_EXCEEDED before committing any effects. A smaller valid retry can commit and recover its exact result. Previously stored receipts retain their original values.

## Modified

## Removed

## Decisions
