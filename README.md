# Context Vault

Context Vault is a local CLI design for agents that share evidence, plan work
and recover decisions across sessions. This repository contains the Rust 0.4
handoff, a Cargo workspace configured for Fireweed, and the implementation plan.

Start with the [M0 goal](ROADMAP.md#m0-rust-and-monty). The [roadmap](ROADMAP.md)
defines the module boundaries, five milestone prompts and their acceptance gates.
[STATUS.md](STATUS.md) tracks which gates have passed.

- [Consolidated design](handoff/context-vault-design.md)
- [Handoff package and contracts](handoff/README.md)
- [Repository conventions](SYSTEM.md)

For development, use Rust 1.98.0, cargo-nextest 0.9.150, Python 3.9+ for the
hooks, and Fireweed 0.3.x. Run `cargo check --locked --offline --workspace` and
`fireweed check`. From a committed checkout, `fireweed doctor --no-agent`
exercises the Cargo hooks and recovery canaries in a scratch worktree.
