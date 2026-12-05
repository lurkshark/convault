---
module: app
eval_fix: [APP-002, APP-003, APP-004]
---

## Motivation

The Sentry process driver could not start from a cached binary that embedded the absolute path of a removed checkout. Locate the driver and supplied guest relative to the package working directory of the current test invocation.

## Interface

## Added

## Modified

## Removed

## Decisions
