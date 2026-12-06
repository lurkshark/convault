---
module: context-vault
phase: applied
run: 20261206T155729-b611434766914e1b1dbd8144
---

## Motivation

An operator needs to progress work from intake to a reviewed outcome during
one bounded invocation and resume unfinished work on a later tick. Sections
2 through 5 and 8 of the scheduled coordination addendum assign this
workflow to an external runner.

## Interface

Ship a portable coordinator prompt and worker instructions with a sample
runner configuration. The external runner owns per-vault planning
exclusion, worker allocations and recovery. It uses ordinary CLI grants
and the existing Source, brief, feed, review, claim and receipt contracts.

A standalone fixture invocation accepts the built cv executable and the
sample configuration. It uses a scratch vault, a controlled clock and
scripted agent decisions and provider outcomes, and emits a JSON run report.
It demonstrates an initial Task and evidence-driven Goal completion in one
cycle, continuation across ticks, and recovery after losing a claim reply.
The report identifies coverage, Goal and Task outcomes, omissions,
continuations and unresolved effects. Worker tokens and opaque continuation
values stay private. The demonstration exercises the actual CLI and does
not require a scheduler, model or external provider.

## Added

### CV-047
The external coordination recipe MUST demonstrate bounded intake, planning, dispatch and evidence-based follow-up in one cycle, then resume unfinished scope and unknown mutations from runner state with the original request identity. Its report MUST distinguish observed outcomes, omissions, current waits and unresolved recovery.

## Modified

## Removed

## Decisions
## Audit

No findings; checked CV-047
## Provenance

- evals 2026-12-06T16:01:01.765555Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=221 failing=1 passing=220
- audit 2026-12-06T16:01:35.694682Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T16:09:21.960385Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=221 failing=0 passing=221

