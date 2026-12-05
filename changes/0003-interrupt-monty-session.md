---
module: context-vault
---

## Motivation

A caller must be able to interrupt a live program, know whether its worker exited, and run a fresh program afterward.

## Interface

Provide a finite invocation deadline and an interruption path that can be exercised on an active checkout. Terminate and discard an interrupted checkout and report whether subprocess exit was confirmed. Keep worker cleanup bounded. Use a fresh checkout for every invocation.

## Added

### new:session-recovery
Invocations MUST start with fresh globals. Interrupting an executing worker MUST return an interruption outcome with its observed exit confirmation. After confirmed cleanup the next session MUST be able to complete a typed callback and have no access to the interrupted session's globals.

## Modified

## Removed

## Decisions
