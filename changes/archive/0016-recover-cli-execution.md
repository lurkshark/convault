---
module: app
phase: applied
run: 20261205T073119-260ae4e39afbdd40709789a3
---

## Motivation

A new CLI process must be able to reconcile an uncertain reply and resume a planner from its explicit checkpoint.

## Interface

Extend the exec envelope per handoff/docs/02-architecture-and-api.md. Exercise the real CLI, Monty and independent SQLite connections. Keep the milestone 1 Sentry planner and worker scenario as a regression.

## Added

### APP-005
Every exec envelope MUST include commit_status (none, committed, partial) and compact receipts containing operation, request_id and committed status. When a second ordinary call fails or result serialization or timeout fails after a write, report the earlier commit and permit receipt recovery by a fresh process.

### APP-006
Across CLI processes a discarded completion reply MUST replay its original result and changed arguments conflict. Run the supplied completion batch with a stale token, observe unchanged evidence, feed, owner and missing receipt, then complete it successfully. Page filtered changes through identical commit timestamps and an empty matching page while new events arrive. An interrupted planner resumes from its explicitly acknowledged cursor while reads leave the feed quiet. Preserve the explicit evaluation with the external episode still open.

## Modified

## Removed

## Decisions

Report replay identity on each receipt using the boolean replayed field. The caller can inspect that field after losing an earlier response while the historical result stays identical.

## Notes

All three new process evals failed on the missing commit_status field. Each had already reached a successful or failed real Monty execution through the CLI.
## Provenance

- evals 2026-12-05T07:32:31.373708Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=10 failing=3 passing=7
- audit 2026-12-05T07:32:41.960344Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T07:33:32.576355Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=10 failing=0 passing=10

## Audit

No findings; checked APP-005, APP-006
