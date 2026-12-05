---
audit_rounds: 1
module: vault
phase: applied
run: 20261205T032152-66c3257a480501d1fd1d220f
---

## Motivation

A caller needs to save one Sentry excerpt and read the original capture after its process exits. This is the first retained provider for the CLI and Monty path in ROADMAP.md.

## Interface

Extend the explicitly selected Vault with typed Rust operations corresponding to add_observation, read_item and get_receipt in handoff/contracts/context_api.pyi. Bind actor and mode outside the operation arguments. Return serde-serializable plain records matching the v0.2 envelope in handoff/contracts/record.schema.json, and stable distinguishable failures. Enable foreign keys and a bounded busy timeout on every connection, select WAL on initialization, and use short transactions for mutations. Keep identity and records bound to the same opened database. Support vaults initialized before the record schema was introduced. The runtime will supply validated guest arguments. Keep the database handle, SQL and transactions private.

## Added

### VLT-003
A work or policy caller can add an Observation using add_observation fields. The host MUST assign identity, actor, UTC timestamps, revision and content revision 1, recorded state and a SHA-256 body hash. Independent handles can read the original current or exact revision by ID, preserving content, revisions and freshness. Unknown IDs or revisions produce a distinguishable failure. A read-mode caller cannot add an Observation.

### VLT-004
Within a vault the four-part source, version (or body hash if omitted) and selector MUST identify a capture independently of request ID. Identical recaptures return the original record. Distinct selectors, source namespaces or versions can produce different records. A different body under the same explicit version and selector MUST conflict and preserve the original. Validate the complete nonempty source identity before committing.

### VLT-005
Atomically save a receipt scoped to vault, actor and nonempty request ID. Replay MUST return the original result from an independent process. Changing capture arguments under a successful key returns a request conflict. Hash sorted-key validated capture arguments with effective defaults. get_receipt returns the operation and original result or no receipt in that namespace. Failed mutations do not reserve the key.

## Modified

## Removed

## Decisions

- Bind actor and mode through a borrowed `VaultSession`. Exact-revision reads
  distinguish a missing item from a missing revision with typed failures.
- Encode the receipt payload hash as SHA-256 over compact UTF-8 JSON with
  recursively sorted object keys and effective argument defaults. Look up the
  receipt by its scoped request ID and check its operation separately.

## Notes

- `cargo test --offline -p vault` compiled and ran 13 evals. The three existing
  evals passed and all ten capture evals failed against the temporary storage
  stub. VLT-003 failed on capture and capability checks, VLT-004 failed on
  capture and source validation, and VLT-005 failed on capture in the
  independent writer, request validation, and concurrent arbitration.
- `fireweed verify capture-observation` passed the evals phase with a
  nonblocking eval-to-disposable line-ratio warning. The workspace boundary
  hook also passed.
- The legacy fixture was generated through the previous public
  `Vault::initialize` and contains its original identity and epoch.
- The audit identified two checks that require a second operation and an
  array-valued input. The plan-work-from-evidence provider now explicitly
  tests reuse across operations and reordered acceptance criteria. The
  Observation provider retains its process replay, effective-default,
  scoped-key, canonical digest and changed-argument evals.
- Replace the VLT-003 through VLT-005 stubs in
  `packages/vault/src/internal/observation.rs`. The existing disposable
  `packages/vault/src/internal.rs` is the implementation point for connection
  ownership and schema setup on initialize or open.
## Audit

No findings; checked VLT-003, VLT-004, VLT-005
## Provenance

- evals 2026-12-05T03:28:19.299405Z agent=codex fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=13 failing=10 passing=3
- audit 2026-12-05T03:33:04.655806Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-05T03:34:16.955769Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=13 failing=10 passing=3
- audit 2026-12-05T03:35:08.565919Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T03:38:27.934031Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=13 failing=0 passing=13

