---
depends_on:
    - vault
    - views
id_prefix: RUN
interface:
    - src/lib.rs
    - Cargo.toml
name: runtime
---

# runtime

## Specs

### RUN-001
A fresh Monty session MUST support import context, injected args, and the v0.2 add_observation, read_item and get_receipt signatures in handoff/contracts/context_api.pyi. Host results must cross as plain Python values. Accept supported positional and keyword arguments and reject unknown, duplicate or missing arguments before any mutation. Source cannot supply host metadata, change vault or enlarge the caller's capabilities. Map structured vault failures to stable error codes.

### RUN-002
Each invocation MUST start with fresh Python globals. The host captures guest print output separately from the last expression and converts supported JSON values without losing types. Only explicitly supplied host operations are callable. Apply bounded memory, host calls and execution time to guest computation. Subsequent invocations can read committed data through the bound vault.

### RUN-003
Monty programs MUST be able to use the implemented planner, worker, policy and brief calls with their v0.2 guest signatures. Pass the invocation's authority, actual actor and selected vault on every call. Convert the complete result, including pinned links and attempt evidence. Preserve distinguishable host failures and capture prints. The supplied sentry_planner.py must run unchanged with a concern_id in args.

### RUN-004
Current and exact-revision task and goal reads MUST expose the saved execution or evaluation fields in the v0.2 payload. A replay and its receipt MUST return the same guest-visible record as the original operation, including when the task has since completed. Public task records expose only the claim summary. The successful claimant receives the token in its claim result.

### RUN-005
Guest callers MUST be able to perform the M2 history, lease, state, Assessment, batch, filtered changes, due reviews and checkpoint operations with their selected vault, actor and mode. Preserve pinned results on replay and receipt reads. Supply a replay indicator separately from the historical result and a way to read current live ownership. A catchable RuntimeError carries JSON code, message and details for domain errors. Unhandled domain failures retain their specific code.

### RUN-006
Execution success and failure MUST retain ordered compact references to committed mutations, including successful replay, independently of guest output. Capture each commit before converting its host result. Distinguish no commits, successful execution with commits, and failed or timed out execution after commits. Bound stdout, serialized result size/depth, mutation count and wall time including callbacks and SQLite lock waits. Reject work that cannot fit the receipt allowance before mutation. Preserve prior receipts on guest, resource, timeout and serialization errors.

## Decisions

- run-observation-session: An explicit `MONTY_BINARY` takes precedence over `PATH`, including when the selected executable is missing or mismatched. The runtime reports `WORKER_MISSING` or `WORKER_VERSION_MISMATCH` at construction.

- run-observation-session: Rust callers pass host-selected limits for memory, host calls and guest execution time. Exhaustion reports `LIMIT_EXCEEDED` with `details.resource` set to `memory`, `host_calls` or `time`.

- run-observation-session: Guest call signature errors use `GUEST_ERROR`. Missing items and missing revisions use `NOT_FOUND` with `details.item_id` and, for a missing revision, `details.revision`; captured stdout remains available on an execution error.

- run-observation-session: Guest results without a faithful JSON representation report `RESULT_NOT_SERIALIZABLE`. Captured stdout, retained vault diagnostics and conversion of the final result share a host-side budget of `max_memory_bytes`.

- resume-guest-work: `Runtime::execute_with_receipts` returns an `ExecutionReport` with the guest result or error, a `CommitStatus` of `None`, `Committed` or `Partial`, and the vault's ordered `CommitReceipt` values. The existing `execute` method and `Limits` shape remain available.

- resume-guest-work: `context.was_replayed()` reports the last successful mutation's replay flag in the current invocation and returns `None` before any mutation succeeds. `context.read_live_claim(task_id)`, `context.read_state_reason(item_id, revision=None)` and `context.get_consumer_checkpoint(consumer_id)` expose the corresponding vault reads.

- resume-guest-work: `context.list_deferred_triggers(*, due_at=None, cursor=None, limit=50)` uses an optional UTC RFC 3339 cutoff on the first page and defaults to host time. A continuation cursor retains that cutoff for calls that omit `due_at`.

- resume-guest-work: Both execution entry points apply the existing time limit to overall invocation wall time. The runtime uses 256 KiB each for stdout and compact JSON result bytes, a result nesting depth of 32, at most 128 mutating calls and a separate 64 KiB receipt allowance measured on compact JSON references.

- resume-guest-work: A serialized result over its size limit reports `RESULT_TOO_LARGE`. Stdout and mutation or receipt budget exhaustion report `LIMIT_EXCEEDED` with `details.resource` set to `stdout`, `mutations` or `receipts`. A vault lock wait that expires first reports `BUSY`, and a stale checkpoint expectation reports `CHECKPOINT_CONFLICT` with the consumer ID and both cursor positions.
