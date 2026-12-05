---
eval_fix:
    - APP-002
    - APP-003
    - APP-004
module: app
phase: audit
run: 20261205T054640-7988cbcb9ae5e97008845f45
---

## Motivation

The Sentry process driver could not start from a cached binary that embedded the absolute path of a removed checkout. Locate the driver and supplied guest relative to the package working directory of the current test invocation.

## Interface

## Added

## Modified

## Removed

## Decisions
## Provenance

- evals 2026-12-05T05:46:59.33881Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=7 failing=0 passing=7

