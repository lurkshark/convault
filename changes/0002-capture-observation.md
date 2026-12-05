---
module: vault
---

## Motivation

A caller needs to save one Sentry excerpt and read the original capture after its process exits. This is the first retained provider for the CLI and Monty path in ROADMAP.md.

## Interface

Extend the explicitly selected Vault with typed Rust operations corresponding to add_observation, read_item and get_receipt in handoff/contracts/context_api.pyi. Bind actor and mode outside the operation arguments. Return serde-serializable plain records matching the v0.2 envelope in handoff/contracts/record.schema.json, and stable distinguishable failures. Enable foreign keys and a bounded busy timeout on every connection, select WAL on initialization, and use short transactions for mutations. Keep identity and records bound to the same opened database. Support vaults initialized before the record schema was introduced. The runtime will supply validated guest arguments. Keep the database handle, SQL and transactions private.

## Added

### new:immutable-capture
A work or policy caller can add an Observation using add_observation fields. The host MUST assign identity, actor, UTC timestamps, revision and content revision 1, recorded state and a SHA-256 body hash. Independent handles can read the original current or exact revision by ID, preserving content, revisions and freshness. Unknown IDs or revisions produce a distinguishable failure. A read-mode caller cannot add an Observation.

### new:capture-identity
Within a vault the four-part source, version (or body hash if omitted) and selector MUST identify a capture independently of request ID. Identical recaptures return the original record. Distinct selectors, source namespaces or versions can produce different records. A different body under the same explicit version and selector MUST conflict and preserve the original. Validate the complete nonempty source identity before committing.

### new:capture-receipt
Atomically save a receipt scoped to vault, actor and nonempty request ID. Replay MUST return the original result from an independent process. Changing arguments or operation under a successful key returns a request conflict. Hash sorted-key validated JSON with effective defaults, preserving array order. get_receipt returns the operation and original result or no receipt in that namespace. Failed mutations do not reserve the key.

## Modified

## Removed

## Decisions
