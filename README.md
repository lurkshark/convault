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

## Claim work and recover an interrupted call

Poll with a stable request ID and the worker's capability hints. With the
vault and matching Monty worker selected as above, run the reserved builtin
from a fresh CLI process.

```sh
cat > "$work_dir/poll.json" <<'JSON'
{"capabilities":["draft"],"request_id":"worker-a-poll-1"}
JSON
target/debug/cv run --vault "$work_dir/vault" --actor worker-a --allow read,work \
  worker.next --args "$work_dir/poll.json"
```

Inspect the execution report's `value.executable` before acting. A successful
empty poll has a null claim. Use a fresh request ID for the next poll. When a
reply is lost, retry the original poll with the same actor and arguments.
The builtin replays its receipt, checks the attempt's current ownership and
reads a context pack with a default budget of 64 KiB. The optional
`max_bytes` argument sets the budget up to 256 KiB. A failed context read
leaves the claim recoverable. Keep the token with its owner.

Before submitting a draft, record the intended provider marker as attempt
evidence. A worker restarting within its lease can recover that marker from
`open_attempt.evidence` in the context pack. After lease replacement, the
successor can find the marker under `prior_attempts`, look up the draft and
verify the URL against late evidence.
Completing the Task preserves those exact evidence refs. A separate
`finish_goal` call evaluates the Goal against a specific guidance revision.
[Interrupted draft walkthrough](evidence/m2-interrupted-action.md)

## Resume a planner

Use the provider cursor from `get_source_progress` to resume a Source scan.
Save the retrieved Observations before submitting `record_scan` with the exact
Source ref and expected progress revision. A poller that stops between those
calls can recover its captures and retry the report.

For planning, pass the consumer name, filters, processor version and Concern ID
in a JSON args file. The reserved builtin opens a fresh read-only session.

```sh
target/debug/cv run --vault "$work_dir/vault" --actor planner --allow read \
  planner.inbox --args "$work_dir/inbox.json"
```

Use the page's `next_cursor` to finish its fixed window. To acknowledge a
scanned position, pass its `checkpoint_cursor` to `put_checkpoint` with the
expected checkpoint version. A page can advance even when its item list is
empty. Use `apply_batch` to commit the intended work, review and checkpoint
together. When the policy changes how you interpret the feed, select a new
processor version and an explicit replay boundary.
[Synthetic CLI scenarios](evidence/m3-recurring-intake.md)

The [roadmap](ROADMAP.md) defines the implementation milestones and their acceptance gates.

- [Consolidated design](handoff/context-vault-design.md)
- [Scheduled coordination addendum](handoff/context-vault-coordination-addendum.md)
- [Handoff package and contracts](handoff/README.md)
- [Repository conventions](SYSTEM.md)

For development, use Rust 1.98.0, cargo-nextest 0.9.150, Python 3.9+ for the
hooks, and Fireweed 0.3.x. Run `cargo check --locked --offline --workspace` and
`fireweed check`. From a committed checkout, `fireweed doctor --no-agent`
exercises the Cargo hooks and recovery canaries in a scratch worktree.
