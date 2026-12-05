# Monty integration spike — executed

## Result

**The real Monty runtime passed all nine smoke checks on December 4, 2026.**
This is executed integration evidence, not pseudocode and not a simulated
interpreter. The runnable source is [monty_smoke.py](monty_smoke.py).

The spike is independent of `vault_core.py`. Its host data and procedure
registration are small in-memory fixtures. It establishes the feasibility of
the Monty boundary; it does not establish persistent storage, worker coordination,
or a complete MCP server.

## Tested versions

| Component | Observed version |
| --- | --- |
| Host Python | 3.12.16 |
| Host platform | Linux 6.18.64, x86-64, glibc 2.41 |
| `pydantic-monty` | 1.7.0 |
| `pydantic-monty-client` | 1.7.0 |
| `pydantic-monty-runtime` | 1.7.0 |
| Worker executable, `monty --version` | `monty-runtime 1.7.0` |

The default Python and `CODEX_PRIMARY_RUNTIME_PYTHON` resolved to the same Python
3.12.16 executable. Neither initially had Monty installed. A normal pip install
into a temporary task dependency directory succeeded. No elevated permissions,
alternate credentials, or network workarounds were needed.

The version was selected from the official
[v1.7.0 release](https://github.com/pydantic/monty/releases/tag/v1.7.0),
dated November 24, 2026. The smoke script refuses mismatched package versions.
Any version upgrade should rerun this script and the application's own contract
tests before updating the pin.

## Checks actually executed

| Check | What the assertions established | Result |
| --- | --- | --- |
| Host calls, dictionaries, metadata, print capture | Sandbox Python imported a supplied `ctx` module, created an observation through the host, received a plain dictionary, and emitted one captured print event. The host supplied identity, revision, actor, and timestamps. | Pass |
| Value copies and access telemetry | Changing the returned dictionary in sandbox memory did not mutate host data. A host read recorded the item revision and caller without changing the item's content timestamp. | Pass |
| Unknown operation | `ctx.delete_vault()` raised `AttributeError`; host items were unchanged. Type checking was deliberately skipped for this one expression to exercise the runtime boundary. | Pass |
| Metadata spoofing | An attempted `created_at` input was rejected by host argument validation before an item was created. | Pass |
| Fresh-session stored source | A source string associated with an alias, description, revision, and API version executed in a new session against existing host data. A global from the earlier session was unavailable. | Pass |
| Virtual file reads | Both `Path(...).read_text()` and `with open(...)` read a Markdown view supplied entirely from host memory. | Pass |
| Read-only enforcement | `write_text`, opening in write mode, and `unlink` were rejected by the OS callback. The virtual file remained unchanged. | Pass |
| No host-file fallback | Reading `/etc/passwd` through the virtual view raised `FileNotFoundError`; only registered `MemoryFile` content was available. | Pass |
| Runtime memory limit | A huge list request failed with `MemoryError` under the configured 20 MB allocation budget. The terminal-error session was discarded. | Pass |

The final executed run returned exit code 0 and a JSON report with
`"status": "passed"` and `"check_count": 9`. It captured:

- One stdout event containing `obs_1` followed by a newline.
- Two item access events with `event: served_to_sandbox`, item revision 1, and a
  host timestamp.
- Three successful virtual OS operations: a `Path.read_text`, an `open`, and the
  read performed through that open handle.

Retrieval telemetry here means **the host supplied data to sandbox execution**.
It does not establish that an LLM saw, read, understood, or used that data.
The host receives the final result and captured prints separately; an application
should define how it records which of those outputs reached its agent client.

## Reproduction

From this directory, a conventional isolated installation is:

```bash
python3 -m venv /tmp/ooda-monty-venv
/tmp/ooda-monty-venv/bin/python -m pip install pydantic-monty==1.7.0
/tmp/ooda-monty-venv/bin/python monty_smoke.py
```

The installation used for the recorded run was a pip `--target` installation.
That installation layout does not automatically put the worker binary on Python's
normal scripts path. The explicit worker argument resolved this:

```bash
PYTHONPATH=/workspace/scratch/86dfb8678d66/ooda-monty-deps python3 /workspace/scratch/86dfb8678d66/ooda-context-handoff/prototype/monty_smoke.py --binary-path /workspace/scratch/86dfb8678d66/ooda-monty-deps/bin/monty
```

The temporary dependency directory is not part of the handoff. Install the pinned
package in the receiving environment.

## API details established by execution

The tested construction uses the pool/session API:

```python
from pydantic_monty import ExternalModule, Monty

module = ExternalModule(
    {"read_item": read_item},
    stubs="def read_item(item_id: str) -> dict: ...\n",
)

with Monty(request_timeout=5.0) as pool:
    with pool.checkout(
        limits={
            "max_memory": 20_000_000,
            "max_feed_duration_secs": 1.0,
            "max_suspensions": 100,
        },
        type_check=True,
        type_check_stubs="item_id: str\n",
        external_modules={"ctx": module},
    ) as session:
        result = session.feed_run(
            "import ctx\nctx.read_item(item_id)",
            inputs={"item_id": "obs_1"},
        )
```

This excerpt illustrates the interface; the complete runnable host fixture and
the additional limits are in `monty_smoke.py`.

Two setup issues were observed and corrected:

1. **The `--target` worker was not found automatically.** Passing `binary_path`
   to `Monty` was sufficient. A normal virtual environment installation has the
   expected scripts location.
2. **Input values did not implicitly declare their names to the type checker.**
   The first stored-procedure run raised an unresolved-reference diagnostic for
   `item_id`. Adding `item_id: str` to `type_check_stubs` made the same procedure
   pass. Procedure parameter schemas should generate the corresponding stubs.

## Design consequences

The application can keep metadata, revisions, retrieval telemetry, validation,
and task claims in trusted host functions. Monty handles Python execution and
the explicit boundary between that execution and the host.

A file-shaped view does not require actual Markdown persistence. This test
served Markdown through Monty's OS callback from memory. The same boundary can
render database records, provided every entry point uses the same vault scope
and service authorization. The test's explicit write denial matters:
`MemoryFile` permission bits alone are not the application policy implemented
here.

Saved procedures can be source records invoked in fresh sessions. The test's
procedure dictionary demonstrates the execution path; storing and validating
those records durably remains application work. Interpreter snapshots are not
needed for this path.

The spike used ordinary host functions inside an `ExternalModule`; it did not
give the sandbox a real database connection, SQL evaluator, filesystem mount,
network client, shell, or Python evaluator on the host.

## What this does not prove

- SQLite durability, transactions, idempotency, or behavior after a lost reply.
- Task leases, simultaneous workers, stale completions, cancellation of actions,
  or integration with a real vault service.
- A live MCP transport, remote deployments, or packaged CLI installation.
- Approval or guardrail enforcement for tools called outside this application.
- Async host functions, snapshot restore, cancellation of in-flight callbacks,
  or a total request deadline around host work.
- An exhaustive sandbox security review or comprehensive filesystem emulation.
- A cap on every resource. The exercised memory check is one configured runtime
  boundary; host result sizes, database work, prints, and wall time still need
  application controls.

## Sources and version distinction

The executed behavior above is supported by the smoke script's assertions.
These official references explain the corresponding upstream interfaces:

- [Host functions and modules](https://pydantic.dev/docs/monty/concepts/host-functions/)
- [Filesystem access and virtual callbacks](https://pydantic.dev/docs/monty/concepts/filesystem/)
- [Type checking and host stubs](https://pydantic.dev/docs/monty/concepts/type-checking/)
- [Resource limits](https://pydantic.dev/docs/monty/concepts/resource-limits/)
- [Python quickstart](https://pydantic.dev/docs/monty/quickstart/python/)

This uses upstream Monty 1.7.0. It does not execute Tagore's wrapper or its pinned
Monty commit. Tagore's integration restrictions and an upstream Monty capability
must therefore be described separately.
