---
module: views
phase: applied
run: 20261205T065725-2fd9d9a2f61e1d6db00e4ca5
---

## Motivation

A planner needs to see why a conclusion warrants review while recovering the exact evidence used.

## Interface

Extend get_assessment_context through the existing bounded vault reads.

## Added

### VW-003
Alongside each pinned direct basis record, an Assessment brief MUST identify material content revision differences and relevant lifecycle changes, including retraction and archive. Preserve the original conclusion, historical references, and task eligibility. Reads and unrelated metadata changes do not create review signals.

## Modified

## Removed

## Decisions

- A changed basis entry includes a `review` object with the current `content_revision` and/or `state`, including only values that differ from its pinned record. An unchanged basis entry has no review signal.

## Notes

- `fireweed verify review-direct-basis --json` accepted the fail-first run with no diagnostics. Six evals passed and two VW-003 evals failed. The older pin lacked the current content revision, and the archived, retracted, and superseded records lacked lifecycle signals.
- `packages/views/src/internal.rs` is implementation-writable. Its existing `get_assessment_context` delegate can compare pinned and current records, attach review signals, and pass the resulting brief through the existing budget check.
## Provenance

- evals 2026-12-05T07:00:51.742216Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=8 failing=2 passing=6
- audit 2026-12-05T07:01:11.204272Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T07:02:35.746862Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=22 failing=0 passing=22

## Audit

No findings; checked VW-003
