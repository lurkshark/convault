---
module: context-vault
---

## Motivation

A completed Task produces evidence. The planner still needs to decide whether the current Goal has been satisfied under the guidance it actually considered.

## Interface

Implement finish_goal in direct dispatch and checked cv exec using the signature and result record fields in the handoff. Require work, a nonempty explicit evaluation, valid exact supporting refs, current expected Goal revision and guidance revision, active/paused state and all owned Tasks terminal. Append the Completion section, pin the pre-transition Goal ref and considered guidance revision in the terminal Goal, and write one revision, event and receipt. Preserve terminal work keys and permitted annotations, and continue rejecting new Tasks under a terminal Goal. Exercise the separate evaluation through fresh CLI callers, including rejection of unfinished Tasks and stale Goal/guidance, exact historical evidence after edits, and request replay. Use the interrupted scenario's verified draft and late evidence for its final Goal acceptance.

## Added

### new:evaluate-finished-goal
finish_goal MUST reject stale Goal or guidance revisions and unfinished children. The separate explicit evaluation of an active or paused Goal commits its completion note, exact evidence, evaluated pre-transition Goal and guidance revision. The terminal definition and evaluation stay frozen, new Tasks are refused, and matching retries recover the original result.

## Modified

## Removed

## Decisions
