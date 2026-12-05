# Context Vault

Context Vault is a local CLI for agents that share evidence, plan work and
recover decisions across sessions. The current CLI provides the M0 runtime
probe. It runs a typed Python fixture through a Rust host and a matching
Monty 1.7.0 subprocess.

With the worker installed, run the probe from the checkout. On a fresh Cargo
cache, `cargo fetch --locked` downloads the pinned dependencies.

```sh
cargo run --locked --offline --bin cv -- probe /absolute/path/to/monty
```

A successful probe prints `"roundtrip-ok"`. The milestone record gives the
tested worker path, artifact hash and full gate commands. [M0 evidence](STATUS.md#m0-gate)

The [roadmap](ROADMAP.md) defines the five milestones and their acceptance gates.

- [Consolidated design](handoff/context-vault-design.md)
- [Handoff package and contracts](handoff/README.md)
- [Repository conventions](SYSTEM.md)

For development, use Rust 1.98.0, cargo-nextest 0.9.150, Python 3.9+ for the
hooks, and Fireweed 0.3.x. Run `cargo check --locked --offline --workspace` and
`fireweed check`. From a committed checkout, `fireweed doctor --no-agent`
exercises the Cargo hooks and recovery canaries in a scratch worktree.
