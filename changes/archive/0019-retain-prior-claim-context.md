---
module: context-vault
phase: applied
run: 20261206T021924-1cb55ce49e311447b59b5cac
---

## Motivation

In the interrupted draft run, the replacement worker could follow the prior owner's marker and URL. Its context listed the old attempt but exposed only the replacement's claim-time references. After an intervening Goal or guidance edit, the successor needs the original versions to interpret the recovered draft.

## Interface

Include claim_pins on every returned prior_attempts entry in Task get_context. Use the same task_ref, goal_ref and guidance_revision shape as the pack's current claim_pins. Read the pins recorded for that specific attempt within the pack snapshot. Apply the existing byte budget and omission accounting. The successor can pass those references to get_item and read_guidance from a fresh CLI invocation. Exercise a replacement with different Task, Goal and guidance revisions, and verify the predecessor's exact original bytes and token redaction.

## Added

### CV-022
Each prior attempt returned in a Task context pack MUST identify its own exact post-claim Task, preexisting Goal and guidance revision. A successor can use these references to reconstruct the context under which its predecessor acted after the current Goal and guidance have changed. Prior attempt entries remain token-free and subject to the pack's byte budget.

## Modified

## Removed

## Decisions

## Notes

- `NEXTEST_TEST_THREADS=4 fireweed verify retain-prior-claim-context --json` passed the evals gate with Monty 1.7.0. All 124 existing evals passed. Both CV-022 evals failed at the assertion for `prior_attempts[].claim_pins`, which the baseline omitted.
- The CLI eval passes only the predecessor's pins to a fresh read-only invocation to recover the exact Task, Goal, and guidance bytes. The budget eval uses two closed attempts to check per-attempt pins, the exact byte limit, and omission accounting one byte below that limit.
- The existing `get_context` dispatch reaches `packages/context-vault/src/internal/store/context.rs`. This implementation-writable file owns the snapshot query, attempt entries, and byte accounting.
- The implementation gate passed with `NEXTEST_TEST_THREADS=4 fireweed verify retain-prior-claim-context --json`. All 126 evals passed, including exact byte recovery from a fresh read-only CLI invocation, token redaction, and omission accounting at the byte limit.
## Audit

No findings; checked CV-022
## Provenance

- evals 2026-12-06T02:22:04.603882Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=126 failing=2 passing=124
- audit 2026-12-06T02:22:30.054085Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T02:24:10.022635Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=126 failing=0 passing=126

