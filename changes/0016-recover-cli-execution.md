---
module: app
---

## Motivation

A new CLI process must be able to reconcile an uncertain reply and resume a planner from its explicit checkpoint.

## Interface

Extend the exec envelope per handoff/docs/02-architecture-and-api.md. Exercise the real CLI, Monty and independent SQLite connections. Keep the milestone 1 Sentry planner and worker scenario as a regression.

## Added

### new:report-commits
Every exec envelope MUST include commit_status (none, committed, partial) and compact receipts containing operation, request_id and committed status. When a second ordinary call fails or result serialization or timeout fails after a write, report the earlier commit and permit receipt recovery by a fresh process.

### new:reconcile-continuation
Across CLI processes a discarded completion reply MUST replay its original result and changed arguments conflict. Run the supplied completion batch with a stale token, observe unchanged evidence, feed, owner and missing receipt, then complete it successfully. Page filtered changes through identical commit timestamps and an empty matching page while new events arrive. An interrupted planner resumes from its explicitly acknowledged cursor while reads leave the feed quiet. Preserve the explicit evaluation with the external episode still open.

## Modified

## Removed

## Decisions
