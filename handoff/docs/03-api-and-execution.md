# 03 — API and execution contract

The guest declarations live in [contracts/context_api.pyi](../contracts/context_api.pyi). The shapes and operation semantics below complete those declarations. The repository's [usage guide](../../README.md) shows complete workflows with the installed CLI.

## 1. CLI and capability boundary

Use **cv** with the selected local vault. An invocation is bound to one vault for its entire execution. The examples assume that `plan.py` and its argument file, a worker poll argument file, and an export selection file are available locally.

    cv init --vault ./busywork
    cv exec --vault ./busywork --actor planner --allow read,work --args args.json --file plan.py
    cv run --vault ./busywork --actor worker-a --allow read,work worker.next --args claim.json
    cv info --vault ./busywork
    cv export --vault ./busywork --actor reader --allow read --args selection.json --output ./knowledge-pack
    cv backup --vault ./busywork --output ./backup.sqlite
    cv restore --vault ./busywork-restored --from ./backup.sqlite

`cv info` reports vault identity and database settings. Read guidance Markdown from a checked guest with `ctx.read_text("/guidance.md")` and the read grant. Configuration authoring uses the policy grant. Init, info, backup and restore run outside Monty. Restore requires a new destination.

All guest programs receive a JSON-like **args** value, and import the host module **ctx**. Capabilities come from the trusted invocation:

| Capability | Allowed behavior |
| --- | --- |
| read | Read items, history, guidance, scripts, permitted receipts, context, changes, and operational status. |
| work | Create/revise work and evidence, claim tasks, record scans/reviews, save scripts, acknowledge progress. |
| policy | Create/revise/pause Sources and Concerns; change vault guidance. Also requires read for inspection. |

The runner selects the set. policy does not automatically imply work. A script's declared maximum is intersected with the invocation set. Guest strings, Source instructions, and actor names cannot grant capabilities. Source and Concern state changes use policy even though their interface resembles work state changes. Checks happen in the Rust dispatcher, not merely in Python stubs.

Default execution has no real filesystem mounts, networking, subprocesses, environment access, or generic shell/SQL callback. Support only documented imports and the registered ctx module. A future read-only virtual-filesystem adapter may map the same read functions to Python file operations; it must not expose the SQLite files or writable OS paths. The first release needs the explicit file-like functions, not full Python file emulation.

## 2. Values and error envelope

Pass ordinary values across the boundary: null, booleans, signed 64-bit integers, strings, lists, and objects with string keys. Reject nonfinite numbers, bytes, arbitrary objects, oversized trees, and unexpected keys at the dispatcher. Domain timestamps are RFC 3339 UTC strings.

Every function returns an envelope:

    {"ok": true, "value": ..., "receipt": null}
    {"ok": true, "value": ..., "receipt": {
      "request_id": "...", "operation": "...", "replayed": false,
      "changed": true, "commit_seq": 17
    }}
    {"ok": false, "error": {
      "code": "REVISION_CONFLICT", "message": "...",
      "retryable": false, "details": {...}
    }, "receipt": null}

A receipt can have null commit_seq for bookkeeping or a no-op. A batch receipt also returns its affected sequence range when nonempty. A replay returns the original committed value and identifies itself as replayed; current state is obtained separately.

Domain errors are returned as envelopes. Interpreter syntax/type errors, unavailable workers, and host execution failure belong to the CLI execution envelope. Typical domain codes include VALIDATION_ERROR, NOT_FOUND, CAPABILITY_DENIED, REVISION_CONFLICT, IDEMPOTENCY_CONFLICT, WORK_KEY_CONFLICT, CAPTURE_CONFLICT, CLAIM_NOT_CURRENT, DEPENDENCY_BLOCKED, DEFINITION_CHANGED, CHECKPOINT_CONFLICT, RESYNC_REQUIRED, BUDGET_EXCEEDED, and BUSY.

The CLI separates structured output from diagnostics. Its final result includes execution ID, final expression value if any, bounded printed output, known mutation receipts, and unresolved dispatched request IDs. On interruption, distinguish:

- **committed**: a durable receipt is known;
- **not_committed**: dispatch did not occur or rollback/noncommit is positively established;
- **unknown**: dispatch occurred and outcome cannot yet be established.

An interrupted program may contain both earlier committed calls and one unknown call. Do not flatten this into an assertion that the entire program rolled back. Receipt absence at one instant does not prove that an in-flight call will never commit.

## 3. Records, references, and creation

An ItemRef is exactly {vault_id, id, revision}. An external object's provider version is provenance and is unrelated to an item's revision. Historical reads must reconstruct the named revision.

The record schema describes **returned records**, including host-owned metadata. create_item takes only authored creation fields; it cannot supply IDs, revision, actor, timestamps, body hash, result references, or a supersession pointer.

| Kind | Authored creation fields | Default / optional initial state |
| --- | --- | --- |
| source | scope object, capability_hints list | active; paused allowed |
| observation | origin optional ExternalObjectRef, source_ref optional, observed_at optional, capture_key optional | active |
| concern | source_ids list, scope object | active; paused allowed |
| assessment | basis exact refs, optional as_of | active |
| goal | concern_refs, basis | active; paused allowed |
| task | goal_id, dependencies, basis, required_capabilities, priority, optional not_before | ready; blocked allowed |

Required list/object fields can be empty where meaningful. Body templates help agents author useful content without proliferating structured prose fields. Title is required; an optional summary is only a nonauthoritative preview. Tags and related_to are bounded sets of strings/IDs; exact evidence references remain in their dedicated fields. A Source's scope is bounded JSON data with meaning explained in its body, not a query language executed by the host.

**Observation identity.** origin contains service, namespace, object_type, external_id, an optional provider_version, and selector (default "whole"). Deduplicate by those identity fields and provider version, or body hash when the provider offers no version. The selector identifies the captured representation or excerpt. Two bodies claiming the same fully versioned identity conflict. Different Sources can discover the same capture; record acquisitions separately instead of changing its original Source attribution. Source-bearing capture/report operations idempotently establish a unique Source–Observation association. A newly established association emits the discovery event described below, without revising the Observation. Without external identity, an optional caller capture_key supplies local capture identity (origin and capture_key are mutually exclusive); otherwise only request replay deduplicates the create call. The host computes body_sha256 and records capture time. observed_at is an attributed provider/event time, never a replacement for host capture time.

**Work identity.** Goal and Task creation require work_key. Goal scope is the vault; Task scope is its owning Goal. Same key and canonical original creation intent return the existing item with created=false. Different initial intent returns WORK_KEY_CONFLICT with existing_ref. Original creation intent excludes request ID and host metadata, normalizes declared sets/defaults, and includes authored content, relationships, state, and scope. Later revisions do not alter that stored creation fingerprint. A caller handles a conflicting proposed refinement by reading and revising the existing record. Work keys remain reserved after terminal completion. New Task creation requires its owning Goal to be active or paused; check this inside the creation transaction. A terminal Goal cannot acquire new unfinished children. Receipt replay or reuse of an already existing Task follows the normal idempotency rules.

create_item returns {item, ref, created, matched_by}. Every item-returning get/create/revise/state/complete/finish result includes a host-produced exact ref alongside item. matched_by is new, observation_identity, or work_key. Request replay returns its original response rather than pretending to be a new lookup of current state.

## 4. Edits and transitions

revise_item accepts a changes object restricted to title, body, summary, tags, related_to, and allowed authored fields. A supplied fields object replaces the complete authored subset for that kind; host-owned fields survive untouched. Omitted top-level keys are unchanged. Null summary clears it. Reject unknown keys.

The expected item revision is mandatory, including for a valid no-op. Observation capture content/provenance is immutable: only tags, related_to, and archive state can change. Work keys and Task ownership never change. A claimed Task freezes its operative definition and dependencies. A terminal Goal/Task freezes title, body, defining fields, and results; only tags and related_to remain editable. Assessment superseded/retracted content stays historical; use a new active Assessment for a materially new conclusion.

set_state is a single spelling with strict kind-specific behavior:

| Kind | Supported transitions |
| --- | --- |
| Source / Concern | active ↔ paused; active/paused → archived; archived is final in v1. |
| Observation | active ↔ archived; capture remains immutable. |
| Assessment | active → superseded or retracted. Superseded requires replacement_ref to a current active Assessment in the same vault with a different item ID; self-supersession is rejected. |
| Goal | active ↔ paused; active/paused → cancelled only when every owned Task is terminal. done uses finish_goal. |
| Task | ready ↔ blocked; ready/blocked → cancelled. claimed → ready/blocked/cancelled requires revoke_claim=true and closes the attempt. done uses complete_task. |

Assessment supersession changes only the old Assessment's forward superseded_by pointer. The inverse is derived. It does not revise the replacement, rewrite other records' basis, or automatically invalidate work.

Goal and Task terminal states are not reopened in v1. Follow-on work receives a new explicit work key. set_state can clear restore-reconciliation metadata only with reconcile=true, a nonempty reconciliation note, and work capability. A reconciliation may keep the same blocked/paused state while clearing the recovery hold; that metadata change is a real revision, not a no-op. Each restored Task and Goal is reconciled separately. Ordinary revise_item cannot clear that metadata.

complete_task requires current owner/token, exact expected Task revision, result_note, and exact result_refs. It appends the note under a host-created Result heading in the canonical Task body and records result references. It accepts a valid owner's result if the Goal was paused, and returns current guidance/Goal change signals. It does not assert that an external effect happened beyond the evidence supplied.

finish_goal accepts only active or paused Goals, requires exact expected Goal revision and expected_guidance_revision, all owned Tasks terminal, completion_note, and exact result_refs. The note becomes a Completion section in its canonical body. Record the pre-transition Goal ItemRef and guidance version evaluated. The caller supplies an actual acceptance evaluation, including any cancelled work; task counts alone are insufficient. This requires no separate verification object. Use an Assessment when reusable interpretation is valuable.

## 5. Work selection and context

peek_next_task is advisory. claim_next_task atomically reserves eligible work and returns null when no task qualifies. Eligibility and deterministic order are specified in chapter 04. Worker capability hints are declared skills/tool availability, not a grant of permission.

For an allocation, pass `task_ref` to claim only that exact local Task revision. Ordinary eligibility and an optional `goal_id` both apply. A stale, missing or ineligible selection returns an empty poll without falling through to another Task. Malformed and foreign refs fail validation. Use the original selector when replaying a request.

The claim value includes Task, exact Goal ref, attempt ID, owner token, expires_at, and pinned guidance version. A successful replay returns the historical attempt. Always call get_claim_status before presenting it as executable. The builtin worker.next performs this check and returns recovery_required for an expired/replaced claim.

renew_claim, release_claim, and complete_task require current ownership and an unexpired deadline. release_claim chooses ready or blocked and records a bounded reason in attempt history. get_claim_status discloses status without the secret token. report_attempt_evidence appends exact evidence refs to an attempt owned by the caller, including after expiry/replacement; late evidence never changes Task state or extends a lease.

get_context builds one bounded coherent read snapshot. Task context includes the Task, Goal, current complete guidance, claim-time refs/versions, previous attempts and evidence, dependency results, and selected linked context. It returns exact included refs, snapshot watermark, budget usage, omissions, and next-due hints. A context request for a Goal/Concern/Source uses the corresponding relevant relationships. If mandatory guidance and subject context exceed the budget, return BUDGET_EXCEEDED.

A claim and a subsequent context read are two operations. If the latter fails, recover the claim receipt or release the current claim. Do not claim another task while pretending the first claim never happened.

## 6. Intake and review bookkeeping

record_scan stores an immutable operational report: optional exact source_ref, stream key, purpose, normalized parameters, outcome complete/partial/unavailable, explicit coverage description, Observation refs, and optional diagnostic. An optional progress update contains expected_progress_revision and cursor_after. It succeeds only for compatible current Source acquisition definitions/scopes and only after the referenced Observations are durable.

For an ad hoc acquisition, source_ref may be null; stream/purpose/parameters and coverage still describe the retrieval, and progress advancement is forbidden. This records a fresh retrieval of an unchanged Observation without inventing another item kind.

A partial scan may advance to a continuation that accurately describes its completed portion, but must remain partial. Unavailable scans do not advance coverage. Empty successful scans are distinct from failures. get_source_progress returns checkpoint revision, definition binding, scope, and opaque cursor; checkpoint revision is operational CAS metadata, not a second item revision. Changes of definition need an explicit restart/backfill/boundary choice with a reason. This choice is supplied as progress_mode plus progress_note; no implicit transfer.

record_review stores a completed decision fact: exact Concern ref, considered refs, decision goals/no_action/defer, resulting Goal refs, rationale, and optional review_after. It can explicitly supersede previous review fact IDs for the same Concern, which clears their deferred reminders without mutating the historical facts. A defer decision requires review_after; goals requires at least one resulting Goal; no_action has none. Its inputs can span many Observations. Equivalent review calls with different request IDs do not create semantic feed traffic because review bookkeeping is excluded.

list_reviews can return unsuperseded due deferrals or prior decisions for a Concern/input. A fact can supersede only existing facts for the same Concern, never itself or a future fact. New policy must deliberately decide how to revisit earlier context. Do not create all possible Observation–Concern pairs or a global processed flag. A review for an old or paused Concern can record historical reasoning; it cannot claim that new current policy was applied. Creating new recurring Goals requires current active motivating Concern refs. Directly requested Goals may have no Concern refs.

changes returns semantic events up to a fixed first-page high water, using an opaque cursor bound to vault, epoch, normalized filters, and a subscription key. Its next cursor advances by scanned position even for empty matching pages. Events include item kind/ID/revision and create/update/state-change information; guidance changes use subject_type=guidance and guidance revision. Adding a previously absent Source–Observation association emits subject_type=source_observation with source_id, exact source_ref, and exact observation_ref. This event makes an existing capture discoverable to a newly associated Source without duplicating or revising it. kind=observation filters include such discovery events; source_id matches the newly associated Source. Repeating the same association emits no new event. An initial capture may produce both an item event and an association event; consumers deduplicate intended work normally.

Evaluate filters against immutable event payloads and the exact referenced revision at event time, including the association snapshot, not mutable current rows. Later edits or associations above high_water cannot change the membership of earlier pages. Current-state list/search endpoints retain their separately documented best-effort semantics. A scan is complete only when scanned_through reaches high_water. Two opaque token purposes are explicit: next_cursor continues an unfinished page within that fixed high water (null when complete); checkpoint_cursor acknowledges the last scanned position without retaining the high water and is always returned, including empty/complete pages. Passing a checkpoint_cursor to changes starts a new bounded window after that position with a newly captured high water. after_seq is accepted only when cursor is absent.

get_checkpoint/put_checkpoint address a named consumer with normalized filters and processor_version. A mismatch requires a new consumer or explicit reset reason and boundary, not silent reuse. put_checkpoint compare-and-swaps the checkpoint version and accepts only a changes checkpoint_cursor, never a page-continuation token. get_checkpoint returns that stored resume token as cursor. It never fetches or processes inputs. Save output/work and review facts before acknowledgement, preferably in apply_batch. Source provider cursors are a separate API and cannot be substituted here.

## 7. Saved scripts and bounded batches

save_script stores alias, description, code, expected_revision (0 for creation), optional args_schema, and max_capabilities. It requires work; the declared maximum cannot exceed the saving invocation's capabilities. Builtin aliases are reserved and versioned by the application. Script edits require compare-and-swap. read_script/list_scripts expose source and version.

The CLI run command validates arguments, intersects the script ceiling with invocation capabilities, and invokes the exact inline execution path in a fresh session. The program can import ctx, but cannot invoke another saved script, open another vault, or start an interpreter. Store revisioned source; do not persist Monty heaps. Script catalog changes stay outside the item/guidance semantic feed in v1; a runner resolves and records the selected script revision at each invocation. Maximums limit scripts, and never authorize a caller that lacks a capability.

The saved-script catalog includes three builtins.

- **worker.next**: claim, verify current ownership, and return bounded context or explicit recovery information. Revision 2 accepts an optional `task_ref` in the poll arguments. Revision 1 accepts the original unscoped arguments.
- **planner.inbox**: retrieve a bounded change page, current Concern/guidance, and relevant existing review/work context without acknowledging progress.
- **coordinator.brief** composes bounded Source coverage, Goal work, and Concern and review reads with a read ceiling. See [its arguments and response](08-coordination-brief.md).

The planner builtin has read maximum. worker.next has read/work maximum and requires a new request ID for each genuinely new poll.

apply_batch accepts at most 50 declared commands / 512 KiB validated payload. Allowed commands: create_item, revise_item, set_state, complete_task, finish_goal, report_attempt_evidence, record_scan, record_review, put_checkpoint. No arbitrary Python, nested batches, claim/renew/release, script execution, or external action. Apply one outer request ID and one transaction.

Each command has an optional distinct alias. Later command arguments can use an exact marker object {"$result": "alias", "path": ["item", "id"]} to select an earlier command's value. Markers are recognized only in typed identifier/ref argument positions; literal body text and arbitrary Source scope data are never interpolated. Path traversal is bounded to returned object/list structure. Referencing an ItemRef requires a complete reference from an earlier result, not manufacturing a guessed revision. Reject forward references, unknown aliases, extra marker keys, and wrong result types.

All standalone operation validations apply inside a batch. A dependent command's expected revision is the revision produced earlier in the transaction; captured references identify the actual revision used. The outer receipt contains ordered child values and the complete affected sequence range. Child commands do not require or allow request_id. Any failed child rolls back every child and the receipt.

## 8. Read/query surfaces and limits

list_items supports kind, state, tags_all, goal_id, source_id, external service/namespace/object identity, work_key, and related_to. source_id matches the original capture Source or any recorded acquisition Source; it is not limited to the immutable original source_ref. get_item returns current or exact historical revision. lookup_work resolves a Goal key or a Task key within goal_id. list_links returns validated inbound/outbound structured relationships. search_text supplies bounded lexical excerpts with filters and explicit truncation.

File-like reads expose /sources, /observations, /concerns, /assessments, /goals, /tasks, /guidance.md, /scripts, and /history. list_paths, read_text, and search_text never mutate files. Ordinary pagination is best effort under concurrent changes; the change feed is the durable incremental mechanism.

Initial configurable maxima:

| Resource | Default | Maximum |
| --- | --- | --- |
| list page | 50 records | 200 records |
| context response | 64 KiB | 256 KiB |
| text read | 200 lines / 32 KiB | 1,000 lines / 128 KiB |
| authored item body | — | 256 KiB UTF-8 |
| canonical guidance | — | 32 KiB UTF-8 |
| execution output | 128 KiB | 512 KiB |
| host calls per execution | 100 | 1,000 |
| batch | — | 50 operations / 512 KiB |
| lease | 10 minutes | 1 minute–60 minutes |

Configure interpreter memory/instruction/wall limits, host callback deadlines, SQLite busy budget, and decoded-value budgets separately. Exact runtime limit fields follow the pinned Monty version. These are starting product defaults to measure, not claimed optimal settings. Truncation always carries an omission flag or continuation; no silent "complete" response after a limit.

Retrieval counts measure content materialized to the caller, not reasoning or verification. Count each unique exact revision at most once per host response; listing only IDs does not count. Update counters outside item revisions and semantic feed. Counter write failure does not turn a successful read into a semantic mutation failure; diagnostics can record it.
