# Implementation status

| Milestone | Status | Next dependency or first action |
| --- | --- | --- |
| M0. Rust and Monty | Passed | Typed callback, worker interruption and clean recovery verified on macOS arm64 |
| M1. Durable vault core | Ready to start | Initialize and reopen the local vault |
| M2. Safe worker coordination | Pending | Exact history, request receipts and atomic writes |
| M3. Recurring intake and planning | Pending | Work keys, claim ownership and explicit Goal completion |
| M4. Files, scripts, and recovery | Pending | Stable operations, bounded batches and feed checkpoints |

See the [roadmap](ROADMAP.md) for milestone assignments and the [handoff validation](handoff/reviews/VALIDATION.md) for the original fixture checks.

## M0 gate

The Rust `cv probe` executed the handoff's `roundtrip.py` against the separately installed Monty worker and printed `"roundtrip-ok"` (exit 0). A separate build of the archived host in a temporary directory passed its five original assertions against the same executable.

| Spec | Gate evidence |
| --- | --- |
| CV-001 | The checked guest imported `ctx`, used the supplied stub, and passed the UTF-8 body from bound `args` through add and read. Both returned records matched, including integer revisions, tags and nested source provenance. |
| CV-002 | Missing, relative, non-executable and incompatible worker paths failed. The version-rejection eval checked that the rejected executable never started a worker session. |
| CV-003 | A mistyped call with checking enabled failed before the first fixture callback. With checking disabled, the host raised a callback type error. Reading in the same session confirmed no record had been created. An unknown callback and a read of an existing host-only file were both denied. |
| CV-004 | Chapter 7's resource-budget checks rejected oversized source, bound arguments, an expanded result, excessive nesting, aggregate print bytes, excess callback attempts, and an infinite loop. A program exactly at its configured host limits returned the expected JSON. |
| CV-005 | Both caller interruption and a 1.5 s deadline returned `Interrupted` with the expected reason and `worker_exit_confirmed: true`. Each Unix eval observed a guest print from the live worker, checked that its PID was gone after cleanup, then completed a typed add/read in a new session where the previous global was absent. |

At implementation commit `91ba4d9`, all 24 nextest evals passed with zero skipped. Full `fireweed ci origin/main..HEAD` exited 0, including spec and history checks, module evals, boundaries and doctor canaries. The Fireweed queue was empty. [Accepted specs](packages/context-vault/SPEC.md) · [Integration evals](packages/context-vault/tests/fixture_roundtrip.rs)

Fireweed recorded fail-first evals, independent audits and passing implementation runs for all three changes. The first implementation was restored from its saved attempt after a setup commit fixed the Cargo boundary hook for registry dependencies and the macOS scratch interpreter. [Round trip](changes/archive/0001-roundtrip-monty-callback.md) · [Dispatch limits](changes/archive/0002-bound-monty-dispatch.md) · [Interruption](changes/archive/0003-interrupt-monty-session.md)

### Review follow-up

- CV-002 now caps raw version stdout at 256 bytes, discards version stderr, and terminates a rejected probe. Before the fix, a one-megabyte version banner was copied into the CLI diagnostic. The regression verifies prompt rejection with a bounded diagnostic, including when stdout stays open. [Worker startup](changes/archive/0004-bound-worker-version-response.md)
- CV-005 keeps caller interruption and deadlines active through bound input construction and final JSON conversion. Real-worker evals cover a zero deadline and interruption after the final worker reply arrives. [Invocation deadline](changes/archive/0005-honor-invocation-through-conversion.md)
- CV-006 lets a Rust caller supply add-observation and read-record operations for one invocation. The checked guest received their nested results, including an exact `u64::MAX`. Invalid calls reached neither operation, and replies exceeding the byte or depth budget failed. The adapter uses Monty 1.7.0's public value APIs. [Operation binding](changes/archive/0006-bind-fixture-operations.md) · [Integration evals](packages/context-vault/tests/support/fixture_operations.rs)

At implementation commit `35f18cc`, all 38 evals passed with zero skipped against the worker recorded below. The CLI printed `"roundtrip-ok"`. Full `fireweed ci origin/main..HEAD` passed and the queue was empty. Formatting and Clippy passed with `cargo fmt --all --check` and `cargo clippy --all-targets --offline --locked -- -D warnings`.

### Tested host and worker

| Component | Observed on 2026-12-05 |
| --- | --- |
| Platform | macOS 26.5.1 (25F80), Darwin 25.5.0, Apple arm64 |
| Rust host | context-vault 0.1.0, rustc 1.98.0 (88d9e12ae), cargo 1.98.0 (797e8a9bc), aarch64-apple-darwin |
| Host dependencies | monty-pool and monty-types 1.7.0, tokio 1.54.1, serde_json 1.0.154. The workspace Cargo.lock pins transitive dependencies. |
| Upstream | pydantic/monty v1.7.0, commit `46a2daa8a6273216bd3969d23576bfcfa998b460`. Both published host crates report this commit in their Cargo VCS metadata. |
| Worker | `/Users/joel/.local/bin/monty` resolves to `/Users/joel/.local/share/uv/tools/pydantic-monty-runtime/bin/monty`. The installed pydantic-monty-runtime 1.7.0 wheel is tagged `py3-none-macosx_11_0_arm64`. Its Mach-O executable reported `monty-runtime 1.7.0`. |
| Artifact identity | 31,656,256 bytes, SHA-256 `b3d4f60e0c1211e003d685c527c6b341baac8a209462f1bdfbb3e180644b8718`. The bytes and digest matched the installed wheel's RECORD. |
| Verification tools | Fireweed 0.3.1, cargo-nextest 0.9.150 (d225b1daf) |

### Reproduce the gate

Run from the workspace root with an absolute path to the matching worker. On a fresh Cargo cache, run `cargo fetch --locked` once before using the offline commands. The commands below use the tested installation.

```sh
export MONTY_BINARY=/Users/joel/.local/bin/monty
"$MONTY_BINARY" --version
shasum -a 256 "$MONTY_BINARY"
cargo fetch --locked --offline
cargo tree --locked --offline -p context-vault --depth 1
cargo run --locked --offline --bin cv -- probe "$MONTY_BINARY"
cargo nextest run --offline --locked --workspace
fireweed ci origin/main..HEAD
```

For the original handoff assertions, build a temporary copy so Cargo leaves the archive intact.

```sh
m0_spike=$(mktemp -d)
cp -R handoff/runtime/. "$m0_spike/"
cargo run --manifest-path "$m0_spike/Cargo.toml" --offline -- "$MONTY_BINARY"
```

The fixture is invocation-local. M1 adds database-backed operations and tests callback and database waits. Installed distribution checks across supported platforms belong to M4.
