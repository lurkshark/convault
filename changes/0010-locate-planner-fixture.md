---
module: runtime
eval_fix: [RUN-003]
---

## Motivation

The unchanged planner eval failed when Cargo reused a binary built in a removed Fireweed scratch checkout. Read the planner fixture relative to the package working directory of the current test invocation.

## Interface

## Added

## Modified

## Removed

## Decisions
