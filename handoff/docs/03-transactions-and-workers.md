# 03 — Transactions, concurrency, and worker protocol

## Persistence model

Use one SQLite database per vault on a local filesystem. Separate connections/processes are supported. Enable foreign keys on each connection. Use WAL with a maintained SQLite build, bounded busy waits/retries, and short write transactions. No network filesystem or multi-machine direct database access is in scope.

Recommended logical tables:

| Table | Purpose |
| --- | --- |
| `vault_meta` | Stable vault ID, database instance/epoch, schema version |
| `items` | Current common envelope, typed payload, state, semantic/content revisions |
| `item_revisions` | Immutable snapshots or patches for semantic history |
| `links` | Indexed typed relations with validated endpoints |
| `source_captures` | Source identity/version and capture deduplication |
| `trigger_episodes` | Unique source identity + episode key; triage information |
| `goal_keys`, `task_keys` | Unique business keys for repeat planning |
| `task_attempts` | Attempt number, owner, token, deadline, outcome, external references |
| `requests` | Request ID, actor, operation, canonical payload hash, committed response |
| `changes` | Append-only semantic change sequence written with each mutation |
| `retrievals` | Deduplicated per-invocation content materialization telemetry |
| `check_reports` | Explicit check outcomes tied to a content revision and supporting evidence |
| `procedures`, `procedure_revisions` | Alias, description, input schema, source, mode, version |
| `consumer_checkpoints` | Explicit per-consumer change cursor |
| Search index | Rebuildable full-text index; not an independent authority |

This is a logical model. The implementation can combine tables where constraints remain clear. Current tables are authoritative; full event sourcing is unnecessary. Store opaque JSON payloads only where it does not prevent enforcing task dependencies, unique source identities, or claims.

## Transaction boundaries

Each semantic API operation commits its current-state changes, history, change entries, and request receipt together. `apply_batch` extends that boundary to a bounded set of local commands. Ordinary calls within one Python program are separate transactions.

Example:

```python
context.add_observation(..., request_id="investigate:log-1")
context.ensure_task(..., request_id="investigate:followup")
raise ValueError("later computation failed")
```

Both completed operations remain committed. The caller sees partial execution and can retrieve their receipts. Do not replay the whole script with newly generated request IDs after an uncertain outcome.

A coupled operation, such as inserting a result observation and completing a task, must use the bounded batch or the purpose-built completion operation. If the token check fails, none of the coupled changes are committed. A stale worker who wants to preserve a late receipt must use the separate evidence-reporting operation.

## Idempotency

For each important mutation, require a caller-stable request ID. Scope the unique key to `(vault_id, actor_id, request_id)`; store operation name and a canonical hash of all semantic arguments. Canonicalization uses a documented stable JSON encoding after validation, with sorted object keys; lists remain ordered unless the operation explicitly defines them as sets.

Retries and `get_receipt` use the same actor label as the original invocation. A different label has a different request namespace and is not a way to recover that actor's original operation through the ordinary guest API.

Inside the write transaction:

1. Look for a successful receipt with that key.
2. If found with the same operation/hash, return its original result without another mutation.
3. If found with a different operation/hash, fail with `IDEMPOTENCY_CONFLICT`.
4. Otherwise perform the operation and save its receipt atomically.

Check for receipt replay before rejecting a now-expired claim. A completion that succeeded earlier must still be recoverable after its lease is gone. A replayed claim receipt returns the original attempt; it does not grant a new lease. Include a replay indicator and enough information to check whether that original attempt is still current before external work begins.

Only successful mutations and intentional successful no-ops need durable receipts in the MVP. Validation errors can be retried after fixing the request, but a previously successful key must never be repurposed. Keep successful receipts for the life of the vault initially; future retention needs an explicit dedupe horizon.

Business dedupe is additional: repeated planner invocations with different request IDs and the same goal key return one goal. Recommended keys derive from a concern ID plus source episode or an explicitly chosen work grouping. Closed goals continue to reserve their keys; a genuinely new episode uses a new key.

## Claiming work

`peek_next_task` is advisory. `claim_next_task` is the primitive used by a worker procedure.

Inside `BEGIN IMMEDIATE` or an equivalent atomic write transaction:

1. Find eligible tasks: owning goal active; task ready or its prior claim expired; all dependencies done; `not_before` passed; requested capabilities satisfy the task hints.
2. Order by explicit task priority, then creation sequence, then stable ID. Keep the first scheduler deterministic.
3. Retire an expired attempt as `expired` if applicable.
4. Create a new attempt number and cryptographically random opaque token, record the worker and deadline, and set task state to claimed.
5. Commit the task, attempt, change event, and request receipt together.

Return task/goal references, attempt ID/number, token, expiration, current guardrail revisions, and previous attempt summaries. Make clear when prior external effects may need reconciliation. Use a configurable default ten-minute lease, with an initial allowed range such as 30 seconds to one hour. Do not make a worker hold a transaction for the duration of that lease.

A deadline is checked using the host clock at mutation time. For local-process portability, persist an absolute deadline. Clock jumps can affect when an expiry is recognized; they cannot let an old token overwrite an already replaced token. Document this limitation rather than claiming a wall-clock lease is a distributed fencing system.

### Renewal and completion

Renewal and completion require the task to be claimed, the token and owner to match, and the deadline to be strictly later than the current host time. At equality it has expired. Renewal extends from the operation's current time. An expired claim cannot be revived through renewal.

Completion records the successful attempt result and sets the task to done. The request receipt and any explicitly coupled result observations are in the same transaction. Check that the goal has not become terminal and the task has not been cancelled. A paused goal prevents new claims but permits an already-owned worker to record completed work; pausing alone is not revocation of external work already underway. Return a guidance flag that the goal is paused. Use explicit cancellation/revocation when the planner intends to stop an outstanding attempt.

Keep task action/dependency edits prohibited while claimed. Record the goal content revision and guidance revisions supplied at claim time in the attempt. If the goal definition changed meanwhile, preserve the result and flag it for reassessment; do not silently treat it as proof of the revised goal. This avoids throwing away evidence after a legitimate external action.

Finishing a goal is separate and requires the acceptance-criteria evaluation. All its nonterminal tasks must first be explicitly completed or cancelled, including any cancellation in the same atomic batch. A goal completion does not call any external provider.

## Failure, expiry, and late evidence

A worker can release its claim to ready with a retry explanation or to blocked with an unresolved requirement. It can set a bounded `not_before` for a later retry. Attempts remain in history.

After expiry another worker may receive the task. The previous worker can no longer renew, release, or complete it. It can still submit a late observation associated with its old attempt. That report is marked late and has no authority over current task state.

Example:

1. Worker A creates a draft PR and loses its local response before recording it.
2. A's lease expires; worker B claims the task and sees the unfinished attempt.
3. A reports the PR URL as late evidence; its completion call remains rejected.
4. B checks the repository/provider and the evidence, reuses the existing PR, and records its own verified result.

The database guarantees **one current claim**, not exactly-once execution of external actions. A stale worker might still hold external credentials and make requests. Workers must reconcile earlier attempts before repeating actions with uncertain outcomes, and use provider idempotency or stable artifact markers where available. The context tool cannot enforce these behaviors in unrelated tools.

## Worker procedure

1. Claim one task atomically; if none is eligible, report idle and return.
2. Retrieve its context, including full current guardrails and previous attempt outcomes.
3. Reconcile any uncertain prior external effects.
4. Execute through the worker's own tools, adding observations as useful.
5. Before consequential external actions, recheck current guidance and ownership. This improves cooperation but cannot close every external race.
6. Renew before expiry when work continues.
7. Record external references promptly. Finish the task with a result/evidence summary, or release/block it with a reason.
8. Let a planner evaluate goal acceptance separately.

No internal scheduler, worker launcher, or sleep loop is required. The caller invokes this procedure when it wants work. A future runner can repeatedly invoke it without changing the claim contract.

## Change feed and checkpoints

Use a monotonically increasing per-vault sequence written in the same transaction as semantic changes. A cursor contains vault ID, change-log epoch, and sequence. Opaque encoding is fine; validate all three on use.

For pagination, capture a high-water sequence at the first request and return it as `through`. Subsequent pages scan after the previous position through that same high-water mark. With filters, `next_cursor` advances to the last **scanned** sequence, not just the last returned matching event. An empty filtered page can still advance. `has_more` says whether the bounded scan remains incomplete.

Reading changes does not mark them processed. An explicit checkpoint command is part of the same local batch as the planner's resulting changes, or is written after them. A crash before checkpointing may cause replay; business keys and request IDs make this safe. Never advance a checkpoint before the effects it acknowledges are durable.

Retrievals and ordinary lease heartbeats are excluded from the semantic change feed. Otherwise a context-reading agent could wake itself forever. Claim acquisition, release, expiry replacement, completion, policy edits, and authored-content edits are semantic changes.

Do not prune the feed initially. If retention is later added, an expired cursor must produce `RESYNC_REQUIRED`, not silently skip changes. Creating a new vault from an exported snapshot creates a new vault instance/epoch. A revision-checked import into an existing vault preserves its epoch and unrelated claims. Restoring a backup through the supported restore command rotates the epoch and invalidates outstanding claims/checkpoints; preserve the old values as history.

## Backup and migration

Use SQLite's backup API or another documented consistent snapshot operation. Do not copy only a live `.sqlite` file while ignoring its WAL. Record schema version and migrate transactionally with a backup first. Exported Markdown is a portable content/work snapshot; it is not an operational backup of attempts, request receipts, or live ownership.

References for SQLite transaction, WAL, and backup behavior are in the research document. The semantic spike's tests are useful evidence for the transaction pattern; they do not replace production tests around the CLI, Monty driver, migration, and interruption paths.
