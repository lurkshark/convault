---
module: context-vault
phase: applied
run: 20261206T102457-b8c10dce5c181a23dc942379
---

## Motivation

Section 6 of the scheduled coordination addendum requires a coordinator to see waiting work and prior attempts even when the first page of Task details is incomplete.

## Interface

get_context accepts a Goal ID and returns the full Goal and guidance, exact subject_ref, snapshot_seq and checked_at, task_totals and bounded tasks, omissions and budget_bytes. Totals contain total, ready, claimed, blocked, done, cancelled, unfinished, live_claims and expired_claims across all owned Tasks in the same snapshot. Claims expire at the existing lease boundary. Task summaries include exact refs, state, prerequisites still unmet, not_before, required capabilities, recovery hold, current claim summary, attempt count and latest attempt, exact result refs and blocker context. Claim and attempt summaries exclude tokens. Prefer blocked and claimed work, then recent updates. Bound details by count and bytes and expose the omitted count. Use list_items scoped to the Goal and get_context for an individual Task to inspect omitted details. Return BUDGET_EXCEEDED when mandatory content cannot fit.

Expose blocker details in Task context too. For a currently blocked Task, use the note attached to the transition into its current blocking interval, including release or revoke notes, with exact transition ref and author. Persist a supplied nonblank set_state note with an actual transition into blocked without changing its existing receipt or feed shape. When a Task was created blocked or no applicable note exists, return a labeled bounded Task-body excerpt for review and flag explanation_unknown. Never reuse a note from a previous blocking interval. For unblocked Tasks blocker is null.

## Added

### CV-044
Goal context MUST report snapshot-coherent, exact all-Task totals and bounded, token-free Task details with usable omissions. Goal and Task context MUST expose applicable authored blocking evidence with provenance and identify unknown explanations.

## Modified

## Removed

## Decisions
## Audit

No findings; checked CV-044
## Provenance

- evals 2026-12-06T10:26:24.151Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=215 failing=2 passing=213
- audit 2026-12-06T10:26:55.303751Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T10:29:22.314877Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=215 failing=0 passing=215

