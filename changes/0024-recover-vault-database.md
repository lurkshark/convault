---
module: vault
---

## Motivation

Operators need to recover live WAL-backed vaults and upgrade earlier vaults without losing their previous database.

## Interface

Expose consistent SQLite backup and restore to a fresh directory. Publish completed snapshots without overwriting existing files. Preserve vault identity and history, rotate the restored epoch and invalidate live ownership and checkpoint positions. Migrate supported unversioned vaults on open or reinitialization with an independent prior backup, one transactional schema upgrade and an explicit schema version. Refuse unknown future versions.

## Added

### new:restore-backup
Backing up an open WAL vault and restoring the snapshot MUST preserve committed content, history, attempts and vault ID. Restore into a fresh destination with a new change epoch, invalid checkpoints and revoked, blocked claims. An old import plan is invalid in the restored epoch even when its earlier receipt exists. The source stays usable with its original ownership. A failed backup or restore leaves no usable partial destination.

### new:migrate-database
Opening or initializing an older supported database MUST preserve an independently readable pre-migration backup before transactional schema changes. Preserve data and identity, complete the upgrade once, support fresh and current vaults, and reject unknown newer versions without mutation.

## Modified

## Removed

## Decisions
