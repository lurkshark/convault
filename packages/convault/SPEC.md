---
depends_on: []
id_prefix: CV
interface:
    - src/lib.rs
    - src/bin/cv.rs
name: convault
---

# convault

## Specs

### CV-001
With a matching worker, a checked program MUST be able to import ctx, use its supplied module stub, and pass the caller's bound args body to fixture_add_observation. A subsequent fixture_read_record in the same invocation returns the same plain nested record including body, integer revision, tags and source provenance. The host returns the guest's final plain value. The cv probe exits successfully on the supplied roundtrip.py fixture and reports its result.

### CV-002
The host MUST require an existing absolute worker executable whose successful version response matches monty-runtime 1.7.0. Missing, relative and incompatible worker paths fail before guest execution. An oversized version reply MUST fail with a bounded diagnostic, before starting a session.

### CV-003
A mistyped fixture_add_observation(17) MUST produce a typing failure before any fixture callback runs when checking is enabled. With checking disabled the same call MUST reach host validation and fail with a type error before creating a record. A request for an unknown callback and an attempt to read a host file MUST both fail without performing the requested operation.

### CV-004
The host MUST produce a bounded failure for excessive source, bound input bytes, result size or nesting, printed output, fixture call count and guest computation. A program within the limits can still complete and return its ordinary result.

### CV-005
Invocations MUST start with fresh globals. Interrupting an executing worker MUST return an interruption outcome with its observed exit confirmation. After confirmed cleanup the next session can complete a typed callback without access to the interrupted session's globals. Caller interruption and the active checkout deadline MUST remain effective through host value conversion, including when the deadline has already elapsed before the first turn.

### CV-006
A Rust caller MUST be able to supply the two fixture operations for one invocation. A checked program receives their plain nested results. Invalid arguments and unregistered operations MUST fail before calling either supplied operation. The probe and default runners continue to use a fresh in-memory fixture.

### CV-007
Independent processes initializing and reopening a local vault MUST observe the same durable identity, epoch and supported schema version. Another vault receives distinct identities. Initialization and supported schema upgrades are atomic, preserve existing data on reopen and refuse an unknown or newer schema. Every real store connection MUST use and verify WAL, FULL synchronization, enabled foreign keys and a positive bounded busy timeout on linked SQLite containing the documented WAL-reset fix. A lock that outlasts the bound yields a distinguishable busy failure.

### CV-008
A checked guest MUST be able to create an Observation and recover its exact ref, item and successful receipt across independent CLI processes through get_item, get_receipt or retry. Validate the bound actor, grants, plain arguments and request ID on the host. Atomically commit current state, exact history, semantic events and the actor-scoped receipt. Match requests by operation and canonical validated semantic arguments before stale-state checks. Return the original value and replay flag for a match and IDEMPOTENCY_CONFLICT for a mismatch. Deny unauthorized replay or receipt inspection. Ordinary guest computation holds no database transaction.

### CV-009
A rollback before commit MUST leave none of the mutation durable. Lost reply after dispatch MUST report unknown with the unresolved request ID and allow recovery by the same actor, operation, key and arguments. A later guest exception MUST preserve earlier confirmed receipts and committed items. Domain error envelopes, known noncommit, known commits and execution failures are distinguishable.

### CV-010
All six kinds MUST round-trip with host-owned metadata, valid kind-specific fields and state, exact refs, and one canonical Markdown body. Reject invalid keys, invalid initial states, edits to immutable capture or work identity and unresolved, foreign or wrong-kind relationships. Historical get_item and read_guidance MUST reconstruct the exact requested versions after edits in other processes. Typed discovery and link reads MUST expose validated relationships, including their exact revisions where specified. Each vault has one versioned guidance document.

### CV-011
Host-bound read, work and policy MUST be independent on the direct service and CLI callbacks. Creating, revising or changing the state of Source and Concern and revising guidance require policy. Other mutations require work and inspection requires read. Concurrent writers with one expected revision permit only one distinct edit. A stale no-op fails, while a valid no-op creates only a successful changed=false receipt without changing the revision, timestamp or event stream.

### CV-012
Creating an Observation MUST deduplicate by external service, namespace, object type, external ID, selector (default whole), and provider version or unversioned body hash. Conflicting bytes under a fully versioned identity or local capture_key fail with CAPTURE_CONFLICT and existing_ref. A changed selector or provider version is a distinct capture. Without origin or capture_key only request replay deduplicates. Multiple validated Sources can acquire the same capture while preserving its original bytes, revision and attribution. Each previously absent Source–Observation association emits exactly one discoverable semantic event; repeated acquisition adds none.

### CV-013
Concurrent planners MUST converge on one Goal per vault work key and one Task per owning Goal and work key. Reuse compares normalized original creation intent including authored fields, sets, defaults, relationships, state and scope. A match returns current work without overwriting later edits. Different intent returns WORK_KEY_CONFLICT with the existing exact ref. Terminal work retains its key, freezes its definition and cannot reopen. A terminal Goal rejects new Tasks. Existing work is discoverable through lookup_work.

### CV-014
Each successful mutation MUST persist its operation name and a fixed-size SHA-256 digest of the canonical operation and arguments as its replay identity. Upgrading existing receipts preserves their original results and actor namespaces. Matching retries after an edit return the original result. A changed semantic argument or operation under the same key returns IDEMPOTENCY_CONFLICT.

### CV-015
list_links MUST expose each durable source_observation association once, outbound from its Source and inbound to its Observation, including both-direction queries. Return its acquisition-time endpoint revisions after either item changes. Page the combined authored and acquisition links without skips or duplicates on an unchanged vault.

### CV-016
Product executions MUST reject floats and integers outside the signed 64-bit range in bound args before any guest effects. Final values MUST contain only null, booleans, signed 64-bit integers, strings, lists and string-keyed objects at every level. Reject an unsupported result with a failed execution report that preserves earlier committed receipts. Valid nested values and both integer endpoints round-trip exactly.

### CV-017
An unfiltered changes page MUST report its subscription, high_water, scanned_through and complete flag. A returned next_cursor resumes within the same high water. A checkpoint_cursor resumes after the last scanned sequence with a fresh high water. Reject invalid or mismatched cursors and a cursor combined with explicit after_seq. Fresh CLI processes can traverse every event once across pages despite intervening writes.

### CV-018
Concurrent CLI claimers MUST produce one current owner of an eligible Task. Peek and claim use the same eligibility and deterministic order. Same-Goal prerequisites must form a DAG and all be done. A claim pins the post-claim Task, preexisting Goal and guidance revision and freezes the Task definition. At exact expiry a successor may replace the attempt. Status distinguishes historical ownership from live authority. Receipt replay returns the original claim or empty poll. Public item history and status exclude tokens.

### CV-019
Only the current owner and token strictly before expiry MUST be able to renew, release or complete. Explicit revocation closes the attempt atomically. A paused Goal prevents new claims and accepts an already owned result. Completion pins exact evidence, validates the expected Task revision and reports Goal definition and guidance changes without completing the Goal. An attempt owner can append attributed late evidence after replacement without regaining authority. Renewal leaves public revision and semantic feed unchanged.

### CV-020
A Task context pack MUST report one snapshot watermark, complete current guidance and the Task and Goal, claim-time refs, prior attempts and evidence, dependency results, exact selected references, budget usage and visible omissions. An impossible mandatory budget fails. worker.next MUST return executable work only after confirming live ownership and successfully reading context, preserving recovery information after failure. A replacement can find and reuse a simulated provider artifact from the prior marker and late evidence. The runner bounds attempts, backs off and blocks exhausted work.

### CV-021
finish_goal MUST reject stale Goal or guidance revisions and unfinished children. The separate explicit evaluation of an active or paused Goal commits its completion note, exact evidence, evaluated pre-transition Goal and guidance revision. The terminal definition and evaluation stay frozen, new Tasks are refused, and matching retries recover the original result.

### CV-022
Each prior attempt returned in a Task context pack MUST identify its own exact post-claim Task, preexisting Goal and guidance revision. A successor can use these references to reconstruct the context under which its predecessor acted after the current Goal and guidance have changed. Prior attempt entries remain token-free and subject to the pack's byte budget.

### CV-023
A Task context pack MUST expose evidence of its open attempt in the same snapshot as prior attempts. A worker replaying a current poll can recover its recorded provider marker from the exact evidence. Respect the pack budget, account for omissions, and exclude tokens. Settlement or replacement moves that evidence into the owning historical attempt without duplication.

### CV-024
Task context MUST fit the smaller of the requested byte budget and 256 KiB, including budget and omission metadata. Both the service and worker.next must visibly omit optional records or report BUDGET_EXCEEDED when mandatory content exceeds that ceiling.

### CV-025
Completing a Task or Goal MUST enforce the 256 KiB UTF-8 limit on the resulting canonical body, including its generated heading. A body exactly at the limit succeeds. Overflow returns VALIDATION_ERROR and leaves state, claim, history, feed and receipt untouched.

### CV-026
A new worker coordination mutation MUST only commit if its successful response and receipt lookup fit the fixed host callback byte budget. Oversized serialized replies return BUDGET_EXCEEDED before committing any effects. A smaller valid retry can commit and recover its exact result. Previously stored receipts retain their original values.

### CV-027
Source scan reports MUST distinguish complete, partial and unavailable coverage. Only a compatible current definition and expected progress revision may advance the scoped opaque cursor after exact Observation refs resolve. Failed advancement preserves prior coverage. A Source-bearing report establishes each missing acquisition with one discovery event pinned to its reported refs. Repeated acquisitions and other bookkeeping emit no event.

### CV-028
A planner MUST be able to record and retrieve immutable decisions scoped to the exact Concern, considered inputs and resulting Goals. A deferred reminder becomes due by time alone and clears only upon explicit same-Concern supersession. Historical decisions stay discoverable. Review bookkeeping never changes the semantic feed.

### CV-029
Filtered changes MUST advance by scanned position through an immutable fixed window. Only a checkpoint cursor may acknowledge a position for its bound consumer, filters and epoch. A CAS write stores that position and a subsequent poll opens a fresh window. Reads, receipts and acknowledgements emit no events.

### CV-030
apply_batch MUST atomically commit its allowed commands and one outer receipt or roll back every child and sequence. Typed markers can reference only earlier named results. Authorization and domain checks apply to each child. Matching retries recover the entire ordered outcome. Known batch receipts retain the same inclusive event range in the Rust and CLI execution reports as in the callback and receipt lookup, including after later guest failure.

### CV-031
planner.inbox MUST return a bounded change page from the stored consumer position, current Concern and guidance and relevant review/work context. Running it never acknowledges or mutates progress and cannot exceed read authority.

### CV-032
Read-authorized file views MUST expose stable item paths, exact historical revisions, one canonical body, and bounded directory discovery with continuation. Checked `read_text` accepts a virtual path or exact local ItemRef. Invalid or foreign paths and references fail with no filesystem access or mutation, and rendering excludes live ownership secrets.

### CV-033
Read-authorized lexical search MUST return bounded current exact references and excerpts, support kind filtering and disclose truncated excerpts and additional results.

### CV-034
Saved scripts MUST have immutable source revisions, compare-and-swap edits, reserved builtins, bounded discovery, and a declaration of capabilities no greater than those of the work-authorized save invocation.

### CV-035
An explicit named invocation MUST resolve one revision, report it after resolution, validate bound args, and run in the ordinary fresh session with the intersection of caller grants and script ceiling. Catalog reads and saves do not execute source.

### CV-036
Knowledge export MUST publish a bounded manifest and readable files from one committed watermark with origin, hashes and exact-reference coverage. Missing historical references remain visible with their exact revisions. Files exclude operational secrets.

### CV-037
Ingestion MUST accept only explicit bounded local content mappings through normal authorization and validators. Imported text confers no local identity, revision, workflow state, policy authority or automatic execution.

### CV-038
Backup MUST preserve committed WAL state in a new validated SQLite artifact. An existing supported vault MUST get an independently readable prior-schema backup before migration.

### CV-039
Quiesced restore MUST publish a new instance epoch for the same vault identity, retain historical state and receipts, invalidate old ownership and feed cursors, and pause every unfinished Goal and block every unfinished Task with inspectable recovery metadata.

### CV-040
Work-authorized reconciliation MUST separately clear a restored Goal or Task hold only with the current revision and a nonempty note. Ordinary edits and state changes cannot bypass holds. Resume and cancellation obey current dependency and terminal rules.

### CV-041
An installed CLI MUST resolve a matching Monty worker in documented precedence order from explicit absolute paths or a colocated executable, and report linked SQLite, worker identity and actionable startup failures.

### CV-042
Transfer commands MUST reject duplicate JSON argument members without publishing a pack or changing local records. Ingestion MUST open and read a regular file confined to the selected root.

### CV-043
Reading an exact Source stream scope MUST independently expose the latest scan and latest known complete coverage with attribution, compatibility with the current Source, and the existing checkpoint even when a newer capture is partial or unavailable or the Source has changed.

### CV-044
Goal context MUST report snapshot-coherent, exact all-Task totals and bounded, token-free Task details with usable omissions. Goal and Task context MUST expose applicable authored blocking evidence with provenance and identify unknown explanations.

### CV-045
The saved coordinator.brief MUST report bounded, independently resumable guidance, Source, Goal, Concern and per-profile work facts via existing vault reads. The brief cannot claim, mutate or acknowledge and MUST surface omissions, capacity failure and the check time of its constituent reads.

### CV-046
A coordination brief MUST expose bounded, exact Concern–Goal links independently of authored body sizes and distinguish check times from unexamined scope.

### CV-047
The external coordination recipe MUST demonstrate bounded intake, planning, dispatch and evidence-based follow-up in one cycle, then resume unfinished scope and unknown mutations in a fresh coordinator process from runner state with the original request identity. Its report MUST distinguish observed outcomes, omissions, current waits and unresolved recovery, including newer feed scope beyond a recovered page's acknowledgement.

### CV-048
Callers MUST be able to restrict a new claim to one eligible current Task revision atomically. An unavailable selection returns an empty poll. Invalid selectors fail validation. Poll receipts bind the selector and preserve earlier unscoped outcomes.

### CV-049
The latest `worker.next` MUST support the exact Task selector and preserve the live ownership and context checks. Revision 1 remains runnable with its original unscoped interface. The scheduled recipe MUST constrain new polls to the Task revision checked for the allocation.

### CV-050
The scheduled coordination recipe MUST acknowledge newly scanned feed positions after durable disposition even when a completed filtered page has no matches. A poll with no additional scanned positions leaves the checkpoint version unchanged.

### CV-051
The installed CLI MUST offer successful, offline help on stdout for its overview, every operational command, an agent setup guide and a guest API reference, without requiring or opening a vault or resolving a worker. The setup guide MUST provide runnable scratch-vault instructions that verify the worker and read guidance with the read grant.

## Decisions

- roundtrip-monty-callback: Worker validation failures return `FixtureError::Worker` with the requested path. Guest execution failures return `FixtureError::Execution`.

- bound-monty-dispatch: `run_fixture` uses finite defaults, and `run_fixture_with_limits` accepts explicit host budgets. Source and bound argument limits count UTF-8 bytes, result size counts compact JSON bytes, and depth starts at zero at the result root.

- bound-monty-dispatch: Output counts all UTF-8 print bytes across the invocation, including line endings. The fixture call limit counts callback attempts and excludes module and stub imports.

- bound-monty-dispatch: `FixtureError::kind` exposes typed categories for worker selection, typing, callback validation, unknown callbacks, denied host access, budget failures, and other execution failures. An uncaught host callback type error has a distinct category from a guest-raised `TypeError`.

- interrupt-monty-session: `run_fixture_interruptible` starts a caller-supplied timeout when it acquires the checkout and accepts a future that resolves to request interruption. `FixtureErrorKind::Interrupted` distinguishes a caller request from a deadline and carries the observed exit confirmation.

- bound-worker-version-response: The version probe accepts at most 256 bytes of raw stdout, including whitespace.

- bind-fixture-operations: `run_fixture_with_operations` accepts a mutable `FixtureOperations` service for one invocation. Its methods receive validated string arguments and return `Result<serde_json::Value, String>`, with errors reported to the guest as `ValueError` for add and `KeyError` for read.

- bind-fixture-operations: The default result byte and depth budgets apply independently to each operation reply. The limits supplied by the caller continue to govern the guest's final value.

- initialize-local-vault: `VaultStore::initialize` creates a vault or reopens an existing one. `VaultStore::open` and `cv info` require an initialized vault, and both initialization and open apply pending supported migrations.

- initialize-local-vault: `VaultStore::info` returns typed identity, schema version, linked SQLite version, and the effective settings read from its connection. Both CLI commands report the same fields as a JSON object with settings under `connection`, and lock timeouts return `VaultErrorKind::Busy` in Rust or a nonzero exit with `error.code` set to `BUSY` in the CLI's JSON diagnostic on stderr. The per-connection busy timeout is positive and at most 5,000 ms.

- initialize-local-vault: The database is `vault.sqlite3`, marked with SQLite application ID `0x43564c54` (`CVLT`), and `user_version` records its schema version. Version 1 stores `vault_id` and `instance_epoch` in `vault_metadata` at singleton key `1`; current version 2 enforces the singleton constraint and preserves those values when upgrading.

- replay-durable-capture: `cv exec --worker /absolute/path` takes precedence over `MONTY_BINARY`. The initial capture migration is schema version 3.

- replay-durable-capture: `VaultStore::execute` runs a checked program with plain JSON args, actor, independent grants and limits. Its host-only fault option targets a request ID and stops execution either after staging all writes before commit or after commit before acknowledgment.

- replay-durable-capture: `cv exec` writes the execution report as JSON on stdout. It carries `execution_id`, `prints`, `receipts` and `unresolved_request_ids`; a `completed` report includes `value` and exits successfully, while `failed`, `not_committed` and `unknown` include an `error` and exit nonzero. Invalid actor or grant bindings report `VALIDATION_ERROR` and rejected checked programs report `TYPING_ERROR`.

- replay-durable-capture: `get_receipt` requires both read and the grant of the original operation. It returns the stored mutation value and its original receipt in the read envelope's `value` as `{value, receipt}`; absent keys in the caller's scope return `NOT_FOUND`.

- replay-durable-capture: An actor that is empty or consists only of whitespace, and an empty mutation request ID, are invalid.

- replay-durable-capture: The initial checked dispatch includes the Observation `set_state` transition from `active` to `archived` with work and an expected revision. For event inspection it includes the read-granted first page of `changes` with empty filters, `after_seq=0`, and a bounded `limit`.

- replay-durable-capture: Observation events in `changes` appear in `value.items` with `seq`, `subject_type` (`item`), `kind`, `id`, `revision`, and `change` (`create` or `state_change`). For these single-event mutations, `seq` equals the receipt's `commit_seq`.

- version-vault-records: `VaultStore::dispatch` accepts an operation name as spelled in `ctx` and a JSON object of named arguments, with actor and grants supplied separately by the host. It returns the same domain envelope as `ctx` and uses `ExecutionFailure` for host or commit failures.

- version-vault-records: `list_items` returns current records in `items`. `list_links` accepts `inbound`, `outbound`, or `both` and returns edges in `items` with the canonical field name as `relation`, an exact `source_ref`, and a `target_ref`, plus `target_id` for current-identity edges.

- version-vault-records: Missing local relationship targets return `NOT_FOUND`. Malformed, foreign, or wrong-kind references, cross-Goal dependencies, and dependency cycles return `VALIDATION_ERROR`.

- version-vault-records: The numbered migration for versioned records is schema 4.

- converge-vault-identities: The bounded `changes` read exposes `source_observation` events with the handoff's `source_id`, exact `source_ref`, and exact `observation_ref`. An empty-filter read can start after a sequence number and use a page limit without a continuation cursor.

- converge-vault-identities: `lookup_work` returns the current `{item, ref}` in its read envelope, using the same exact ref shape as `get_item`.

- converge-vault-identities: When earlier writes produced duplicate identities, future creates and work lookups resolve to the earliest committed item. Earlier IDs, revisions, and receipts stay recoverable.

- converge-vault-identities: Upgrading to schema 5 appends one association event for each validated original Source reference, preserving the original event sequence numbers and receipt values.

- fingerprint-request-receipts: Hash the compact UTF-8 JSON array `[operation, arguments]` with the canonical
operation name first, the normalized semantic arguments object second,
lexicographic UTF-8 object key order, and `serde_json` string escaping.
Persist the 32 raw SHA-256 bytes as a SQLite BLOB.

- fingerprint-request-receipts: Represent omitted create `summary`, unused `work_key`, absent Task
`not_before`, and absent state-change `replacement_ref` as JSON null in
the digest input. Include the default empty note and false state-change flags,
and include only supplied fields within revision patches.

- claim-eligible-work: A nonempty peek returns `task`, `task_ref`, and `goal_ref` from the current
snapshot. An empty peek returns null. Claim values add `owner` and the
one-based `attempt_number` to the handoff's claim fields.

- claim-eligible-work: For deterministic CLI tests, the host accepts an RFC 3339 UTC instant from
the process environment as `CV_TEST_NOW`. Without an override, operations
sample the system clock.

- settle-worker-attempt: Renewal returns the new `expires_at`. Release returns the revised `item`
and exact `ref` with the original `note`. Release notes must be nonblank
and at most 2,048 UTF-8 bytes.

- settle-worker-attempt: Completion returns `goal_state`, `definition_changed`, and
`guidance_changed` alongside the completed item and its exact ref. The
guidance flag compares the current and claim-time guidance revisions.

- settle-worker-attempt: Evidence reports return `task_id`, `attempt_id`, `owner`, `note`,
`evidence_refs`, and `late`. An actor other than the recorded owner receives
`CLAIM_NOT_CURRENT`. An attempt outside the named Task returns `NOT_FOUND`.

- recover-worker-context: `worker.next` accepts `max_bytes` in the JSON args file and defaults to 65,536. Changing this read budget on an otherwise identical poll replays the claim and reads fresh context.

- recover-worker-context: The pack's `items` contains full records, including the current Task and Goal. `included_refs` lists the exact revisions of those records, while `claim_pins` carries the claim's `task_ref`, `goal_ref` and `guidance_revision`.

- recover-worker-context: `prior_attempt_count` counts earlier attempts independently of how many the pack can include. `prior_attempts` groups attributed `evidence` under each attempt, and `dependency_results` entries carry `task_ref`, `state` and `result_refs`.

- recover-worker-context: `budget_bytes` counts the compact UTF-8 JSON of the pack value, including its own field. Omissions aggregate counts by section, with `section: "items"` identifying omitted full records.

- recover-worker-context: `claim_pins` comes from the open attempt, including an expired lease awaiting replacement, and is null when no attempt is open. Closed attempts appear newest first, with their evidence in report order.

- recover-worker-context: Exact records referenced by included attempt evidence and dependency results take priority over other links directly from the Task and Goal. The Task's authored `not_before` supplies `next_due` when present.

- recover-worker-context: Context is capped by the checked callback's reply budget, including space for the envelope. A linked record that would exceed the runner's nesting limit counts as an omitted item.

- recover-worker-context: `worker.next` intersects the requested grants with read and work. It checks ownership again after a successful context read to detect lease expiry or revocation during retrieval.

- evaluate-finished-goal: `finish_goal` reports `REVISION_CONFLICT` with `details.current_ref` for a stale Goal revision or `details.current_revision` for stale guidance. An ineligible Goal state or unfinished owned Tasks returns `VALIDATION_ERROR`.

- recover-open-attempt-evidence: Use `attempt_number` and `evidence` in `open_attempt`, matching the fields on prior attempt entries. Use the same evidence report shape and report order for open and prior attempts.

- record-source-scans: `get_source_progress` returns `source_id`, `stream`, `purpose`, and `parameters` alongside `progress_revision`, `cursor`, and the last acknowledged exact `source_ref`. An unbound scope has a null `source_ref`, and rebinding to a changed definition advances the same scope's CAS revision.

- record-source-scans: `record_scan` returns `scan_id`, the historical payload under `report`, and host attribution in `recorded_by` and `recorded_at`. Its optional `progress` uses the same shape as `get_source_progress`, and `diagnostic` accepts text or null.

- record-source-scans: Advancement uses `DEFINITION_CHANGED` for an old or inactive Source, or `continue` without a compatible binding. A stale expected progress revision against the current definition returns `CHECKPOINT_CONFLICT`.

- record-source-scans: The exact Source revision serves as the definition binding. A new Source revision requires an explicit progress mode even when the edit only changes metadata.

- record-source-scans: Omission and null are equivalent for the optional `source_ref`, `diagnostic`, and `progress` fields in receipt matching. The saved report retains the original field presence and Observation reference order.

- record-concern-reviews: Each `list_reviews` item includes `review_id`, the decision payload under `review`, and host attribution in `recorded_by` and `recorded_at`, following the shape used for scan reports.

- record-concern-reviews: An unresolved superseded review ID returns `NOT_FOUND`. A review ID belonging to another local Concern returns `VALIDATION_ERROR`.

- record-concern-reviews: A new Goal that cites a historical or inactive motivating Concern returns `VALIDATION_ERROR`. Receipt replay and reuse of an existing work key still use the original creation intent.

- record-concern-reviews: `record_review` returns the same attributed fact shape as `list_reviews`. Considered refs, Goal refs and superseded review IDs are normalized as sets for storage and receipt matching.

- record-concern-reviews: Review pages follow insertion order. Continuation cursors are bound to the vault epoch and the query filters, with equivalent UTC cutoff spellings sharing the same scope.

- checkpoint-filtered-changes: A stale expected checkpoint version returns `CHECKPOINT_CONFLICT`. A filter or processor mismatch without a reset returns `DEFINITION_CHANGED`.

- checkpoint-filtered-changes: Invalid cursor scope, purpose, or position returns `VALIDATION_ERROR`. Rewinding requires a nonblank reset reason and an explicit checkpoint cursor. A valid legacy unfiltered checkpoint cursor can acknowledge an unfiltered consumer.

- checkpoint-filtered-changes: An explicit `after_seq` beyond the current high water returns `VALIDATION_ERROR`.

- checkpoint-filtered-changes: For an Observation item event, `source_id` can match its original exact Source reference or an acquisition recorded by that sequence. An acquisition event matches its newly associated Source.

- apply-atomic-batches: The batch value is `{results: [...]}` with each child's unwrapped value in command order. The batch envelope and receipt lookup include `seq_range: {first, last}` on the receipt when the batch emits events. The bounds are inclusive and `commit_seq` is the last sequence.

- apply-atomic-batches: The 512 KiB limit counts compact UTF-8 JSON for the full named batch input, including the outer `request_id`. Exceeding this limit returns `BUDGET_EXCEEDED`.

- read-planner-inbox: Concern context returns current Goals and Tasks linked through Goal motivation, `related_to`, or recorded review decisions, and includes the Tasks owned by those Goals. Earlier Concern revisions still establish a link to the current Concern by identity.

- retain-batch-receipt-ranges: Rust exposes the range through `MutationReceipt::seq_range() -> Option<SequenceRange>` with inclusive `first` and `last` fields. The accessor returns `None` for standalone mutations and batches that emit no events.

- virtual-file-reads: `read_text` accepts a path or ItemRef as its `path` argument and returns `path`, `revision`, `text`, `truncated`, and `next_cursor`. Resume with the same target and the cursor, which can identify a UTF-8 position within a long line. The line range starts at 1 and applies to the rendered document.

- virtual-file-reads: Render item and guidance metadata as a JSON object between two `---` lines, followed immediately by the canonical body. ItemRef reads report the same historical path as the corresponding explicit history read.

- virtual-file-reads: `list_paths` returns absolute strings in `paths`. The root pattern includes the root index and guidance, and the root index links to guidance and the six kind indexes, which link to current item paths.

- virtual-file-reads: `search_text` accepts the kind in `filters.kind` and returns `items` with `ref`, `excerpt`, and `excerpt_truncated` per hit. Excerpts are contiguous text of at most 1,024 UTF-8 bytes from the matching title or body.

- virtual-file-reads: Directory and search pages expose `truncated` and nullable `next_cursor`, with search cursors scoped to the query and kind filter.

- virtual-file-reads: Malformed arguments, mismatched cursors and foreign refs return `VALIDATION_ERROR`. Unknown well-formed targets and missing revisions return `NOT_FOUND`.

- virtual-file-reads: A text cursor pins the item or guidance revision from its first slice. Generated indexes report `revision: null` and read current directory membership on each page.

- virtual-file-reads: A text cursor supplies the starting position, so an explicit `start_line` with a cursor is invalid. Slice limits must be positive, and a byte budget too small for the next whole UTF-8 character returns `BUDGET_EXCEEDED`.

- virtual-file-reads: Lexical matching is case-sensitive. Search returns one hit per item in item ID order and takes the excerpt from the title when both the title and body match.

- save-and-run-scripts: Script aliases begin with an ASCII lowercase letter and contain at most 64 bytes of ASCII lowercase letters, digits, dots, hyphens, and underscores. `worker.next` and `planner.inbox` are read-only catalog entries at application revision 1, and saving either alias returns `VALIDATION_ERROR`.

- save-and-run-scripts: `save_script` uses the ordinary actor-scoped `request_id` receipt contract, with `max_capabilities` treated as a set. A stale save returns `REVISION_CONFLICT` with `details.current_revision` (zero for an absent alias), and missing definitions or revisions return `NOT_FOUND`.

- save-and-run-scripts: `list_scripts` uses the ordinary bounded `{items, next_cursor, truncated}` page with a default limit of 50 and a maximum of 200 entries. Each entry exposes the current definition, and a page including its callback envelope fits within 1 MiB of compact JSON.

- save-and-run-scripts: The virtual file adapter lists `/scripts/index.md` and `/scripts/<alias>.py` under `/scripts/*` and links the scripts index from `/index.md`. A source path returns the exact Python text and its revision through the ordinary `read_text` slice envelope.

- save-and-run-scripts: A supplied `args_schema` must be a JSON Schema object with root `type: "object"`, at most 8 KiB in compact UTF-8 JSON and at most eight nested schema levels below the root. Each schema node has one `type` from `null`, `boolean`, `integer` (signed 64-bit), `string`, `array`, or `object`. Object nodes may use `properties` (named child schemas), `required` (distinct declared names), and boolean `additionalProperties` (default true). Array nodes use `items` (one child schema). Reject every other keyword or shape at save with `VALIDATION_ERROR`.

- save-and-run-scripts: An omitted or null schema accepts the same plain bound values as inline execution. A schema mismatch returns `VALIDATION_ERROR` before Python starts.

- save-and-run-scripts: A resolved `cv run` reports top-level `alias` and `revision`, including after argument validation, worker selection, typing, or guest failure. An unresolved alias or revision returns `NOT_FOUND` without reporting a resolved revision.

- exchange-markdown-knowledge: The export request accepts `items`, `history_budget`, optional `guidance_revision` and optional `scripts` with alias and exact revision. Exported Markdown uses the same frontmatter as virtual reads. References omitted by the expansion budget are named in the manifest and in the referring document's generated metadata.

- exchange-markdown-knowledge: Ingestion treats the selected file as literal UTF-8 and supplies its body or code to the selected ordinary operation. Ingestion rejects a caller-supplied body, code or kind. Creation by ingestion creates an ordinary local record in its default state. Input paths are relative to the selected root and pass containment checks before reading.

- exchange-markdown-knowledge: The pack is an application profile named `context-vault-markdown` at version 1. Its manifest names the origin vault and snapshot epoch, export time, watermark, exact selection, file paths with SHA-256, and exact-reference resolution. A limit or missing selection does not publish the destination. Select up to 64 item refs and 16 script revisions, with up to 128 additional historical items and up to 8 MiB total pack bytes.

- restore-and-reconcile-vaults: Reserve new output paths without replacing existing artifacts. A migration snapshot is named `vault.pre-migration-v<schema>.sqlite3` with a numeric suffix when preserving earlier artifacts.

- restore-and-reconcile-vaults: Publish each restored Goal and Task's new state with a host-owned `recovery` object containing its prior state and snapshot origin. It carries `required: true` until explicit reconciliation. A successful reconciliation retains the reason, note, actor and time, and sets `required: false` in a new revision.

- restore-and-reconcile-vaults: An ordinary state change on held work that would change its state returns `RECOVERY_REQUIRED`. A reconciled Task remains blocked until its chosen disposition permits eligibility. The old claim receipt can replay with its original token while live renewal fails and the attempt is reported revoked.

- install-matching-worker: Use `cv doctor [--worker /absolute/path]` without a vault. It reports the CLI version, build target, linked SQLite version and verified worker path, version and SHA-256. Missing worker and incompatible version diagnostics use `WORKER_NOT_FOUND` and `WORKER_MISMATCH` respectively.

- install-matching-worker: The POSIX source installer takes a fresh prefix and optionally an absolute native worker path. Its default worker comes from the pinned platform wheel. Build the CLI with the workspace lockfile and place it with the verified worker under the prefix's `bin` directory.

- source-stream-coverage: Request the scan projection with `include_scans=true`. The default read and mutation receipt keep the original checkpoint-only shape.

- coordination-brief: `coordinator.brief` exposes Sources, Goals with work previews, Concerns, and due reviews as selectable sections. A page selects up to two entries in each section and up to three profiles per Goal. Guidance is mandatory in every selection. Source and profile offsets are separate from vault list cursors.

- coordination-brief: `peek_next_task(summary=True)` returns an optional compact candidate, the exact Goal ref when known and the host check time. `list_items`, `list_reviews` and `read_guidance` expose the check time when requested with `with_check_time=True`.
