# Rust / Monty boundary spike

**Status: source-reviewed compile target; not compiled or executed.** This folder is a small implementation starting point, not a working context-vault application. It has no database, task leasing, public product API, or persistence. Its five printed `PASS` lines are the intended assertions for the first real Rust run; they are not results obtained during this handoff.

The code uses Rust `monty-pool` subprocess workers and `monty-types` boundary values. It does not embed CPython or launch Python to implement the Rust host. Python appears only as Monty guest source and `.pyi` declarations.

## Verified inputs

Checked on 2026-12-05:

| Item | Evidence |
| --- | --- |
| Monty release | GitHub release `v1.7.0`, published 2026-11-24 |
| Exact upstream commit | `46a2daa8a6273216bd3969d23576bfcfa998b460`, resolved from the `v1.7.0` tag |
| Declared Rust minimum | `rust-version = "1.98"` in that commit's workspace manifest |
| Edition | Rust 2024 in the same manifest |
| Boundary dependencies | Exact `monty-pool = "=1.7.0"` and `monty-types = "=1.7.0"`, following upstream's lockstep policy |
| Existing worker binary | `/workspace/scratch/86dfb8678d66/ooda-monty-deps/bin/monty --version` exited 0 and printed `monty-runtime 1.7.0` |
| Rust compiler and package manager | `rustc --version` and `cargo --version` both exited 127: command not found |
| Standard preinstalled locations | No `rustup`, `rustc`, or `cargo` on PATH, and no toolchain in `/root/.cargo/bin`, `/home/agent/.cargo/bin`, `/opt/rust/bin`, or `/usr/local/cargo/bin` |

No Rust toolchain was installed. No Rust build, Cargo dependency resolution, formatter, or executable test was run. An exact Rust toolchain file and `Cargo.lock` are deliberately absent: the verified upstream minimum is not a locally tested toolchain pin, and no lockfile has been resolved.

## Files

- `Cargo.toml`: small host crate with exact Monty pins.
- `src/main.rs`: source-reviewed pool driver and in-memory fixture callbacks.
- `scripts/roundtrip.py`: representative guest use of declared inputs and plain records.
- `scripts/ctx_fixture.pyi`: fixture-only module declarations.
- `SOURCE_PINS.json`: machine-readable provenance and verification status.

The `ctx.fixture_*` functions are deliberately named outside the product API. Replace the fixture with the domain service after this boundary is compiled and validated. Do not copy the fixture's fixed ID, fixed timestamp, single mutable record, or lack of idempotency into the product.

## First build and run

On a machine with a Rust toolchain satisfying the verified minimum, build a matching Monty worker from the pinned source. Run the following commands from an upstream Monty checkout at the recorded commit:

```bash
git checkout 46a2daa8a6273216bd3969d23576bfcfa998b460
cargo build --locked --release -p monty-runtime --no-default-features
```

The output binary is `target/release/monty` (`monty.exe` on Windows). The pinned runtime manifest defines the binary name and allows the standalone CLI feature to be omitted for a subprocess-only worker. The host package still needs this separate executable. Do not substitute a CPython worker that happens to speak a compatible protocol.

From this `runtime` directory, resolve and build the small host:

```bash
cargo generate-lockfile
cargo check --locked
cargo run --locked -- /absolute/path/to/monty
```

Record the actual `rustc --version`, dependency lockfile, worker hash, platform, and results. Commit the resulting lockfile after a successful build. `tokio = "1"` is an intentional unresolved dependency range until that first resolution. Do not describe this package as reproducible from source before its Rust build has succeeded and the lockfile is recorded.

## What the executable is intended to check

1. Import the host `ctx` module, provide its `.pyi` through the `import_stubs` suspension, bind a real `args` dictionary, and round-trip a nested record through two callbacks.
2. Start a fresh checkout for each invocation; a Python global from one invocation is unavailable to the next.
3. Reject a mistyped call before the host callback runs when type checking is enabled.
4. Reject the same bad argument in the host callback with type checking disabled. The type checker is not the validation boundary.
5. Refuse a filesystem read when no host filesystem mount or OS fallback is configured.

The driver uses finite execution, suspension, memory, checkout, protocol-turn, and overall invocation budgets. It discards errored checkouts; a timeout reports whether subprocess exit was confirmed. These are integration assertions to execute, not evidence of a complete application security review. The real host must also bound callback work, database waits, record conversions, and output bytes.

## Primary sources

- [Rust integration guide](https://pydantic.dev/docs/monty/quickstart/rust/)
- [Release v1.7.0](https://github.com/pydantic/monty/releases/tag/v1.7.0)
- [Pinned workspace manifest](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/Cargo.toml)
- [Pinned pool configuration](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-pool/src/lib.rs)
- [Pinned checkout, events, and resume API](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-pool/src/checkout.rs)
- [Pinned boundary values](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-types/src/object.rs)
- [Pinned OS call names and arguments](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-types/src/os.rs)
- [Pinned runtime packaging manifest](https://github.com/pydantic/monty/blob/46a2daa8a6273216bd3969d23576bfcfa998b460/crates/monty-runtime/Cargo.toml)
