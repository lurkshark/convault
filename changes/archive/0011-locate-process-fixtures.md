---
eval_fix:
    - APP-002
    - APP-003
    - APP-004
module: app
phase: applied
run: 20261205T054640-7988cbcb9ae5e97008845f45
---

## Motivation

The Sentry process driver could not start from a cached binary that embedded the absolute path of a removed checkout. Locate the driver and supplied guest relative to the package working directory of the current test invocation.

## Interface

## Added

## Modified

## Removed

## Decisions
## Audit

No findings; checked APP-002, APP-003, APP-004
## Provenance

- evals 2026-12-05T05:46:59.33881Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=7 failing=0 passing=7
- audit 2026-12-05T05:47:11.567927Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T05:47:15.627496Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=7 failing=0 passing=7

