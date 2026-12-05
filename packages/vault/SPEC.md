---
depends_on: []
id_prefix: VLT
name: vault
---

# vault

## Specs

### VLT-001
Initializing a new local vault MUST assign it a host-generated vault ID and
change-log epoch. Opening that directory through an independent handle after
closing the initializer MUST return the same two values. Initializing another
vault MUST give it its own ID and epoch and preserve the first vault's identity.

### VLT-002
Opening MUST select only the supplied directory. If that directory has no
initialized vault, open MUST report a distinguishable missing-vault failure,
leave it uninitialized, and preserve the identity of any existing vault.

### VLT-003
A work or policy caller can add an Observation using add_observation fields. The host MUST assign identity, actor, UTC timestamps, revision and content revision 1, recorded state and a SHA-256 body hash. Independent handles can read the original current or exact revision by ID, preserving content, revisions and freshness. Unknown IDs or revisions produce a distinguishable failure. A read-mode caller cannot add an Observation.

### VLT-004
Within a vault the four-part source, version (or body hash if omitted) and selector MUST identify a capture independently of request ID. Identical recaptures return the original record. Distinct selectors, source namespaces or versions can produce different records. A different body under the same explicit version and selector MUST conflict and preserve the original. Validate the complete nonempty source identity before committing.

### VLT-005
Atomically save a receipt scoped to vault, actor and nonempty request ID. Replay MUST return the original result from an independent process. Changing capture arguments under a successful key returns a request conflict. Hash sorted-key validated capture arguments with effective defaults. get_receipt returns the operation and original result or no receipt in that namespace. Failed mutations do not reserve the key.

## Decisions

- bind-local-vault: Vault IDs and change-log epochs are distinct Rust types with opaque string views
for use across processes. Opening an uninitialized directory returns the typed
`VaultError::MissingVault` variant.

- bind-local-vault: Initializing an already initialized directory returns its existing identity.

- capture-observation: Bind actor and mode through a borrowed `VaultSession`. Exact-revision reads
distinguish a missing item from a missing revision with typed failures.

- capture-observation: Encode the receipt payload hash as SHA-256 over compact UTF-8 JSON with
recursively sorted object keys and effective argument defaults. Look up the
receipt by its scoped request ID and check its operation separately.
