---
eval_fix:
    - RUN-003
module: runtime
phase: audit
run: 20261205T054556-2834d70c745884f9c701eb92
---

## Motivation

The unchanged planner eval failed when Cargo reused a binary built in a removed Fireweed scratch checkout. Read the planner fixture relative to the package working directory of the current test invocation.

## Interface

## Added

## Modified

## Removed

## Decisions
## Provenance

- evals 2026-12-05T05:46:18.183499Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=14 failing=0 passing=14

