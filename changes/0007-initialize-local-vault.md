---
module: context-vault
---

## Motivation

A local agent must be able to initialize a vault and reopen the same database from another process before it stores evidence.

## Interface

Provide cv init --vault DIR and cv info --vault DIR as administrative commands and a shared Rust store entry point. Report schema version, vault identity, instance epoch, linked SQLite version and verified connection settings in structured output. Use the bundled SQLite build and transactional numbered migrations. Opening for operations requires an initialized vault. Never adopt unrelated databases. M4 owns administrative backup and restore.

## Added

### new:local-vault
Independent processes initializing and reopening a local vault MUST observe the same durable identity, epoch and supported schema version. Another vault receives distinct identities. Initialization and supported schema upgrades are atomic, preserve existing data on reopen and refuse an unknown or newer schema. Every real store connection MUST use and verify WAL, FULL synchronization, enabled foreign keys and a positive bounded busy timeout on linked SQLite containing the documented WAL-reset fix. A lock that outlasts the bound yields a distinguishable busy failure.

## Modified

## Removed

## Decisions
