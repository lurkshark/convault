---
module: vault
---

## Motivation

A caller needs to save one Sentry excerpt and read the original capture after its process exits. This is the first retained provider for the CLI and Monty path in ROADMAP.md.

## Interface

Extend the explicitly selected Vault with typed Rust operations corresponding to add_observation, read_item and get_receipt in handoff/contracts/context_api.pyi. Bind actor and mode outside the operation arguments. Return serde-serializable plain records matching the v0.2 envelope in handoff/contracts/record.schema.json, and stable distinguishable failures. Use one short SQLite transaction per mutation. The runtime will supply validated guest arguments. Keep the database handle, SQL and transactions private.

## Added

### new:immutable-capture
A work or policy caller can add an Observation with the source identity, optional source version, selector, optional capture metadata, title and body specified by add_observation. The host MUST assign identity, actor, UTC timestamps, revision and content revision 1, recorded state and a SHA-256 body hash. The default selector is full. Independent handles to the selected vault can read the original record by ID, including its exact revision. Reads MUST preserve content, revisions and freshness. An unknown ID or revision is distinguishable from a successful read. A read-mode caller cannot add an Observation.

### new:capture-identity
Within a vault the four-part source, version (or body hash if omitted) and selector MUST identify a capture independently of request ID. Identical recaptures return the original record. Distinct selectors, source namespaces or versions can produce different records. A different body under the same explicit version and selector MUST conflict and preserve the original. Validate the complete nonempty source identity before committing.

### new:capture-receipt
The host MUST atomically save a successful add_observation result and a receipt scoped to vault, actor and nonempty request ID. Repeating that ID with the same canonical validated arguments returns the original result, even from a new process. Changing an argument or operation under a successful key returns a request conflict. Hash sorted-key JSON with explicit effective defaults, preserving ordered arrays. get_receipt returns the operation and original result, or no receipt in that namespace. Failed mutations do not reserve the key.

## Modified

## Removed

## Decisions
