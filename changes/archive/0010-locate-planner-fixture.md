---
eval_fix:
    - RUN-003
module: runtime
phase: applied
run: 20261205T054556-2834d70c745884f9c701eb92
---

## Motivation

The unchanged planner eval failed when Cargo reused a binary built in a removed Fireweed scratch checkout. Read the planner fixture relative to the package working directory of the current test invocation.

## Interface

## Added

## Modified

## Removed

## Decisions
## Audit

No findings; checked RUN-003
## Provenance

- evals 2026-12-05T05:46:18.183499Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=14 failing=0 passing=14
- audit 2026-12-05T05:46:34.193145Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T05:46:39.868081Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=21 failing=0 passing=21

