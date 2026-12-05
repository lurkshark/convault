# kaj

This repository contains the Rust scaffold for Context Vault. See the
[project overview](SYSTEM.md) and the [implementation handoff](handoff/README.md).

Install Fireweed 0.3.1, Rust 1.96.1, cargo-nextest 0.9.150, and Python 3.9 or
later. Fireweed uses Codex GPT-6.2 Sol for work and GPT-6.2 Astra for audits,
both with high reasoning effort. The optional OpenCode workers use
`scripts/opencode` and require `opencode` on `PATH`.

Run `fireweed doctor --no-agent` to verify the Rust setup. Before drafting the
first change, run `fireweed playbook author-change`. See the
[Rust recipe](.fireweed/recipes/rust-cargo.md) for hook and module conventions.
