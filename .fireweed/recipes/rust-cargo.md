# Rust with Cargo

Use Rust 1.98.0, cargo-nextest 0.9.150, and Python 3.9 or later on PATH.
Install the Rust toolchain and nextest before running the hooks. The official
[nextest release](https://github.com/nextest-rs/nextest/releases/tag/cargo-nextest-0.9.150)
provides prebuilt binaries. The hooks use Cargo offline. Prime Cargo's cache
before verification if you add registry dependencies.

The generated workspace includes each package under `packages/*`. Keep one
Cargo package per Fireweed module. Add `/target/` to the root `.gitignore` and
commit the workspace-level `Cargo.lock` after `cargo generate-lockfile --offline`.
If you initialize with `--no-app`, add your first module before preparing the
lockfile.

In a fresh scratch worktree, the setup hook checks nextest and runs
`cargo fetch --offline` using the workspace manifests and lockfile.

Declare inter-module relationships in `SPEC.md` and add the corresponding
Cargo path dependencies when the code needs them. The boundary hook reads
`FIREWEED_BIN modules --json` and compares it with Cargo's dependency
declarations, including inactive target and optional edges. Use `src/lib.rs`
for public API definitions and keep implementation behind a private module
under `src/internal.rs` or `src/internal/`.

Write integration tests under `tests/` and name them with their spec IDs.
For example, `test_grt_001_greeting` covers `GRT-001`. Import the compiled
library by its crate name. The boundary hook inspects which files Cargo compiles directly
into integration tests and reports sources outside the module's `tests/`
directory. This source check uses the workspace's default features and host
target. Unit tests and doctests can run separately with `cargo test`.

For a fail-first eval, add the retained signature and delegate to a temporary
stub in a new disposable file. For example, in `src/lib.rs`:

```rust
mod internal;

pub fn greet(name: &str) -> String {
    internal::greet(name)
}
```

In a new `src/internal.rs`:

```rust
pub(super) fn greet(_name: &str) -> String {
    String::new()
}
```

The implementation step replaces the stub in `src/internal.rs` while keeping
the public signature in `src/lib.rs`.

After committing the initial setup, run `fireweed doctor --no-agent`. Doctor
adds two temporary crates and checks the baseline, undeclared dependency,
internal eval, failing eval, and missing spec ID canaries, plus recovery.

The runtime evals launch the Monty 1.7.0 worker. Install it with
`uv tool install pydantic-monty-runtime==1.7.0` and put its executable on
PATH or set MONTY_BINARY to its absolute path. Check `monty --version`
before running the offline hooks. Rust 1.98 is required by monty-pool 1.7.0.
