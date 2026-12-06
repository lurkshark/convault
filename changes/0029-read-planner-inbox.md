---
module: context-vault
---

## Motivation

An agent restarting its planning loop needs a read-only view of unacknowledged material and prior decisions.

## Interface

Ship reserved cv run planner.inbox through the normal checked Monty invocation with a read ceiling, args and child envelopes per handoff/examples/planner_inbox.py. Retrieve the consumer checkpoint, bounded change page, current Concern and full guidance, relevant linked work and prior reviews. Use ordinary APIs and preserve recoverable errors from each read. Restrict get_context extensions to the needed Concern subject and report bounded omissions or an impossible budget. Verify missing grant, current context after a policy revision, unchanged checkpoint, absence of mutation receipts and fresh process restart.

## Added

### new:read-planner-inbox
planner.inbox MUST return a bounded change page from the stored consumer position, current Concern and guidance and relevant review/work context. Running it never acknowledges or mutates progress and cannot exceed read authority.

## Modified

## Removed

## Decisions
