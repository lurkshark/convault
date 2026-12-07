# Rust implementation and Monty runtime boundary

## Decision

Implement the CLI, domain rules, SQLite persistence, metadata, worker coordination, and Monty host callbacks in **Rust**. Keep embedded Python as the small scripting language exposed to agents through Monty. Python is not the host implementation or a required production service.

Use `monty-pool` to run a separately packaged `monty` worker executable. This is Monty's recommended Rust interface for untrusted guest code; its in-process `monty` crate is a different embedding choice with a different crash boundary. This choice is consistent with a local CLI: each CLI process can create a small local pool, execute a script, and exit. A persistent daemon is not required for correctness. [Rust integration guide](https://pydantic.dev/docs/monty/quickstart/rust/)

One execution selects one vault before the guest starts. The guest cannot switch vaults, open the database file, acquire arbitrary host capabilities, or invoke external MCP tools. The calling agent uses its own tools to acquire material, then passes observations to this application. Sources describe that acquisition process; they are not runtime plugins that gain network authority.

## Keep the implementation small

Start with one Rust package containing a reusable library and the CLI binary. Use internal modules to separate responsibilities; split crates only when the implementation benefits from it.

| Module | Responsibility |
| --- | --- |
| Domain | Six record kinds, revisions, validation, task state transitions, deduplication, guidance updates, and typed command results |
| SQLite storage | Current schema, indexes, short transactions, atomic claims, idempotency receipts, historical revision access, and event metadata |
| Runtime adapter | Plain-value conversion, `ctx` imports, stub delivery, suspension dispatch, limits, and worker lifecycle |
| CLI | Vault selection, caller/session context, stdin and JSON argument handling, stable output, exit codes |
| Scripts | Named Python source, description, parameters, and script revision; execution through the same runtime adapter |
| Interchange | Narrow Markdown ingestion/export and backup/restore commands defined by the storage contract |

The domain service must not depend on Monty types. Convert `MontyObject` into bounded domain inputs at the adapter, call the same domain methods used by the CLI, then encode the result. This makes the persistence and coordination rules testable without an interpreter. It also permits a later alternate interface without maintaining separate business rules.

Use a supported SQLite Rust binding with a verified bundled SQLite build. Apply the storage chapter's requirement for a WAL-race-fixed SQLite release or documented backport; checking the Rust crate version alone is insufficient. Record the actual SQLite version in build diagnostics. This chapter does not select an unverified Rust binding version.

## Concrete upstream baseline

The checked baseline is Monty **1.7.0**, released 2026-11-24, with tag `v1.7.0` resolved to commit `46a2daa8a6273216bd3969d23576bfcfa998b460`. Its workspace declares Rust edition **2024**, minimum Rust **1.98**, and exact internal Monty version pins. Use exact matching `monty-pool`, `monty-types`, and worker versions; do not combine an older Tagore dependency revision with current Monty API examples without a deliberate compatibility exercise. [Release](https://github.com/pydantic/monty/releases/tag/v1.7.0) · [Pinned manifest](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/Cargo.toml)

The accompanying `runtime` directory pins the two Monty host crates to `=1.7.0`. It does not contain a fabricated lockfile or a locally verified Rust toolchain pin. Resolve dependencies on the first implementation machine, compile, record the actual toolchain, and commit `Cargo.lock`. A declared upstream minimum and a tested application toolchain are separate facts.

## Host module and event dispatch

Expose one host module, `ctx`. Use regular Python dictionaries, lists, strings, integers, booleans, and `None` at the product boundary. Convert IDs, timestamps, record kinds, and statuses to stable plain representations. Do not expose database handles, Rust objects, custom lazy records, executable source objects, or arbitrary Python object graphs as product data.

The pinned Rust API provides `MontyObject` constructors and `ObjectRef` accessors, including a host module constructor. `NamedValues` binds explicit input globals and `CallArgs` exposes callback arguments. Stay on these public APIs rather than `monty_types::unstable`. [Pinned boundary-value source](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-types/src/object.rs)

The adapter's dispatch is narrow:

| Runtime event | Application handling |
| --- | --- |
| Module import | Return the host-created `ctx` module only for the registered module name; deny unregistered host imports |
| Import-stub request | Supply the matching `ctx.pyi`; do not search arbitrary host paths for stubs |
| Function call | Match a registered API method, validate positional and keyword arguments, authorize the operation, and invoke the domain service |
| OS request | Serve only an explicitly implemented virtual-file operation; otherwise deny it |
| Undefined name | Return undefined; do not turn arbitrary names into additional host capabilities |
| Completion | Convert and cap the result, finish the checkout, and return the CLI response |

`Checkout::feed` yields a `TurnEvent`; function and OS calls are answered with `Checkout::resume`, while name lookup uses `resume_name_lookup`. Host module stubs arrive through the `import_stubs` OS request. The adapter can therefore implement imports and callbacks without mounting real files. [Pinned checkout API](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-pool/src/checkout.rs) · [Pinned OS request definitions](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-types/src/os.rs)

For file familiarity, implement the agreed record-path and Markdown operations over the domain service. A virtual path names a record; it is not a path to the SQLite file or a directory that the guest can edit. Do not use writable host filesystem mounts as an alternate mutation route. The same validation, expected revision, lease, and metadata rules must apply regardless of whether an agent uses record-oriented or file-like helpers.

## Fresh executions and named scripts

Each inline execution or saved-script invocation gets a fresh checkout and a snapshot of invocation inputs. Guest code may mutate its own copies without changing the host's retained invocation metadata. Resolve the saved script's current source and revision before execution, and record which source revision ran. Bind its parameters as values rather than interpolating them into Python source. Declare those inputs to the type checker; importing `ctx` does not implicitly declare `args` or other globals.

Keep the saved artifact to Python source plus small metadata. Do not persist a Python heap or Monty snapshot as the vault, a task continuation, or a script's hidden state. Durable state belongs in explicit domain records and operation receipts. A retry begins with current vault data and the prior operation's identity where idempotency requires it.

The first version needs synchronous host callbacks. Async external functions, resumable remote sessions, remote workers, and arbitrary Python dependency installation add no value to this local context-management boundary. Leave those features unexposed.

## Transactions and failure behavior

Validate inputs and operate on SQLite inside short domain transactions. Never keep a SQLite write transaction open while the guest runs, waits on a callback, or performs reasoning. A host callback may apply an explicit bounded batch atomically; sequential callbacks are separate operations unless the public contract explicitly says otherwise. A later Python error does not roll back already committed callbacks.

Stamp canonical IDs, timestamps, actor identity, record revisions, and receipt metadata in Rust. The guest clock and supplied body text cannot choose these values. Retrieval logging is host metadata, and a read must not silently revise a record's content. Task ownership and fence validation are checked by the domain service on every operation that requires them.

This boundary makes a common failure manageable: the database commit can succeed and the worker, CLI, or caller can lose the reply. Retry with the same operation key and retrieve the stored outcome. Do not replay a complete script automatically after a transport error; it may have committed several independent callbacks already. The domain idempotency contract, not interpreter replay, determines what can safely repeat.

## Bounds and authority

Monty is a language sandbox. A subprocess adds crash isolation, but does not by itself constitute an OS container or prevent a compromised process from using its operating-system identity. Host callbacks run with host authority and remain part of the trusted implementation. [Security model](https://pydantic.dev/docs/monty/concepts/security/)

Apply explicit limits at both sides of the boundary. Guest execution has memory, execution-duration, recursion, suspension, and sleep budgets. The pool needs finite checkout and protocol-turn deadlines and a bounded decode budget. Application code additionally needs an invocation deadline covering host work, bounded SQL waits and result counts, conversion-depth and byte limits, source-size limits, and bounded returned/printed text. Monty's execution clock pauses while host calls run, so a guest execution budget alone cannot bound callback latency. [Resource limits](https://pydantic.dev/docs/monty/concepts/resource-limits/) · [Pinned pool configuration](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-pool/src/lib.rs)

Run blocking SQLite work on a bounded blocking path with database busy and progress controls. A Tokio timeout around a synchronous blocking callback does not interrupt that callback. Before returning a timeout to the caller, attempt to establish whether a mutation committed and preserve every known idempotency receipt. If a dispatched outcome cannot be established, return commit_status=unknown and its stable request identity; do not infer noncommit from a missing receipt. A cancelled or limit-failed guest checkout is discarded; do not continue executing its Python state.

The application supplies the current vault guidance to agents through ordinary context retrieval and task pickup. It enforces its own record, guidance, task, and script operations. It does not claim to stop an agent from posting through a separate Slack tool. Source text, observation bodies, imported Markdown, and script descriptions remain data; they do not acquire authority to rewrite guidance or expand the runtime's callback allowlist.

## Worker packaging

Ship a matching `monty` binary alongside the Rust application, or require an explicitly configured absolute worker path with a startup compatibility check. A Rust executable linked against `monty-pool` is not a complete deployment on its own. Resolve the packaged worker independently of the current working directory, and record its version and artifact hash in release metadata.

The pinned `monty-runtime` package produces the `monty` binary and supports a worker build without its default standalone CLI feature. A release build can therefore use `cargo build --locked --release -p monty-runtime --no-default-features` from the recorded upstream commit. There is no need to ship a CPython host service or install Python dependencies into the guest. Test this packaging path on each supported operating system. [Pinned runtime manifest](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-runtime/Cargo.toml)

For the initial CLI, one worker per invocation is a reasonable starting point. If startup cost later matters, measure clean checkout reuse before adding a daemon. SQLite coordinates separate CLI processes; an in-memory interpreter pool does not coordinate task ownership across them.

## Validation actually performed and next gate

This handoff verified current primary documentation and the pinned Rust source signatures. The already available Monty executable reported `monty-runtime 1.7.0`. This environment has no `rustc`, `cargo`, or `rustup` on PATH or in the standard toolchain locations checked. **The included Rust code has not been compiled or executed.** It must not be reported as a successful Rust prototype.

The next implementation gate is deliberately small: build and execute `runtime/src/main.rs` against the pinned worker. Its fixture asserts a host module import and stub, declared inputs, nested plain records, fresh invocations, host validation even with type checking disabled, and denied filesystem access. Correct any compilation or API assumptions revealed by that run before implementing the full adapter. Then connect the domain service and execute the concurrency, idempotency, and revision scenarios in the acceptance plan.

Historical Python-hosted Monty experiments, if retained elsewhere as research notes, establish only the behavior they actually exercised. They are not Rust build evidence and are not the implementation scaffold for this package.
