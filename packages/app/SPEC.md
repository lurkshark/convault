---
depends_on:
    - runtime
    - vault
id_prefix: APP
interface:
    - src/lib.rs
    - src/bin/context-vault.rs
    - Cargo.toml
name: app
---

# app

## Specs

### APP-001
The CLI MUST initialize explicitly and execute Python with the selected vault, actor, mode and args. A work process can capture an Observation and an independent read process can recover it. Emit one JSON envelope with vault and invocation identity, execution status, result, captured stdout and error. Failures exit nonzero with a distinguishable code. Read-mode writes, cross-vault reads and exec against an uninitialized directory fail.

### APP-002
Independent CLI planners MUST converge on one goal and task when racing different request IDs for one business key. Recover a lost successful response using the same actor, reject changed arguments, and show a mismatched definition without changing the saved work. Verify repeated and reopened episodes, shared and split goals and separate capture selectors.

### APP-003
Two eligible CLI workers racing for one task MUST observe exactly one live claim. Return its brief with criteria, guardrails, evidence and attempts. Reject a wrong token. Record a synthetic tool result and complete the task. From a third process show the done task under an active goal with unmet criteria until an explicit evaluation records the outcome.

### APP-004
Across CLI invocations a supported Assessment created before any goal MUST be reusable by multiple work records. Resolve its exact basis after editing a supporting record, and verify intervening reads preserve the edit revision and freshness. Demonstrate a clearly labeled unsupported hypothesis, rejection of unexplained empty basis and distinct active competing interpretations. Show the isolated second vault and enforcement of policy permissions.

### APP-005
Every exec envelope MUST include commit_status (none, committed, partial) and compact receipts containing operation, request_id and committed status. When a second ordinary call fails or result serialization or timeout fails after a write, report the earlier commit and permit receipt recovery by a fresh process.

### APP-006
Across CLI processes a discarded completion reply MUST replay its original result and changed arguments conflict. Run the supplied completion batch with a stale token, observe unchanged evidence, feed, owner and missing receipt, then complete it successfully. Page filtered changes through identical commit timestamps and an empty matching page while new events arrive. An interrupted planner resumes from its explicitly acknowledged cursor while reads leave the feed quiet. Preserve the explicit evaluation with the external episode still open.

### APP-007
Independent CLI processes MUST run a saved read procedure twice with validated args and fresh globals, discover and describe it, and expose resolved revision and hash. Verify read ceilings and lower-privilege callers, including direct, batch and virtual-write denial, traversal and cross-vault isolation. Exercise the supplied guest examples through production services.

### APP-008
On the same support task corpus, structured queries and bounded Markdown reads MUST answer the same historical evidence question. Compare evidence IDs, returned bytes and host calls from the two real runs. Acquire the task with builtin.worker.next, verify its no-post guardrail and save a support-response draft citing the evidence. Prove a post-claim brief failure is recoverable in a fresh process.

## Decisions

- execute-local-program: An execution against an uninitialized directory reports `VAULT_NOT_INITIALIZED` in its JSON envelope, with a generated invocation ID and `vault_id` set to null.

- execute-local-program: Successful initialization is quiet. Initialization failures write diagnostics to stderr, and executions write one JSON envelope to stdout.

- execute-local-program: Exit status 2 identifies invalid CLI arguments or unreadable or malformed execution inputs. A guest timeout uses status 124 and `timed_out` in the envelope, while other failures use status 1.

- execute-local-program: The guest receives an empty `args` object by default. An args file must contain a JSON object and is bounded by the runtime's default memory budget. Python source is capped at 256 KiB.

- recover-cli-execution: Report replay identity on each receipt using the boolean replayed field. The caller can inspect that field after losing an earlier response while the historical result stays identical.

- compare-retrieval-paths: `run ALIAS` accepts its JSON object through `--args-file FILE` and its current-revision guard through `--expected-revision REVISION`.

- compare-retrieval-paths: CLI invocation envelopes expose the runtime's resolved procedures and counters under `metadata.procedures`, `metadata.host_calls`, `metadata.returned_bytes`, and `metadata.result_bytes`. The runtime invocation ID occupies the existing top-level `invocation_id` field.
