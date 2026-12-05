---
already_satisfied:
    - APP-002
    - APP-003
    - APP-004
module: app
phase: applied
run: 20261205T051456-a3363b08a299047c866245d6
---

## Motivation

The milestone is useful when a third process can explain what happened after independent planners and workers competed for one Sentry investigation.

## Interface

Drive the existing JSON CLI with the exact handoff/examples/sentry_planner.py source, and other direct guest programs for policy, claims, evidence and explicit evaluation. Retain process-level acceptance coverage in app/tests. Supply synthetic tool results from the caller.

## Added

### APP-002
Independent CLI planners MUST converge on one goal and task when racing different request IDs for one business key. Recover a lost successful response using the same actor, reject changed arguments, and show a mismatched definition without changing the saved work. Verify repeated and reopened episodes, shared and split goals and separate capture selectors.

### APP-003
Two eligible CLI workers racing for one task MUST observe exactly one live claim. Return its brief with criteria, guardrails, evidence and attempts. Reject a wrong token. Record a synthetic tool result and complete the task. From a third process show the done task under an active goal with unmet criteria until an explicit evaluation records the outcome.

### APP-004
Across CLI invocations a supported Assessment created before any goal MUST be reusable by multiple work records. Resolve its exact basis after editing a supporting record, and verify intervening reads preserve the edit revision and freshness. Demonstrate a clearly labeled unsupported hypothesis, rejection of unexplained empty basis and distinct active competing interpretations. Show the isolated second vault and enforcement of policy permissions.

## Modified

## Removed

## Decisions

## Notes

All three process scenarios ran successfully against the CLI built with the completed runtime adapter at 5354c46. The same driver failed against the earlier 3dd059a CLI on list_items, claim_next_task and create_assessment respectively. Retain the scenarios as app regressions for behavior now supplied by its providers.
## Provenance

- evals 2026-12-05T05:15:19.392508Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=7 failing=0 passing=7
- audit 2026-12-05T05:15:45.464186Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T05:42:09.81305Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=7 failing=0 passing=7

## Audit

No findings; checked APP-002, APP-003, APP-004
