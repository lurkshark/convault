---
module: app
set:
    depends_on: [interchange, runtime, vault]
---

## Motivation

An operator needs to move and recover work from an installed CLI and resume the original worker workflow.

## Interface

Add export DIRECTORY, import-plan DIRECTORY --output FILE, import-apply --plan FILE, backup FILE and restore from a backup to a fresh vault directory. Document actor/mode and explicit policy adoption. Provide a repeatable source installation that pins the host and worker and exercises the M1 Sentry suite outside the development checkout. Identify supported operating system and architecture from actual runs.

## Added

### new:portable-cli
Independent CLI processes MUST round-trip historical content, reject stale plans and changed inputs, keep unrelated live claims and epoch on same-vault apply, reconcile formerly claimed work on new-vault apply and enforce policy adoption. Verify imported code executes only on explicit invocation. Backup, restore and migration must expose fresh identity/ownership outcomes to subsequent CLI processes.

### new:installed-worker
A cleanly installed CLI MUST discover the pinned real Monty worker outside the development checkout and run the original M1 work loop through normal CLI entry points on each claimed supported system.

## Modified

## Removed

## Decisions
