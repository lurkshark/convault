---
audit_rounds: 1
module: vault
phase: applied
run: 20261205T164017-4dd79e638f134c9c269a4a1e
---

## Motivation

Operators need to recover live WAL-backed vaults and upgrade earlier vaults without losing their previous database.

## Interface

Expose consistent SQLite backup and restore to a fresh directory. Publish completed snapshots without overwriting existing files. Preserve vault identity and history, rotate the restored epoch and invalidate live ownership and checkpoint positions. Migrate supported unversioned vaults on open or reinitialization with an independent prior backup, one transactional schema upgrade and an explicit schema version. Refuse unknown future versions.

## Added

### VLT-031
Backing up an open WAL vault and restoring the snapshot MUST preserve committed content, history, attempts and vault ID. Restore into a fresh destination with a new change epoch, invalid checkpoints and revoked, blocked claims. An old import plan is invalid in the restored epoch even when its earlier receipt exists. The source stays usable with its original ownership. A failed backup or restore leaves no usable partial destination.

### VLT-032
Opening or initializing an older supported database MUST preserve an independently readable pre-migration backup before transactional schema changes. Preserve data and identity, complete the upgrade once, support fresh and current vaults, and reject unknown newer versions without mutation.

## Modified

## Removed

## Decisions

- `Vault::backup` takes a destination file path. `Vault::restore` takes a snapshot file and a destination directory that must not already exist, and returns the opened vault.
- Store the schema version in SQLite's `user_version` pragma and report an unknown version with `VaultError::UnsupportedSchemaVersion`. Publish the pre-migration backup as `vault.pre-migration.sqlite3` beside `vault.sqlite3`.

## Notes

- `fireweed verify recover-vault-database --json` passed the evals phase. Nextest ran 88 cases. The 81 existing cases passed and all seven new cases failed as expected. VLT-031 reached the backup and restore stubs independently. VLT-032 found missing prior copies, schema changes when backup publication was obstructed, and acceptance of an unknown newer version.
- Implement backup and restore behind the stubs in `packages/vault/src/internal/recovery.rs`. The open and initialize paths are in `packages/vault/src/internal.rs`, claim transitions are in `packages/vault/src/internal/work.rs`, and import replay authorization is in `packages/vault/src/internal/portability.rs`. All of these files are implementation-writable.
## Provenance

- evals 2026-12-05T16:46:52.501474Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=88 failing=7 passing=81
- audit 2026-12-05T16:49:40.70368Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-05T16:50:09.619265Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=89 failing=8 passing=81
- audit 2026-12-05T16:51:20.511738Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T16:58:23.554218Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=179 failing=0 passing=179

## Audit

No findings; checked VLT-031, VLT-032
