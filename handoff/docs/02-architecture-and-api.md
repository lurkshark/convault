# 02 — Architecture and host API

## Components

The CLI selects a vault, actor/worker label, capabilities, invocation ID, and limits. A Monty driver runs the submitted program with a small `context` host module. The module calls domain services. Those services own validation, transactions, metadata, and storage. A Markdown renderer and search index read the same records.

```mermaid
flowchart TD
    A["Agent and its external tools"] --> B["CLI invocation"]
    B --> C["Monty program"]
    C --> D["Host context API"]
    D --> E["Domain services and validation"]
    E --> F["SQLite vault"]
    E --> G["Markdown views and export"]
    B --> H["Procedure catalog"]
    H --> C
```

The agent uses external tools between CLI invocations. This application never needs their credentials. External data enters as explicit payloads and references supplied by the caller.

### Execution state

Use a fresh Monty session per `exec` or procedure invocation in the first release. Within a program, Python variables and helpers work normally. Across invocations, shared state lives in the vault, and reusable code lives in procedure records.

This intentionally narrows Tagore's session-persistence pattern. It avoids stale record objects, shared agent globals, and runtime snapshot migration becoming domain-storage requirements. A later optional REPL may be keyed by `(vault_id, worker_id, session_id)`, but cannot become the only place a task result or plan exists.

Use the current supported Monty pool API and a tested pinned version. The actual runtime spike in this package used Monty 1.7.0. Publish API stubs for type checking. Type checking improves feedback; host validation remains authoritative.

## Proposed CLI

The commands below are the target interface, not commands supplied by the spike.

```bash
context-vault init ./busywork
context-vault --vault ./busywork describe
context-vault --vault ./busywork --actor planner exec --file planner.py
context-vault --vault ./busywork --actor worker-1 run builtin.worker.next --args-file input.json
context-vault --vault ./busywork procedures list
context-vault --vault ./busywork export ./snapshot
context-vault --vault ./busywork import-plan ./snapshot --output import-plan.json
context-vault --vault ./busywork import-apply --plan import-plan.json
context-vault --vault ./busywork backup ./backup.sqlite
```

Accept code from stdin with `exec --file -`; avoid shell interpolation of agent-generated code. Support a short `-c` form for convenience. Vault paths are resolved by the host before execution. Do not default to a global “most recently used vault.” A missing or ambiguous vault is an error.

Every execution has a stable host-generated `invocation_id`, or a caller-supplied one validated by the host. Important mutations additionally require explicit request IDs. The application returns a JSON envelope on stdout; agent `print()` text is inside its `stdout` field. Diagnostic logging goes to stderr. A human-readable format can be optional.

Recommended envelope:

```json
{
  "api_version": "context-vault/0.2",
  "vault_id": "vlt_example",
  "invocation_id": "inv_example",
  "execution_status": "succeeded",
  "commit_status": "committed",
  "stdout": "...",
  "stdout_truncated": false,
  "result": null,
  "receipts": [{"request_id": "planner:episode-7:goal", "operation": "ensure_goal", "committed": true}],
  "error": null
}
```

`execution_status` is `succeeded`, `failed`, or `timed_out`. `commit_status` is `none`, `committed`, or `partial`; use `partial` when execution failed after one or more committed operations. `result` is the last expression, converted to bounded JSON-compatible values. A legitimate Python `None` becomes JSON null. Unsupported values, cyclic/deep structures, and nonfinite numbers fail with `RESULT_NOT_SERIALIZABLE`; an oversized serialized value fails with `RESULT_TOO_LARGE`. Conversion failures preserve commit status and receipts rather than silently replacing a result with null. Receipt IDs and commit/error status have a separate small control-output allowance and are never silently cut by the print budget.

A process killed before replying may produce no envelope. `get_receipt(request_id)` is the recovery mechanism. Do not infer rollback from a missing response or an empty print buffer.

## Host API principles

Expose a `context` module, imported using familiar Python syntax. An optional global-helper compatibility layer is harmless but must call the same services. All values crossing the boundary are bounded plain dictionaries, lists, strings, numbers, booleans, or null. Dates are strings; opaque IDs are strings.

The proposed signatures in `contracts/context_api.pyi` are an interface sketch. Generate the authoritative stubs and runtime validation from one contract during implementation.

### Discovery and retrieval

| Function | Responsibility |
| --- | --- |
| `describe(topic=None)` | Explain available operations, arguments, limits, and workflows, with progressive disclosure |
| `list_items(kind=None, state=None, tags=None, goal_id=None, cursor=None, limit=50)` | Return summaries and a page cursor; omit full bodies by default |
| `read_item(item_id, revision=None)` | Return a current record or an exact stored semantic revision |
| `list_revisions(item_id, cursor=None, limit=50)` | Discover the stored versions and their authorship/change summaries |
| `read_text(path, start_line=1, end_line=None)` | Render a stable virtual Markdown document or bounded line range |
| `search_text(query, kind=None, goal_id=None, cursor=None, limit=50)` | Host-side full-text search with snippets and explicit pagination |
| `changes(after=None, through=None, kinds=None, limit=100)` | Read semantic changes by sequence; never acknowledge them implicitly |
| `get_task_context(task_id, max_bytes=24000)` | Assemble task, goal, policies, attempts, dependencies, and evidence summaries |
| `get_goal_context(goal_id, max_bytes=24000)` | Assemble the goal, criteria, rationale, work progress, and evidence |
| `get_assessment_context(assessment_id, max_bytes=24000)` | Return the conclusion, uncertainty, pinned basis, and direct basis-change signals |
| `get_receipt(request_id)` | Recover a committed mutation result after an uncertain response |

`read_text` paths use a fixed vocabulary such as `/observations/obs_123.md`, `/assessments/asm_123.md`, and `/goals/gol_123.md`. IDs determine filenames, so title edits do not break links. These are virtual vault paths. They never refer to the caller's home directory or arbitrary host paths. `open()` and `pathlib` may expose the same read-only view through a custom OS callback; implement the direct helpers first.

### Creating and planning

| Function | Responsibility |
| --- | --- |
| `add_observation(...)` | Capture immutable evidence; validate source and compute its hash |
| `create_assessment(...)` | Store an attributed interpretation and explicit versioned basis links |
| `set_assessment_state(...)` | Explicitly retract or supersede an Assessment with a reason |
| `set_observation_state(...)` | Archive/restore discovery visibility while preserving captured content |
| `record_check(...)` | Record an explicit agent-reported recheck against a particular content revision |
| `ingest_trigger(...)` | Atomically capture/reuse evidence and create/reuse a source episode trigger |
| `ensure_goal(dedupe_key, ...)` | Create or return a goal by a stable business key |
| `ensure_task(goal_id, dedupe_key, ...)` | Create or return a task within a goal |
| `record_triage(...)` | Record what captures were reviewed and link/defer/dismiss/address the trigger |
| `update_item(item_id, expected_revision, patch, ...)` | Update permitted authored fields with optimistic concurrency |
| `link_items(...)` | Create a validated typed link owned by the source item |
| `set_goal_state(...)` | Pause/resume an active goal, with a reason |
| `set_task_state(...)` | Revision-checked unblock/block/cancel or explicit claim revocation, with a reason |
| `finish_goal(...)` | Explicitly assess and mark achieved/abandoned with evidence |
| `apply_batch(commands, request_id)` | Atomically apply a bounded group of local domain commands |

Every mutating function requires `request_id`. The compact table omits it for readability. `ensure_*` business-key deduplication and request replay have different purposes. If a business key already exists, return the existing record with `created=false` and a definition-match indicator; never silently overwrite it with a changed description. Use an explicit revision-checked edit to change the definition.

`ensure_task` rejects creation of new work under an achieved or abandoned goal. Replaying or returning an already existing task is still permitted as a read/no-op result. A paused goal may be planned, but its tasks are not eligible for new claims until the goal is active.

`update_item` cannot change IDs, timestamps, counters, tokens, item kind, immutable observation payloads, or workflow state. It cannot claim a task by setting a field. Task definitions may be edited only while unclaimed; the planner must release/revoke an attempt before changing its action or prerequisites.

Assessment creation and editing require `work`. `create_assessment` accepts title, conclusion, body, explicit basis references (`item_id`, `revision`), scope, uncertainty, basis_note, and optional tags. The host stores basis as `based_on` links. When editing an active Assessment, an optional `basis` patch atomically replaces those links through the same validation; authored fields and basis changes advance content revision. A nonempty basis_note is required when there are no basis links. `set_assessment_state` accepts superseded/retracted, an expected revision, and a reason; superseded also requires a different active replacement Assessment and its expected_replacement_revision. Both revisions and the successor's active state are checked in one transaction. The operation atomically records the successor's `supersedes` link and returns both updated records. It does not change dependent goals or task states. Terminal revival and editing are deferred; historical reads remain available. For retraction, replacement fields must be absent.

`link_items` accepts an optional target_revision; based_on and informed_by require an explicit version. A based_on link must originate on an active Assessment and advances content_revision; an informed_by link must target an Assessment. Assessment supersedes links are managed only by set_assessment_state, so the generic linker cannot bypass atomic lifecycle/history rules. All target versions must exist in the selected vault.

Draft 0.2 names short goal justification `rationale` and the finish_goal verdict `evaluation`. These text fields may cite Assessment records but remain usable without creating one. `ensure_goal`, `complete_task`, and `finish_goal` accept optional assessment_refs (`item_id`, `revision`) and store exact-version `informed_by` links. The caller supplies the version actually used; the host must not substitute the current revision. Do not put an Assessment ID into observation_ids.

`record_triage` accepts `linked`, `deferred`, `addressed`, `dismissed`, or `reopen`. `linked` keeps the trigger open and records the reviewed captures and existing goal associations. `reopen` explicitly reactivates a closed trigger in the same episode; a distinct episode is created through ingestion. Other dispositions map to the named trigger state. All record the rationale and reviewed captures. `link_items` records the target revision at link creation as provenance, including the motivating concern revision; current guardrails are still retrieved separately before new actions.

`set_task_state(task_id, expected_revision, state, reason, revoke_claim=False, request_id=...)` permits ready/blocked tasks to become ready, blocked, or cancelled. Moving a claimed task to any of those states requires `revoke_claim=True` and atomically closes the attempt as revoked and invalidates its token. It cannot set done or reopen a terminal task; use `complete_task` for success and a new explicitly keyed task for new work. Returning a task to ready does not bypass dependency checks.

`apply_batch` accepts a documented allowlist of domain commands and local result references, for example `{"$ref": "goal.item.id"}`. Validate reference ordering and reject cycles before writing. Cap the batch size and payload. Execute all commands, their audit entries, and the outer request receipt in one transaction. No arbitrary Python, external callbacks, nested batches, or file I/O runs inside it. Child commands have no independent request IDs or receipts; the outer request is the replay boundary. Claim/renew/release operations are excluded from general batches; completion with new observations is an allowed command. See `contracts/batch.schema.json` and `examples/complete_with_evidence.json`.

### Worker coordination

| Function | Responsibility |
| --- | --- |
| `peek_next_task(capabilities=None)` | Inspect an eligible task without acquiring it |
| `claim_next_task(capabilities=None, lease_seconds=600, request_id=...)` | Atomically select and lease one eligible task |
| `renew_claim(task_id, claim_token, lease_seconds=600, request_id=...)` | Extend a current unexpired claim |
| `release_claim(task_id, claim_token, next_state, reason, request_id=...)` | End the attempt and return the task to ready/blocked |
| `complete_task(task_id, claim_token, result, observation_ids, external_refs, request_id=...)` | Record a successful result and finish the task atomically |
| `report_attempt_evidence(task_id, attempt_id, observation, request_id=...)` | Preserve receipts/evidence even from an expired attempt, without changing ownership |

The host supplies the worker label from the invocation; it is not a free-form argument on each operation. Capability labels used for matching tasks are descriptive work capabilities, distinct from API permissions. Declaring `git` does not grant GitHub credentials or a `policy` permission.

### Policy and procedures

Concern and guardrail CRUD uses dedicated host operations under `policy`, with expected revisions on updates. `read` permits discovery/retrieval. `work` includes read plus routine observations, planning, task operations, and work-scoped procedures. A procedure's effective capabilities are the intersection of those allowed by the invocation and its declared maximum mode.

`save_procedure(alias, description, parameters, code, mode, expected_revision, request_id)` creates/updates a revisioned procedure. New procedures use `expected_revision=0`; existing ones require the current revision. Protect the `builtin.` namespace. Routine workers may create personal/vault work procedures, but cannot replace policy procedures or bundled built-ins.

The host stamps the current `api_version` when saving a procedure. Imported source retains its declared required version, which is checked before invocation. Supporting author-selected historical API versions is deferred.

`run_procedure(alias, args, expected_revision=None)` runs the selected source in a fresh Monty session with the same vault and reduced capabilities. The CLI `run` entry point is required first; calling a procedure from another procedure can be deferred. The first version rejects nested procedure execution so its resource budget and transaction semantics remain clear.

## Host permissions and errors

Permissions are checked at every host operation, including virtual filesystem callbacks, batch commands, and procedure calls. A read-mode procedure may generate retrieval telemetry while being prohibited from semantic writes.

Return stable error codes with useful fields. Suggested codes: `NOT_FOUND`, `VALIDATION_ERROR`, `REVISION_CONFLICT`, `IDEMPOTENCY_CONFLICT`, `SOURCE_VERSION_CONFLICT`, `LEASE_EXPIRED`, `CLAIM_REPLACED`, `NOT_ELIGIBLE`, `CAPABILITY_DENIED`, `BUSY`, `LIMIT_EXCEEDED`, `CURSOR_INVALID`, and `RESYNC_REQUIRED`. Include current revision/lease metadata when appropriate, without revealing another vault's data.

At the guest boundary, translate domain-service failures into the supported `RuntimeError` carrying a JSON string with `code`, `message`, and `details`. Guest code can catch that exception and parse its text; the CLI preserves the structured code for an unhandled service error. Python syntax/type errors remain runtime diagnostics rather than fabricated domain errors. Do not mix silent nulls, string error return values, and arbitrary service exceptions. `claim_next_task` returning null is a normal “no eligible task” result, not an error.

## Limits and deadlines

Recommended initial configurable limits: 256 KiB submitted program, 64 MiB guest memory, 5 seconds guest execution, 15 seconds overall invocation, 1000 host suspensions, 256 KiB printed output, 256 KiB serialized final result with nesting depth 32, 1 MiB stored body, 200 items per query page, and 100 commands/2 MiB per batch. Reserve 64 KiB for compact receipts/control fields; allow at most 128 mutating host calls per invocation and request IDs up to 128 characters. Refuse additional mutations before exceeding the control allowance. Use a bounded print collector during execution rather than accumulating unlimited output and truncating afterward. These are engineering defaults to benchmark, not claimed optimal values.

The overall deadline covers host callbacks and lock waits. Monty's execution clock alone does not cover time spent in host functions. Bound SQL operations, callback result sizes, and output collectors independently. A timed-out reply does not undo a committed host operation. Reject an oversized incoming body with a clear error; never silently clip evidence on ingestion.

Long external work occurs between invocations. A task lease duration is independent of the guest program timeout. Nothing should keep a database transaction open while a worker investigates a problem.
