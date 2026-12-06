# Context Vault

Context Vault is a local CLI for agents that share evidence, plan work and
recover decisions across sessions. It stores six kinds of record, exact
revisions, vault guidance and mutation receipts in SQLite. Checked Python
programs run in a fresh Monty 1.7.0 worker with the actor and grants selected
by the caller.

## Install the CLI and worker

Build from the locked workspace with Rust 1.98.0. Wheel installation uses
`uv` and Python 3.11 or later. The source installer puts
`cv` and the pinned Monty 1.7.0 worker in the same prefix. Use a fresh prefix with no `bin` directory. The release checks
cover macOS arm64 and Debian Linux arm64.

```sh
install_dir=$(mktemp -d)
sh packages/context-vault/src/internal/install.sh "$install_dir"
"$install_dir/bin/cv" doctor
```

`cv doctor` reports the linked SQLite version and the resolved worker's
version and SHA-256. `cv exec` and `cv run` use `--worker` first,
then `MONTY_BINARY`, then `monty` beside the installed `cv` executable.
The two overrides take absolute paths. An invalid override is an error.
Pass a matching absolute worker path as the installer's second argument
to use a native binary you already have.

## Read files and run saved scripts

Use checked `ctx.read_text` with `/index.md`, `/guidance.md` or stable item
paths such as `/observations/<id>.md`. To read exact history, use an ItemRef
or `/history/<id>/<revision>.md`. Pass `next_cursor` as `cursor` on the
same read to continue a long document. `ctx.list_paths` accepts patterns
such as `/observations/*`. `ctx.search_text` finds a literal phrase, with
optional kind filtering. Both lookups report whether another page remains.

Save a named script with `ctx.save_script` and work grant. Use expected
revision 0 for creation and the current revision for an update. Set
`max_capabilities` to the grants the script needs. To invoke a saved
revision, supply the alias and a JSON file with arguments. The caller's
grants and the script ceiling both apply. Use `--revision N` to select
an exact stored revision. Each resolved execution reports the alias and
revision. An optional object argument schema accepts named properties,
required fields, arrays, and plain scalar types.

```sh
cv run evidence.compare --vault "$work_dir/vault" --actor reader --allow read \
  --args "$work_dir/lookup.json"
```

## Run scheduled coordination

Use the [coordinator runbook and worker prompt](packages/context-vault/src/internal/scheduled_coordination/RUNBOOK.md)
with an external runner that owns the cadence, provider tools and worker
allocations. The runbook includes a portable CLI invocation and a
deterministic demonstration of one bounded cycle and later recovery.
[M6 results](STATUS.md#m6-gate)

## Transfer knowledge or recover a vault

`cv export` takes a selection of exact local references and writes a
Markdown pack with hashes and reference coverage. `cv ingest` reads one
file under an explicit local root and applies the selected operation with
the caller's grant. Transfer commands reject duplicate JSON members, and
ingestion reads files within the selected root. Use observation mode to keep an exported Task as
historical content. You can explicitly adopt Source or Concern text or set
guidance with policy grant. The file carries no local identity or authority.
A Python file saved through script mode runs only on explicit invocation.

Pass exact ItemRefs under `items` in the export args file. Set
`history_budget` to choose the maximum number of additional exact
revisions. A `guidance_revision` and `scripts` array of alias and revision
pairs can include configuration source.

```sh
cv export --vault "$work_dir/vault" --actor reader --allow read \
  --args "$work_dir/selection.json" --output "$work_dir/knowledge"
cv ingest --vault "$work_dir/destination" --actor importer --allow work \
  --root "$work_dir/knowledge" --file history/ITEM_ID/REVISION.md \
  --operation observation --args "$work_dir/capture-args.json"
```

For Observation ingestion the args file supplies `title`, `request_id`
and normal Observation `fields`. The selected file supplies the body.
Use `cv backup` and `cv restore` for operational recovery.

```sh
cv backup --vault "$work_dir/vault" --output "$work_dir/backup.sqlite3"
cv restore --vault "$work_dir/recovered" --from "$work_dir/backup.sqlite3"
```

Stop the workers that will use the restored vault before switching them to
the new destination. Restore keeps exact history and rotates the epoch.
Restart consumers with fresh feed cursors. Inspect the paused Goals, blocked
Tasks and prior attempts before accepting new work. Use work-authorized
`ctx.set_state` with the current revision, `reconcile=True` and a
nonempty reconciliation note. Reconcile each Task and its Goal separately
after verifying relevant provider state.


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
For a Task-specific allocation, pass its exact pre-claim `task_ref` in the
poll arguments with `worker.next` revision 2. If the Task changes or becomes
ineligible before the claim, the poll returns empty.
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

## Read a coordination brief

Run the saved brief with the runner's selected Source streams, actual worker
profiles and review cutoff in `brief.json`.

```sh
cv run --vault "$work_dir/vault" --actor coordinator --allow read \
  coordinator.brief --args brief.json
```

The brief returns full guidance, Source coverage, active Goal and Concern
candidates, per-profile queue previews, and independent continuations.
Revalidate the referenced Goal and Task state before acting.
[Arguments, response fields and pagination](handoff/docs/08-coordination-brief.md)

The [roadmap](ROADMAP.md) defines the implementation milestones and their acceptance gates.

- [Consolidated design](handoff/context-vault-design.md)
- [Scheduled coordination addendum](handoff/context-vault-coordination-addendum.md)
- [Handoff package and contracts](handoff/README.md)
- [Repository conventions](SYSTEM.md)

For development, use Rust 1.98.0, cargo-nextest 0.9.150, Python 3.9+ for the
hooks, and Fireweed 0.3.x. Run `cargo check --locked --offline --workspace` and
`fireweed check`. From a committed checkout, `fireweed doctor --no-agent`
exercises the Cargo hooks and recovery canaries in a scratch worktree.
