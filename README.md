# Context Vault

Context Vault is a local CLI for agents that share evidence, plan work and
recover decisions across sessions. It stores six kinds of record, exact
revisions, vault guidance and mutation receipts in SQLite. Checked Python
programs run in a fresh Monty 1.7.0 worker with the actor and grants selected
by the caller.

## Capture and replay

From the checkout, set `MONTY_BINARY` to the absolute path of a matching worker.
On a fresh Cargo cache, run `cargo fetch --locked` first.

```sh
export MONTY_BINARY=/absolute/path/to/monty
cargo build --locked --offline --bin cv
work_dir=$(mktemp -d)
target/debug/cv init --vault "$work_dir/vault"
cat > "$work_dir/input.json" <<'JSON'
{"title":"Support excerpt","captured_text":"The upload timed out.","provenance":{"origin":{"service":"desk","namespace":"demo","object_type":"ticket","external_id":"47","provider_version":"1","selector":"whole"}},"request_id":"capture-47"}
JSON
for attempt in 1 2; do
  target/debug/cv exec --vault "$work_dir/vault" --actor intake --allow read,work \
    --file handoff/examples/capture.py --args "$work_dir/input.json"
done
```

The second process returns the same item, exact ref and commit sequence with
`replayed=true`. Use `cv info --vault DIR` to inspect the vault identity,
schema version and linked SQLite settings. The runtime probe is also available
as `target/debug/cv probe "$MONTY_BINARY"`. [Milestone evidence](STATUS.md)

The [roadmap](ROADMAP.md) defines the five milestones and their acceptance gates.

- [Consolidated design](handoff/context-vault-design.md)
- [Handoff package and contracts](handoff/README.md)
- [Repository conventions](SYSTEM.md)

For development, use Rust 1.98.0, cargo-nextest 0.9.150, Python 3.9+ for the
hooks, and Fireweed 0.3.x. Run `cargo check --locked --offline --workspace` and
`fireweed check`. From a committed checkout, `fireweed doctor --no-agent`
exercises the Cargo hooks and recovery canaries in a scratch worktree.
