# SQLite semantics spike

This small, runnable reference demonstrates proposed transaction and worker-claim
semantics. It is **not a production implementation or a Monty interpreter**.
It uses Python's standard library only and never performs external actions.

## Run

From the handoff directory:

```sh
python3 prototype/test_vault_core.py
```

The tests use temporary databases and remove them. Expiry tests inject a clock;
the race test starts two independent processes/connections and synchronizes their
claim attempts with a barrier. No sleeps or third-party packages are needed.

## Contract demonstrated

- Each vault is a SQLite database in WAL mode. Connections must use the same host
  and a suitable local filesystem. Writes use short `BEGIN IMMEDIATE` transactions.
- Each mutation is atomic; arbitrary sequences of Python calls are not one transaction.
- Successful requests are recorded atomically with their result. Repeating a
  `request_id` with the same operation and canonical JSON payload returns that
  historical result. Reusing it for a different payload raises `RequestConflict`.
  Failed requests roll back and do not reserve the ID. A new polling attempt needs
  a new ID, including after a previously successful `task: null` response.
- A replayed claim receipt can describe an expired or replaced lease. Its receipt
  is evidence of the earlier claim, not proof of current authority; renew with a
  new request ID before resuming external work after an uncertain delay.
- Goal `dedupe_key` identifies one work episode and rejects conflicting creation
  payloads. A new episode needs a new key. Observations deduplicate by
  `(source_key, source_revision, capture_selector)`, with selector `full` by default.
  Distinct excerpts can share a source revision. Repeats compare an exact captured-body
  SHA-256, not title/task decoration; conflicting bytes raise `DedupeConflict`.
  Deduplicated observations retain their original title and association in this spike.
- `revision` changes on domain edits and workflow transitions. `content_updated_at`
  changes only on content edits. Renewal changes only the attempt's lease deadline,
  co-located on the task row here; it changes no item revision, timestamp, or feed event.
  Retrieval count/timestamp are in a separate table.
  They count literal `read_item` calls, not proven model attention or verification.
- Goals start `active`; `paused`, `achieved`, and `abandoned` goals prevent new claims.
  Pausing permits existing claims to renew/complete; completion returns `goal_paused`.
  Terminal goals reject completion. Open tasks must finish or be explicitly cancelled
  before a goal becomes achieved/abandoned.
  Tasks start `ready` or `blocked`. Claiming produces `claimed`; completion produces
  `done`. An explicit cancellation invalidates a live claim. This spike does not
  define a complete production lifecycle or automatically resolve blocked tasks.
- Claims default to 600 seconds and have a random token and expiry; equality is expired.
  Selection and assignment are atomic. Expired claims may be replaced. Renewal
  and completion require the current token, a live lease, and a nonterminal goal.
- Completion inserts a result observation and closes the task atomically. A stale
  token causes the staged observation, event, and receipt to roll back. Independent
  `add_observation(..., task_id=..., attempt_token=...)` can retain late evidence from
  an old attempt without granting it authority to complete the task.
- `changes_since` uses ordered sequence cursors scoped to a vault, not timestamps.
  Its cursor advances only when the caller saves the returned `next_cursor`.
  Retrievals and idempotent receipt replay do not emit domain changes.

`create_goal`, `create_task`, `add_observation`, `update_body`, and `set_state` return
`{"item": record}`. `claim_next_task` and `renew_claim` return `{"task": record_or_null}`
(`renew_claim` never returns null). `complete` returns `task`, `observation`, `goal_paused`.
These names and shapes are only this spike's API; the handoff's production contract
may wrap them in a code-mode interface.

## Scope and limits

There are no Monty sessions, triggers, concerns, guardrails, procedures, search,
Markdown import/export, migrations, dependency graph, attempt-history table,
retention, or backup restoration protocol. Observation links are deliberately
limited to one task/goal; a production edge model can attach existing evidence to
multiple tasks without changing its source identity. Input validation is minimal.
The connection is owned by one caller; it is not shared between threads. Raw
records include lease tokens and worker names are caller-supplied: these are
concurrency checks, not authenticated identities or per-worker access controls.

One current lease does **not** imply exactly-once external actions. A stale process
can still act through its own external credentials. This program only rejects its
invalid vault transitions. Historical receipts are retained indefinitely here.
Clock skew/backward jumps and cursor epochs after backup restoration require a
production policy. This prototype makes no security or production-readiness claim.

Test environment: Python 3.12.16, SQLite 3.53.1. SQLite's official WAL documentation
reports a concurrent WAL-reset fix in 3.51.3 and designated earlier backports;
use a maintained, patched SQLite runtime when implementing the actual tool.
See <https://www.sqlite.org/wal.html> and <https://www.sqlite.org/lang_transaction.html>.
