# kaj

Context Vault is a local Rust CLI for recording evidence and coordinating work
in SQLite. Each `exec` runs a fresh Monty guest bound to a vault, actor and
mode. [Milestone results](STATUS.md) · [Implementation roadmap](ROADMAP.md) ·
[Project overview](SYSTEM.md) · [Handoff and contracts](handoff/README.md)

## Run the CLI

Install the matching Monty worker and make its `monty` executable available on
`PATH`. The runtime also accepts an absolute path in `MONTY_BINARY`.

```sh
uv tool install pydantic-monty-runtime==1.7.0
cargo build --locked --bin context-vault
target/debug/context-vault init ./busywork
target/debug/context-vault --vault ./busywork --actor reviewer --mode read exec -c 'import context; context.list_items(kind="goal")'
```

`init` succeeds quietly. The last command returns a JSON envelope with the
empty goal list for a new vault. Use `exec --file program.py --args-file args.json`
to run a guest with JSON arguments.

List saved procedures, inspect a contract, or run a read-only procedure against the selected vault.

```sh
target/debug/context-vault --vault ./busywork procedures list
target/debug/context-vault --vault ./busywork describe builtin.inbox
target/debug/context-vault --vault ./busywork --actor reviewer --mode read run builtin.inbox
```

Use `run ALIAS --args-file FILE --expected-revision N` to validate arguments
and guard against an alias update. The JSON envelope reports the resolved
revision and source hash. Use `describe save_procedure` for the guest save
signature. [Retrieval comparison and checks](STATUS.md#milestone-3--retrieval-and-procedures)

## Development

Install Fireweed 0.3.1, Rust 1.98.0, cargo-nextest 0.9.150, and Python 3.9 or
later. Fireweed uses Codex GPT-6.2 Sol for work and GPT-6.2 Astra for audits,
both with high reasoning effort. The optional OpenCode workers use
`scripts/opencode` and require `opencode` on `PATH`.

Run `fireweed doctor --no-agent` to verify the Rust setup. Before drafting a
change, run `fireweed playbook author-change`. See the
[Rust recipe](.fireweed/recipes/rust-cargo.md) for hook and module conventions.
