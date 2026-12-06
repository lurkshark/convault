---
module: context-vault
phase: applied
run: 20261206T021013-6aaadf58736143f00e1e9882
---

## Motivation

A completed Task produces evidence. The planner still needs to decide whether the current Goal has been satisfied under the guidance it actually considered.

## Interface

Implement finish_goal in direct dispatch and checked cv exec using the signature and result record fields in the handoff. Require work, a nonempty explicit evaluation, valid exact supporting refs, current expected Goal revision and guidance revision, active/paused state and all owned Tasks terminal. Append the Completion section, pin the pre-transition Goal ref and considered guidance revision in the terminal Goal, and write one revision, event and receipt. Preserve terminal work keys and permitted annotations, and continue rejecting new Tasks under a terminal Goal. Exercise the separate evaluation through fresh CLI callers, including rejection of unfinished Tasks and stale Goal/guidance, exact historical evidence after edits, and request replay. Use the interrupted scenario's verified draft and late evidence for its final Goal acceptance.

## Added

### CV-021
finish_goal MUST reject stale Goal or guidance revisions and unfinished children. The separate explicit evaluation of an active or paused Goal commits its completion note, exact evidence, evaluated pre-transition Goal and guidance revision. The terminal definition and evaluation stay frozen, new Tasks are refused, and matching retries recover the original result.

## Modified

## Removed

## Decisions

- `finish_goal` reports `REVISION_CONFLICT` with `details.current_ref` for a stale Goal revision or `details.current_revision` for stale guidance. An ineligible Goal state or unfinished owned Tasks returns `VALIDATION_ERROR`.

## Notes

- `NEXTEST_TEST_THREADS=4 fireweed verify evaluate-finished-goal --json` passed the evals gate with Monty 1.7.0. The baseline passed all 121 existing evals and failed the three new CV-021 evals. Direct dispatch returned `VALIDATION_ERROR` for the unknown operation, and checked `cv exec` returned `TYPING_ERROR` for the missing `ctx.finish_goal` attribute.
- The draft recovery eval shares its simulated provider scenario with the new Goal acceptance eval. The planner uses the verified draft URL in its evaluation and pins the completed Task and the original revision of the late Observation.
- The retained Rust and CLI entry points already dispatch named operations. Implement registration, grants and argument validation in `src/internal/dispatch.rs`, `src/internal/execute.rs` and `src/internal/execute/arguments.rs`. Implement receipt identity and transactional completion in `src/internal/store/capture.rs` and `src/internal/store/records.rs`. These paths are implementation-writable.
- The implementation gate passed all 124 evals with Monty 1.7.0 and `NEXTEST_TEST_THREADS=4`, including all three CV-021 cases.
## Audit

No findings; checked CV-021
## Provenance

- evals 2026-12-06T02:15:27.296562Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=124 failing=3 passing=121
- audit 2026-12-06T02:15:50.528787Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T02:19:12.541717Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=124 failing=0 passing=124

