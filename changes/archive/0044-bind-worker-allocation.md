---
module: context-vault
phase: applied
run: 20261206T190441-85995fd08eecad84f6376ea8
---

## Motivation

The coordination addendum assigns Task retry limits and allocation scope to
the runner. An eligible Task can change after the runner reads its attempt
count. A poll that selects from the queue at claim time can take a different
Task or create another attempt after the checked revision has changed.

## Interface

`claim_next_task` and the latest `worker.next` accept an optional exact local
Task `task_ref`. The Task must meet ordinary eligibility and any supplied
Goal scope. A stale, missing or ineligible selection returns a successful
empty poll without changing work or falling through to another Task. Reject
malformed and foreign refs with `VALIDATION_ERROR`. A matching retry replays
the original outcome. Changing a valid selector on the same request yields
`IDEMPOTENCY_CONFLICT`. Existing unscoped receipts and `worker.next` revision 1
remain usable. The scheduled recipe journals and submits the exact Task it
checked against the allocation budget.

## Added

### CV-048
Callers MUST be able to restrict a new claim to one eligible current Task revision atomically. An unavailable selection returns an empty poll. Invalid selectors fail validation. Poll receipts bind the selector and preserve earlier unscoped outcomes.

### CV-049
The latest `worker.next` MUST support the exact Task selector and preserve the live ownership and context checks. Revision 1 remains runnable with its original unscoped interface. The scheduled recipe MUST constrain new polls to the Task revision checked for the allocation.

## Modified

## Removed

## Decisions
## Audit

No findings; checked CV-048, CV-049
## Provenance

- evals 2026-12-06T19:06:33.247875Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=223 failing=3 passing=220
- audit 2026-12-06T19:06:49.707539Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T19:08:46.136702Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=223 failing=0 passing=223

