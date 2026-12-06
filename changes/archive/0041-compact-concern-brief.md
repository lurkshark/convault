---
module: context-vault
phase: applied
run: 20261206T154613-124f30917001ab9537562493
---

## Motivation

Section 6 of the scheduled coordination addendum requires useful existing Goal links and check times for bounded reads. The brief can lose a linked Goal when its Markdown body exceeds the Concern context budget. A failed Source read also needs to stay distinguishable from a completed check.

## Interface

Expose an opt-in summary on get_context for a Concern. It carries the current exact Concern ref, title, summary, state, snapshot watermark, host check time and compact current linked Goal refs and states. Reuse the relation rules of the existing Concern context. Summary metadata and links fit the requested byte budget, with an explicit omitted-link count if necessary and BUDGET_EXCEEDED when mandatory metadata cannot fit. The ordinary context response remains available for inspection. The saved brief uses the summary and exposes its check time per Concern. The Sources section uses the most recent successful stream check time, or null when no stream in the page was checked successfully.

## Added

### CV-046
A coordination brief MUST expose bounded, exact Concern–Goal links independently of authored body sizes and distinguish check times from unexamined scope.

## Modified

## Removed

## Decisions
## Audit

No findings; checked CV-046
## Provenance

- evals 2026-12-06T15:47:35.842418Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=220 failing=2 passing=218
- audit 2026-12-06T15:48:08.420587Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T15:49:36.614129Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=220 failing=0 passing=220

