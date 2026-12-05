---
module: context-vault
phase: applied
run: 20261205T224130-1a4c6e483aa68291e148c200
---

## Motivation

A local agent must be able to initialize a vault and reopen the same database from another process before it stores evidence.

## Interface

Provide cv init --vault DIR and cv info --vault DIR as administrative commands and a shared Rust store entry point. Report schema version, vault identity, instance epoch, linked SQLite version and verified connection settings in structured output. Use the bundled SQLite build and transactional numbered migrations. Opening for operations requires an initialized vault. Never adopt unrelated databases. M4 owns administrative backup and restore.

## Added

### CV-007
Independent processes initializing and reopening a local vault MUST observe the same durable identity, epoch and supported schema version. Another vault receives distinct identities. Initialization and supported schema upgrades are atomic, preserve existing data on reopen and refuse an unknown or newer schema. Every real store connection MUST use and verify WAL, FULL synchronization, enabled foreign keys and a positive bounded busy timeout on linked SQLite containing the documented WAL-reset fix. A lock that outlasts the bound yields a distinguishable busy failure.

## Modified

## Removed

## Decisions

`VaultStore::initialize` creates a vault or reopens an existing one. `VaultStore::open` and `cv info` require an initialized vault, and both initialization and open apply pending supported migrations.

`VaultStore::info` returns typed identity, schema version, linked SQLite version, and the effective settings read from its connection. Both CLI commands report the same fields as a JSON object with settings under `connection`, and lock timeouts return `VaultErrorKind::Busy` in Rust or a nonzero exit with `error.code` set to `BUSY` in the CLI's JSON diagnostic on stderr. The per-connection busy timeout is positive and at most 5,000 ms.

The database is `vault.sqlite3`, marked with SQLite application ID `0x43564c54` (`CVLT`), and `user_version` records its schema version. Version 1 stores `vault_id` and `instance_epoch` in `vault_metadata` at singleton key `1`; current version 2 enforces the singleton constraint and preserves those values when upgrading.

## Notes

- `fireweed verify initialize-local-vault` passed the fail-first gate. `cargo nextest run --offline -p context-vault --no-fail-fast -E 'kind(test)'` ran 45 evals with Monty 1.7.0. All 38 CV-001 through CV-006 evals passed, and all seven CV-007 evals failed. The concurrent initialization and successful upgrade cases reached the existing CLI usage error. The other five reached the disposable Rust stub during setup, rejection classification, or recovery.
- The evals exercise fresh and repeated initialization across processes, Rust and CLI reopen, persisted WAL and data, version 1 upgrade and rollback, unrelated and unsupported databases, and bounded lock contention. A standalone SQLite check confirmed the exclusive WAL fixture blocks a separate schema read until its busy timeout and allows reads again after release. FULL synchronization and foreign-key settings are checked through the public effective-settings report.
- Replace the store stub in `packages/context-vault/src/internal/store.rs` with connection setup and verification, identity and migration logic, and typed error mapping. Add administrative command dispatch and structured reporting in the implementation-writable `packages/context-vault/src/internal/probe.rs` reached by the retained CLI entry point.
- Implementation verification passed with `fireweed verify initialize-local-vault` and all 45 evals passing. The CLI reported bundled SQLite 3.54.1 and a 1,000 ms busy timeout.
- A stress run exposed an immediate SQLite busy response during concurrent WAL transitions. With a retry bounded by the busy timeout, 720 concurrent CLI calls across fresh and version 1 vaults passed. The same check confirmed that upgrading preserves foreign-key references to the metadata row and that initialization refuses a preexisting empty database file.

## Audit

No findings; checked CV-007
## Provenance

- evals 2026-12-05T22:48:00.99343Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=45 failing=7 passing=38
- audit 2026-12-05T22:48:23.916419Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T22:53:45.703449Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=45 failing=0 passing=45

