---
module: app
already_satisfied: [new:planner-processes, new:worker-processes, new:historical-context]
---

## Motivation

The milestone is useful when a third process can explain what happened after independent planners and workers competed for one Sentry investigation.

## Interface

Drive the existing JSON CLI with the exact handoff/examples/sentry_planner.py source, and other direct guest programs for policy, claims, evidence and explicit evaluation. Retain process-level acceptance coverage in app/tests. Supply synthetic tool results from the caller.

## Added

### new:planner-processes
Independent CLI planners MUST converge on one goal and task when racing different request IDs for one business key. Recover a lost successful response using the same actor, reject changed arguments, and show a mismatched definition without changing the saved work. Verify repeated and reopened episodes, shared and split goals and separate capture selectors.

### new:worker-processes
Two eligible CLI workers racing for one task MUST observe exactly one live claim. Return its brief with criteria, guardrails, evidence and attempts. Reject a wrong token. Record a synthetic tool result and complete the task. From a third process show the done task under an active goal with unmet criteria until an explicit evaluation records the outcome.

### new:historical-context
Across CLI invocations a supported Assessment created before any goal MUST be reusable by multiple work records. Resolve its exact basis after editing a supporting record, and verify intervening reads preserve the edit revision and freshness. Demonstrate a clearly labeled unsupported hypothesis, rejection of unexplained empty basis and distinct active competing interpretations. Show the isolated second vault and enforcement of policy permissions.

## Modified

## Removed

## Decisions

## Notes

All three process scenarios ran successfully against the CLI built with the completed runtime adapter at 5354c46. The same driver failed against the earlier 3dd059a CLI on list_items, claim_next_task and create_assessment respectively. Retain the scenarios as app regressions for behavior now supplied by its providers.
