# 04 — Storage, coordination, and worker protocol

This chapter specifies behavior for several agent processes using one local vault. The Rust host owns persistence, validation, history, and concurrency. Monty programs compose bounded host operations. The calling agent continues to use its own external tools.

## 1. Authoritative storage

Use one SQLite database per vault, on a local filesystem, with separate connections for concurrent CLI processes. Enable and verify `foreign_keys=ON` on every connection before opening a transaction, WAL mode, `synchronous=FULL`, and bounded busy waits/retries. WAL supports concurrent readers and a single writer; it does not support several hosts opening a database over a network filesystem. See [SQLite WAL](https://www.sqlite.org/wal.html) and [isolation](https://www.sqlite.org/isolation.html).

Pin a maintained SQLite build containing the WAL-reset fix: upstream documents the fix in 3.51.3 and later, with backports in 3.44.6 and 3.50.7. This matters for this design's multiple local connections. Verify the actual linked SQLite version when packaging the Rust binary. [SQLite's WAL-reset explanation](https://www.sqlite.org/wal.html#walreset)

`FULL` is the default durability choice because a successful operation receipt should survive an operating-system crash or power loss, subject to filesystem and hardware synchronization guarantees. In WAL mode, `NORMAL` can lose committed transactions in those failures. This is a requirement to implement and validate, not a claim of completed power-loss testing. [SQLite synchronous settings](https://www.sqlite.org/pragma.html#pragma_synchronous)

The logical storage groups are:

| Group | Authority and constraints |
| --- | --- |
| Vault metadata | Stable vault ID, current instance epoch, schema version |
| Items and immutable revisions | Six kinds; canonical Markdown body and structured envelope; one public `revision` |
| Relationships and unique keys | Validated exact references, canonical task ownership/dependencies, capture identities, goal/task work keys |
| Task attempts | Owner, random token, deadline, claim-time references, result and late-evidence references |
| Requests and changes | Successful request receipts; ordered semantic change log |
| Configuration | One versioned vault guidance document; named script definitions and revisions |
| Intake/review bookkeeping | Source scan reports, Concern review facts, explicitly scoped checkpoints |
| Retrieval aggregates and search | Separate access counters; rebuildable text index |

These are logical groups, not a demand for one table per row. Current state is authoritative; immutable revision snapshots reconstruct exact references. Full event sourcing is unnecessary. JSON is suitable for optional metadata, but must not hide constraints such as task ownership, dependency validity, or uniqueness from the domain service. Operative prose has one authority: the Markdown body. Do not repeat it in JSON action, outcome, conclusion, or instruction fields.

Each changed item receives one new public revision. Reads, lease renewal, counters, and checkpoint updates do not increment it. An internal definition fingerprint may exclude incidental state changes and tags when comparing the operative definition supplied to a worker. The host computes it; callers cannot set it, and it does not become a second public revision system.

## 2. Local transaction and retry boundary

Every semantic host operation commits its current-state mutation, immutable history, semantic change entries, and successful request receipt in one short transaction. Revision-checked writes compare `expected_revision` with the current record inside that transaction. Task-claim selection uses a writer transaction such as `BEGIN IMMEDIATE`; it must never be implemented as a separately committed list followed by update.

A bounded `apply_batch` can atomically combine a fixed allowlist of local commands. For example, persist result Observations and complete their Task, or create/reuse Goals and record a Concern review before advancing its checkpoint. Validate the whole batch and roll it all back if any command fails. The outer request ID is the replay boundary; child commands have no independent receipt namespace. Exclude claim acquisition, renewal, and release from the general batch; use their dedicated operations.

Arbitrary Python execution is not a transaction. If the first two host calls commit and a later statement fails, those commits remain. Never hold a database transaction while Monty computes, prints, waits for input, or suspends for another host operation, or while the agent invokes an external tool. The execution result must preserve known receipts and identify unresolved dispatched mutations so callers can recover partial or uncertain outcomes.

### Idempotent requests

Require a caller-stable `request_id` for mutations. Its namespace is `(vault_id, actor_id, request_id)`. Store the operation name and a hash of all validated semantic arguments, using documented canonical serialization. Object keys sort deterministically; arrays remain ordered unless the contract explicitly declares them sets.

Inside the transaction, look up the request before checks that would reject its previously committed result because current state has changed. A matching operation/hash returns the original result; a different operation or hash fails with `IDEMPOTENCY_CONFLICT`. Otherwise validate authority, expected revisions, ownership, and domain rules, then commit the operation and receipt together. Ordinary read callers cannot recover secret-bearing work receipts by bypassing the operation's capability requirements.

This replay ordering matters when a successful completion is retried after lease expiry. A claim receipt also remains a receipt for the original attempt; replay never creates fresh ownership. Expose `replayed` and return current claim status separately from the historical result.

A successful semantic no-op still passes normal authorization, revision, and ownership validation and records its receipt. It returns `changed=false` without a new item revision, meaningful-change timestamp, or semantic event. A new scan/report occurrence may be a new bookkeeping fact even if the captured external content deduplicates. Reading identical content does not prove a fresh external check.

No receipt visible at a read means only that no committed receipt was visible then. An in-flight invocation may still commit. Retry an uncertain mutation with the same actor, key, and arguments. Keep successful receipts for the life of the first-release vault; future pruning needs an explicit deduplication horizon.

### Business deduplication

Request identity is separate from intended-work identity. Stable Goal work keys group the intended outcome, subject, and recurrence; they must not simply encode every new Observation ID. Terminal Goals keep their keys reserved. A genuinely new occurrence receives a new explicit key.

`create_item` requires a work key for Goal and Task. Keys are unique within vault, kind, and scope; a Task's scope is its owning Goal. The same key and same initial creation intent return the existing record. Different initial intent fails with a conflict containing `existing_ref`; a planner reads and deliberately revises that record or chooses a genuinely new work key. Compare the stored initial intent, not an incidental later state change. Capture deduplication follows validated external provenance and body, independent of which Source recipe encountered it; acquisition provenance can record several Sources without duplicating evidence. Store a unique Source–Observation association for discovery; a newly added association is a semantic discovery event, while repeated acquisition reports remain bookkeeping.

## 3. Claims and exact context

`peek_next_task` is advisory. `claim_next_task` atomically selects one eligible Task: its Goal is active, its state is ready or its former claim has expired, every current prerequisite is done, `not_before` has passed, required capability hints match, and neither Task nor Goal requires recovery reconciliation. Cancelled prerequisites do not count as done. Dependencies stay within one Goal and must be acyclic.

Order candidates deterministically by explicit priority, creation sequence, and ID. Retire an expired attempt before creating its successor. Persist one current attempt with a cryptographically random opaque token, owner, absolute UTC deadline, and attempt number. Commit the claim, Task revision/history, change, and receipt together. Recommend a ten-minute default lease, configurable within bounded limits; the lease is not the duration of a database transaction.

A scoped poll passes an exact pre-claim `task_ref`. The transaction checks that revision and eligibility together. If an intervening claim or edit has changed the Task revision, the poll records an empty result. A Task's exact revision lets a runner apply an attempt budget to the same state it authorizes for dispatch.

The attempt pins the exact post-claim Task `ItemRef` returned to the worker, the Goal `ItemRef`, and the vault-guidance revision supplied at claim time. Historical item snapshots exclude secret claim tokens. The claim response contains the token; ordinary item reads, text views, search, exports, and other actors' receipt reads do not. Actor labels identify cooperating local invocations and request namespaces; they are not authenticated human identities or an operating-system security boundary.

`get_claim_status(task_id, attempt_id)` returns current/expired/replaced/completed/revoked/released status, `owned_by_caller`, expiration, check time, and current Goal state, without a token. Ownership compares the attempt's recorded actor with the caller even for historical attempts. `current` additionally requires the attempt to be the active claim with a deadline strictly later than host time.

The worker builtin checks live ownership before loading context and again after a successful context read. A claim whose owner loses live authority or cannot read context returns `recovery_required` and retains its receipt. Replaying an empty poll returns the original empty result. Use a new request ID for a new poll.

The status is a point-in-time observation. Host wall-clock jumps can affect expiry recognition, and no local check fences the agent's unrelated external tools. A replaced token can never regain authority over the current Task, even if the clock later changes.

### Renewal, results, and transitions

Renew, release, and complete require the current owner/token and a strictly unexpired deadline. Equality means expired. Renewal extends from host now and cannot revive an expired attempt; it updates lease metadata without producing a new item revision or semantic change.

Freeze a Task's operative definition and dependencies while claimed and after it becomes terminal. Changing a claimed Task to ready, blocked, or cancelled requires explicit revocation, which closes the attempt and invalidates its token atomically. Terminal definitions/results stay frozen; ordinary tags and nonoperative `related_to` annotations remain possible under the model's validation rules.

Pausing a Goal prevents new claims but allows a current owner to record already completed work. Return that the Goal is paused. Pause is not revocation. If the Goal definition changed during legitimate work, accept a valid Task result and return a host-derived `definition_changed` signal relative to the claim-time Goal reference; the result does not automatically satisfy the revised Goal. Preserve its exact evidence and Assessment references.

Goal completion is a separate explicit decision. It requires all owned Tasks to be terminal, with any outstanding cancellation explicit, including cancellation in the same bounded batch. Record the exact pre-transition Goal revision evaluated, the guidance revision considered, the evaluation, and exact supporting references. Validate the supplied expected Goal/guidance versions so a concurrent edit cannot silently change the definition being accepted. The resulting terminal Goal revision contains that evaluation. No Task completion automatically completes a Goal or closes an external ticket.

### Failure and external effects

Expiry ends state-changing ownership; it does not erase evidence. An expired worker may append an Observation associated with its old attempt, marked late, but cannot complete, release, or renew the current Task. A successor reads prior attempts before repeating work. The database guarantees one current local claim, not exactly-once execution of external actions.

For example, a worker may create a draft PR and lose its response before recording success. Its successor searches the provider for a stable artifact marker before creating another PR. The first worker may later report the URL as late evidence. The successor can verify and reuse it.

Use a small attempt-evidence convention: stable effect key, intended target/action, provider idempotency key or artifact marker where supported, attributed outcome such as pending/unknown/confirmed, and result references. Keep the effect key across attempts. Record intent before the external request where feasible and the observed receipt promptly afterward. Intent is not proof of an effect. This convention uses existing attempt evidence and Observations; it adds no effect ledger or action broker.

Use finite automatic retry budgets, explicit backoff through `not_before`, and a blocked state after exhaustion. Configure these in the runner/worker recipe and expose prior attempt counts. The host starts no scheduler or sleeping worker. Separate working trees or runner-owned resource locks may be needed when independent Tasks edit the same checkout; Task leases alone do not serialize all external resources.

## 4. Reads, changes, and checkpoints

Assemble a bounded context pack from one short read snapshot, returning its watermark and exact included references. Include the Task, Goal, current full vault guidance, prior attempts, dependency results, and selected evidence/Assessments with omissions visible. Release the transaction before guest computation. If essential Task/Goal content plus guidance exceeds the budget, return a structured budget error; do not silently remove guidance. SQLite's read-snapshot behavior supports this design. [SQLite isolation](https://www.sqlite.org/isolation.html)

Use indexed filters, full-text search, and explicit relationship queries. Ordinary list/search cursors bind vault, epoch, filters, ordering, and position. Pagination is best effort under concurrent changes; it is not an indefinitely held historical snapshot. Keep simple retrieval counts/last-returned time outside item revisions and the semantic feed. Detailed access logs are optional. Returned-to-Python is measurable; understood, verified, and used-in-a-decision are not implied.

Semantic changes receive an ordered per-vault sequence in their mutation transaction. Capture a high-water sequence on the first page; all continuation pages scan through the same high water. With filters, advance to the last **scanned** sequence, including empty matching pages. Report whether scanning remains incomplete. A cursor binds vault, epoch, subscription, and position. Return a page next_cursor only while that fixed window is unfinished, plus an always-present checkpoint_cursor bound to the last scanned position. Only the latter is a durable acknowledgement token; using it for the next poll opens a new bounded window. Reading never acknowledges processing.

Explicit consumer checkpoints use compare-and-swap on their prior cursor. Bind the consumer to its normalized filters and processor semantic version; a new subscription or changed interpretation requires a new consumer/rescan decision. Advance only after resulting work and review facts are durable, preferably in the same local batch when coupled. Keep receipts, retrievals, lease heartbeats, repeated scan/review bookkeeping, and checkpoint updates out of the semantic feed so consumption does not wake itself indefinitely. Adding a previously absent Source–Observation association emits one source_observation discovery event, without changing the Observation revision; otherwise a source-filtered consumer could miss an old capture newly acquired through its Source. Evaluate feed filters from immutable event data/referenced versions, never current mutable rows. Resulting Observations, authored Source/Concern/guidance edits, and work changes do appear. Script catalog changes stay outside this feed in v1.

Source acquisition checkpoints are a different contract: provider-opaque progress scoped to a Source definition, stream/query, and acquisition purpose. They use CAS but have no numeric ordering assumption. Advance only after returned observations are durable; ad hoc investigation must not advance background coverage. A successful empty scan, partial scan, and failed/unavailable scan remain distinguishable. Internal storage helpers may be shared with consumer checkpoints; public meanings must stay separate. First release uses an intake owner by runner convention plus CAS/deduplication, without source leases.

Do not prune change history initially. Future expired cursors must fail with `RESYNC_REQUIRED`. Time passing alone emits no semantic event; callers need timers or bounded polling for `review_after`, lease expiry, and `not_before`.

## 5. Backup, migration, and recovery

Use SQLite's online backup API or a documented consistent snapshot operation, not a copy of the live main database that ignores its WAL. Store schema version and perform bounded transactional migrations with a backup first. [SQLite backup API](https://www.sqlite.org/backup.html)

Restore is an administrative, quiesced operation: stop relevant workers/connections, restore the consistent snapshot, rotate the instance epoch, and revoke outstanding claims/checkpoints before reopening the vault. Preserve prior ownership and origin metadata as history. Old receipts may still describe historical operations; they cannot grant live ownership after restore.

A backup cannot undo external effects that happened after its cutoff. A Task ready in the snapshot may already have created a PR later. Therefore place **every unfinished restored Goal in paused state and every unfinished restored Task in blocked state**, including previously ready work. Record host-owned recovery metadata with snapshot origin, previous state, and reconciliation reason. Terminal history remains terminal.

A work-authorized agent may inspect external state, then explicitly resume or cancel work with a nonempty reconciliation note. Both Task and owning Goal must clear their recovery condition before claiming. Frontmatter, ordinary edits, or a parent Goal's resumption cannot clear a Task's condition implicitly. Goal cancellation, like completion, requires every owned Task to be terminal and every necessary child cancellation to be explicit. This is an explicit recovery step, not a required human approval. Markdown exports follow the narrower knowledge-transfer contract in chapter 05 and do not restore operational state.
