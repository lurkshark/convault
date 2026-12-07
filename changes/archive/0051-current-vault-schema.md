---
already_satisfied:
    - CV-014
    - CV-038
bases:
    CV-007: bdbb9f9a
    CV-014: cc4b757d
    CV-038: b33e5daa
    CV-039: 2a863932
module: convault
phase: applied
run: 20261207T090107-d5df9bfb2d71f1ef9e56709b
---

## Motivation

Convault has no active users with databases from older schema versions.
Initializing directly from the current schema eliminates conversion paths
and makes the accepted on-disk format explicit.

## Interface

Initialization creates the current SQLite schema directly. Opening,
initializing over an existing vault, and restoring a snapshot require the
current schema version. An unsupported version returns UNSUPPORTED_SCHEMA
without rewriting the database or publishing a restored vault.

## Added

## Modified

### CV-007
Independent initializers and reopeners MUST share the durable identity, epoch and current schema version. Separate vaults have distinct identities. Initialization is atomic and reopen preserves data. Reject every other schema version with UNSUPPORTED_SCHEMA before rewriting the database. Each store connection verifies WAL, FULL synchronization, enabled foreign keys and a positive bounded busy timeout on linked SQLite containing the documented WAL-reset fix. Report a distinguishable busy failure when the lock outlasts the timeout.

### CV-014
Each successful mutation MUST persist its operation name and a fixed-size SHA-256 digest of the canonical operation and arguments as its replay identity. Matching retries after an edit return the original result. A changed semantic argument or operation under the same key returns IDEMPOTENCY_CONFLICT.

### CV-038
Backup MUST preserve committed WAL state in a new validated SQLite artifact.

### CV-039
Quiesced restore MUST publish a new instance epoch for the same vault identity, retain historical state and receipts, invalidate old ownership and feed cursors, and pause every unfinished Goal and block every unfinished Task with inspectable recovery metadata. Reject backup artifacts outside the current schema with UNSUPPORTED_SCHEMA before publishing a restored vault.

## Removed

## Decisions

- The vault database is `vault.sqlite3` with SQLite application ID `0x43564c54` (`CVLT`) and the current schema version in `user_version`.
- `VaultStore::initialize` creates a vault or reopens an existing one. `VaultStore::open` and `cv info` require an initialized vault.
- `cv exec --worker /absolute/path` takes precedence over `MONTY_BINARY`.
- Backup and restore reserve new output paths without replacing existing artifacts.

## Removed decisions

- initialize-local-vault: `VaultStore::initialize` creates a vault or reopens an existing one. `VaultStore::open` and `cv info` require an initialized vault, and both initialization and open apply pending supported migrations.

- replay-durable-capture: `cv exec --worker /absolute/path` takes precedence over `MONTY_BINARY`. The initial capture migration is schema version 3.

- version-vault-records: The numbered migration for versioned records is schema 4.

- converge-vault-identities: When earlier writes produced duplicate identities, future creates and work lookups resolve to the earliest committed item. Earlier IDs, revisions, and receipts stay recoverable.

- converge-vault-identities: Upgrading to schema 5 appends one association event for each validated original Source reference, preserving the original event sequence numbers and receipt values.

- restore-and-reconcile-vaults: Reserve new output paths without replacing existing artifacts. A migration snapshot is named `vault.pre-migration-v<schema>.sqlite3` with a numeric suffix when preserving earlier artifacts.

- formalize-interface-guarantees: The vault database is `vault.sqlite3` with SQLite application ID `0x43564c54` (`CVLT`) and the schema version in `user_version`. Schema version 1 stored `vault_id` and `instance_epoch` in `vault_metadata` at singleton key `1`. The v1-to-v2 migration enforced the singleton constraint and preserved both values.
## Audit

No findings; checked CV-007, CV-014, CV-038, CV-039
## Provenance

- evals 2026-12-07T09:03:43.563438Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=216 failing=2 passing=213
- audit 2026-12-07T09:04:07.126549Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-07T09:05:34.9351Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=216 failing=0 passing=215
