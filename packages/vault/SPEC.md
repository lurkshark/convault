---
depends_on: []
id_prefix: VLT
interface:
    - src/lib.rs
    - src/records.rs
    - src/planning.rs
    - src/work.rs
    - src/portability.rs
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

### VLT-012
A claim MUST select a ready task with an active owning goal, satisfied done predecessors, due not_before, and required capabilities contained in the worker's capabilities. Rank eligible tasks by priority with deterministic tie breaking. One short write transaction commits claimed state, actor, opaque token, attempt, bounded expiry, history, event and replay receipt. Independent claimants cannot both acquire the same live task. Return task, attempt and token, or None when idle.

### VLT-013
Only the current worker presenting its live token MUST be able to complete the claimed task. Atomically save the result summary, validated Observation and pinned Assessment references, external artifact references and attempt outcome, advance the task to done and close the claim. Rejections preserve the attempt and task. Task success preserves the owning goal's state, the linked Trigger's open episode and its recorded triage decision.

### VLT-014
finish_goal MUST require a matching revision, explicit achieved or abandoned decision, nonempty evaluation against the criteria and valid local evidence references. Reject terminal evaluation while tasks remain open. Preserve observation and exact informed_by links, keep the recorded evaluation available to fresh readers, and leave the Trigger disposition alone. All worker and goal writes follow vault actor-scoped replay and mode checks.

### VLT-015
A worker MUST be able to renew or release its own live claim with a token. Renewal extends from host time and leaves item revisions, freshness and feed unchanged. At the deadline an independent handle can replace the expired attempt. The old actor can attach a labeled late Observation to its own attempt atomically, without changing current ownership. Reject stale tokens and other actors reporting on that attempt. Expose current live ownership separately from pinned execution and original replay results. A lost completion reply replays the original success before checking the lease and changed arguments conflict.

### VLT-016
Revision-checked planner transitions MUST block, unblock or cancel open tasks with a reason, require explicit revocation on claimed tasks and close revoked attempts. Release retains attempt history and a retry time or blocked reason. A cancelled predecessor never satisfies its successor. Reject cross-goal and cyclic dependencies, edits to claimed task definitions and new tasks under terminal goals. Pausing prevents new claims and permits an owned completion with paused guidance. Require explicit goal evaluation after open tasks close. Query blocked work by goal and deferred triggers due at a supplied host time in bounded pages.

### VLT-017
Bounded revision listings and exact reads MUST preserve authored history. Support optimistic basis replacement on active Assessments and revision-checked archive/restore of Observations. A work-authorized retraction requires a reason and no replacement. Supersession checks both revisions and distinct active local Assessments atomically, retires the original, records its reason and adds a supersedes link to the successor. Reject terminal edits, generic supersession and unauthorized policy edits. Support validated versioned based_on and informed_by links. Failures preserve both records, events and receipts.

### VLT-018
Changes MUST page by sequence through a fixed vault and epoch high-water cursor, advancing on empty filtered pages while newer writes wait for the next window. Reads never acknowledge. An explicit checkpoint compares the expected previous cursor (initially null), validates vault, epoch and sequence and rejects regressions and mismatches. Fresh processes can read the durable consumer position. Checkpoints and reads leave the feed quiet.

### VLT-019
apply_batch MUST validate the v0.2 bounded command envelope, 1–100 commands, at most 2 MiB, unique aliases, backward-only local result references and no child request IDs. Run supported M2 schema operations with direct-call validation and authority in one transaction. Return ordered results and one actor-scoped outer receipt. On any failure roll back staged records, history, events, checkpoint and receipt. Demonstrate the handoff completion batch and planner effects coupled to checkpoint CAS. Reject unsupported operations and nested batches.

### VLT-020
Contending independent connections MUST return distinguishable busy/deadline failure within a host-selected lock wait budget. A failed write leaves no partial mutation or receipt. Reject oversized captured bodies and bound request IDs for reliable receipt reporting.

### VLT-021
The host MUST be able to observe each successful mutation's operation, request ID and original-commit or replay outcome from the transaction that resolved it. Concurrent identical requests from the same actor report exactly one original commit. Batch children, failed writes and reads produce no entries. Historical results stay identical. Publish the outcome after durable commit or confirmed replay, before any guest-side conversion.

### VLT-022
An invocation deadline MUST limit read and write lock waits, including contention for the same handle, to the smaller of the handle's configured wait and the remaining invocation time. An expired invocation cannot start or commit a new mutation. Stop long-running SQLite statements at the deadline. Distinguish a busy lock from an exhausted invocation deadline. Preserve earlier committed receipts, leave failed writes uncommitted, and preserve the original wait budget for ordinary callers.

### VLT-023
A vault-local full-text query MUST return bounded summary pages matching current record text, with optional kind and goal filters and a query-bound continuation. Include records in existing vaults and reflect later edits. Search and listing leave materialization counters unchanged.

### VLT-024
The host MUST be able to register and inspect content returned to a caller, including actor, invocation, item, semantic revision, operation, time, bytes and line range when applicable. Count a given item and revision at most once per invocation across operations. Telemetry preserves record history, authored freshness and the semantic feed.

### VLT-025
An authorized work or policy caller MUST be able to record and recover an attributed check against an exact content revision with outcome, method, scope, supporting Observation IDs and note. Reject unknown revisions, invalid outcomes, missing evidence and read-mode writes. Preserve historical reports across edits. A batch check uses the outer receipt and rolls back with the batch.

### VLT-026
Saving a user procedure MUST validate the alias, bounded source, description, mode and supported object parameter schema, stamp API version, actor, time, revision and SHA-256 source hash, and use a replayable receipt. Use the same validator for saved and bundled arguments, including nullable fields expressed as a type paired with null. Preserve immutable older revisions and reject stale updates or writes to builtin.*. Reads and discovery are scoped to this vault. Read mode cannot save, and work mode cannot create, replace or downgrade a policy procedure.

### VLT-027
Narrowing a bound session to a procedure mode MUST enforce the lesser of caller and procedure authority across semantic operations, including batches, while retaining vault, actor, deadline and commit reporting.

### VLT-028
A portable snapshot MUST include all seven kinds, current procedure definitions, selectors, typed links, extensions and exact historical link closure. Visit each version once and reject over-limit snapshots. Include claimed state marked for reconciliation and meaningful task results and goal resolutions while omitting live ownership, tokens, receipts and telemetry.

### VLT-029
Planning MUST report creates, updates, unchanged entries and blocking conflicts. Atomic apply MUST recheck destination identity/epoch, expected revisions, exact version mappings, authority, duplicate IDs, unresolved or wrong-kind references and domain invariants. For foreign snapshots stamp local authorship and retain origin versions as provenance. Reconcile claimed work to blocked with a reason. Preserve policy only on explicit adoption with policy capability. Store validated procedure source without executing it.

### VLT-030
Same-origin imports MUST compare base revisions and accept only authorized authored edits. Preserve immutable observations, protected metadata, workflow state, epoch and unrelated claims. Preserve safe unknown extensions across export. Failures leave records, authority, receipts and feed intact.

### VLT-031
Backing up an open WAL vault and restoring the snapshot MUST preserve committed content, history, attempts and vault ID. Restore into a fresh destination with a new change epoch, invalid checkpoints and revoked, blocked claims. An old import plan is invalid in the restored epoch even when its earlier receipt exists. The source stays usable with its original ownership. A failed backup or restore leaves no usable partial destination.

### VLT-032
Opening or initializing an older supported database MUST preserve an independently readable pre-migration backup before transactional schema changes. Preserve data and identity, complete the upgrade once, support fresh and current vaults, and reject unknown newer versions without mutation.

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

- claim-and-evaluate-work: Use the host-supplied clock for eligibility, not_before, token expiry and completion. Read it after acquiring the writer lock when mutating work. The normal entry points use SystemTime::now. The expiry eval advances the same clock to the exact lease boundary across reopened vaults.

- claim-and-evaluate-work: The typed Rust reads read_task_execution and read_goal_resolution expose lifecycle data alongside the planner definition at the same item revision. The guest adapter can assemble the v0.2 task payload (claim_summary and result) and goal payload (resolution) from these reads using the revision of the returned record, including when replaying a receipt.

- continue-vault-work: The Rust API exposes live ownership through `read_live_claim` and revision-specific lifecycle reasons through `read_state_reason`. Late reports pin their Observation on the attempt with a `late_evidence` link and publish the capture without revising the task.

- continue-vault-work: The Rust batch entry point takes a JSON value for the v0.2 envelope and measures the compact UTF-8 JSON. Revision and deferred-trigger queries return the existing bounded item summary page type.

- continue-vault-work: `Vault::open_with_lock_wait` selects a writer-lock wait budget for an independent handle. Exhausting that budget returns `VaultError::Busy`. A stale checkpoint expectation returns `CheckpointConflict` with the consumer and both positions.

- continue-vault-work: Revision listings return newest revisions first. Deferred-trigger cursors carry the supplied due time so every page uses the same cutoff.

- continue-vault-work: A successor's `supersedes` link pins the retired Assessment revision that contains the transition reason.

- bind-invocation-writes: `VaultSession::with_invocation` binds a monotonic `Instant` and a synchronous host observer. The observer receives a `CommitReceipt` with `operation`, `request_id`, and `replayed`.

- bind-invocation-writes: The Rust diagnostic for exhausted invocation time is `VaultError::DeadlineExceeded`.

- discover-vault-evidence: `search_text` uses the existing summary page and the list limit of 1 to 200 with a default of 50. It matches authored text such as task actions, and continuations are scoped to the vault, query, kind and goal filters.

- discover-vault-evidence: The host supplies the invocation ID when registering returned content. Inspection returns each delivery and a distinct count of item and semantic revision pairs scoped to the session actor and invocation.

- discover-vault-evidence: `list_check_reports` selects one exact authored content revision. New reports can target existing historical content, and `MissingRevision` uses the supplied content revision for check operations.

- discover-vault-evidence: Search treats the query as a literal token phrase and orders matching summaries by item ID.

- discover-vault-evidence: Check reports require nonblank method, scope and note fields. They use their own history and receipt without creating a record revision or semantic feed entry.

- store-procedure-revisions: User aliases have 1 to 128 ASCII bytes in dot-separated segments. Each segment starts with a lowercase letter and may continue with lowercase letters, digits, underscores, or hyphens. Source must be nonblank and fit within 256 KiB of UTF-8, matching the local program limit. Descriptions must be nonblank.

- store-procedure-revisions: The parameter schema has an object root and an explicit `type` at each node. It supports the JSON types plus `integer`, optional string `description`, object `properties`, `required` and boolean `additionalProperties`, and array `items` as a single schema. Additional properties are allowed when the keyword is omitted.

- store-procedure-revisions: The catalog uses `MissingItem`, `MissingRevision`, and `RevisionConflict` with the alias in `item_id`. Invalid schemas report `parameters`, invalid argument data reports `args`, and attempts to save in the reserved namespace report `alias`.

- store-procedure-revisions: A nullable field accepts its declared type or null, in either order in the two-element type array. The root remains an object.

- exchange-vault-snapshots: The default bounds are 1,000 record versions, 100 current procedures and 8 MiB of compact UTF-8 JSON. Export callers can tighten each bound, and historical targets count against the same version limit as current records.

- exchange-vault-snapshots: A current record's envelope revision serves as the base revision for same-origin edits. Import plans bind the supplied batch to the destination vault and epoch and report blocking conflicts with a code and subject.

- exchange-vault-snapshots: Foreign policy records and policy-mode procedures are staged unless a policy session explicitly adopts them. Successful apply uses one actor-scoped request receipt.

- recover-vault-database: `Vault::backup` takes a destination file path. `Vault::restore` takes a snapshot file and a destination directory that must not already exist, and returns the opened vault.

- recover-vault-database: Store the schema version in SQLite's `user_version` pragma and report an unknown version with `VaultError::UnsupportedSchemaVersion`. Publish the pre-migration backup as `vault.pre-migration.sqlite3` beside `vault.sqlite3`.
