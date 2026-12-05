---
depends_on: []
id_prefix: VLT
interface:
    - src/lib.rs
    - src/records.rs
    - src/planning.rs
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

### VLT-006
Ingest MUST atomically capture an immutable Observation and create or reuse the Trigger identified by the four-part source and episode key. New evidence is linked once, while a reopened episode can reuse the capture under a distinct Trigger. Capture conflicts roll the whole operation back. Return trigger and observation.

### VLT-007
Only policy mode MUST be able to create or revise concerns and guardrails. Both have active state, instruction, scope and host-owned metadata. Reject generic edits that bypass policy, rewrite Observation content or forge host fields. Work can use the policies in its records.

### VLT-008
An Assessment MUST be creatable before any goal with a conclusion, explanation, uncertainty, scope and canonical based_on links to exact existing local revisions. Empty basis requires a nonblank basis_note. Competing active hypotheses with different IDs can coexist. Preserve each historical record version from its creation. An optimistic edit validates its expected revision and advances authored freshness and revisions. Historical reads return the original version after edits.

### VLT-009
ensure_goal MUST uniquely identify work by vault and business key. ensure_task MUST identify work by owning goal and task key. Repeating an ensure returns item, created and definition_matches without overwriting the original or adding a duplicate. Compare the normalized supplied definition, including ordered criteria, evidence, policies, triggers and pinned Assessment inputs. Validate kind, revision and local ownership of references. Distinct goals may share evidence or a Trigger.

### VLT-010
record_triage MUST record the disposition, rationale, exact reviewed evidence and any linked goals after checking the trigger revision. Reject evidence outside the trigger. Linked triage preserves its open episode. Return the updated trigger.

### VLT-011
Each planner write MUST commit its affected records, semantic revisions and changes together with its actor-scoped request receipt. Replay precedes current revision checks. Reusing a successful ID for a different operation or with reordered acceptance criteria MUST conflict. Preserve array order in the canonical argument hash. Another actor has an independent namespace. Reads and repeated ensures with new request IDs preserve content revisions and freshness. list_items returns selected-vault summaries filtered by kind/state/goal with a bounded limit.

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

- plan-work-from-evidence: The cross-kind v0.2 read and receipt operations are exposed to Rust as
`read_record` and `get_request_receipt`. The original Observation-specific
`read_item` and `get_receipt` signatures are retained.

- plan-work-from-evidence: Optimistic write conflicts report the item ID, expected revision and current
revision in `VaultError::RevisionConflict`.

- plan-work-from-evidence: An item listing accepts a limit from 1 to 200, defaults to 50 and reports
`ValidationError { field: "limit" }` for an out-of-range limit.

- plan-work-from-evidence: The typed `changes` read exposes record IDs, kinds and semantic revisions for
checking publication of planner writes and preservation of history.

- plan-work-from-evidence: Ensure compares against the current stored definition. ID-only inputs match
by identity and explicit Assessment inputs also match by revision.

- plan-work-from-evidence: Ingesting new evidence and recording triage advance a Trigger's semantic
revision while preserving its authored content freshness.
