# Context Vault

Context Vault is a local CLI for agents that share evidence, plan work and
recover decisions across sessions. It stores six kinds of record, exact
revisions, vault guidance and mutation receipts in SQLite. Checked Python
programs run in a fresh Monty 1.7.0 worker with the actor and grants selected
by the caller.

## Set up an agent

From the shell the agent will use, start with `cv --help` and
`cv help setup`. The installed guide walks through a scratch-vault
check and the persistent vault path, actor and grants to give the agent.
Use `cv help ctx` for the checked Python API and
`cv COMMAND --help` for individual commands.

## Install the CLI and worker

### Homebrew

After the first tagged release, install from the Convault tap on Apple
Silicon (macOS 15 or later) or arm64 Linux (glibc 2.35 or later).

```sh
brew tap lurkshark/tap
brew trust --formula lurkshark/tap/convault  # Homebrew 6 or later
brew install lurkshark/tap/convault
env -u MONTY_BINARY cv doctor
```

On Homebrew versions without `brew trust`, skip that command. Homebrew bottles
include the native `cv` and its matching Monty worker. To upgrade, run
`brew update` and `brew upgrade lurkshark/tap/convault`.
See the [release setup](.github/HOMEBREW.md) for maintainer instructions.

### Build from source

The source installer builds `cv` from the workspace lockfile and installs it
alongside the Monty 1.7.0 worker. The release checks cover macOS arm64 and
Debian Linux arm64. [Platform and release evidence](STATUS.md#m4-gate)

- Install Rust 1.98.0 with `rustup toolchain install 1.98.0 --profile minimal`
  if needed. The bundled SQLite build needs a C compiler and linker. Use the
  Xcode Command Line Tools on macOS or `build-essential` on Debian.
  [Rustup installation](https://rust-lang.org/tools/install/)
- For the default worker install, install `uv` and make Python 3.11 or later
  discoverable by `uv`. Check with `uv python find '>=3.11'` and use
  `uv python install 3.11` if an interpreter is needed.
  [uv installation](https://docs.astral.sh/uv/getting-started/installation/)
- The first install downloads Cargo dependencies and the pinned
  `pydantic-monty-runtime==1.7.0` wheel unless they are already cached.

If you need a checkout, run `git clone https://github.com/lurkshark/convault.git`
and `cd convault`. From the checkout root, choose a writable prefix without an
existing `bin` entry. Use a new prefix for another installation.

```sh
install_dir="$HOME/.local/context-vault"
sh packages/convault/src/internal/install.sh "$install_dir"
export PATH="$install_dir/bin:$PATH"
env -u MONTY_BINARY cv doctor
```

Add the installed `bin` directory to your shell startup file to keep `cv`
on `PATH` in new terminals. If you already have a matching native worker,
pass its absolute path as the installer's second argument. That install
path needs only the Rust and C build tools.

### Check worker resolution

`cv doctor` reports the CLI version and build target, linked SQLite version,
and the resolved worker's path, version and SHA-256. It can run from any
directory. `cv doctor`, `cv exec` and `cv run` select the first configured
worker in this order.

1. The absolute path passed to `--worker`.
2. The absolute path in `MONTY_BINARY`.
3. The `monty` binary beside the resolved `cv` executable.

An invalid override stops worker resolution. If `env -u MONTY_BINARY cv
doctor` succeeds while `cv doctor` fails, update or unset `MONTY_BINARY`.
For `WORKER_NOT_FOUND`, check the selected path. For `WORKER_MISMATCH`,
select a worker that reports `monty-runtime 1.7.0`.

## Initialize a vault

Choose a persistent local directory for your own data. `cv init` creates
`vault.sqlite3` there or reopens an existing vault. `cv info` prints the
vault ID, instance epoch, schema version and effective SQLite settings.
Both commands run without a Monty worker.

```sh
vault_dir="$HOME/.local/share/context-vault/default"
cv init --vault "$vault_dir"
cv info --vault "$vault_dir"
```

Each invocation selects its vault with `--vault`. For checked programs,
`--actor` identifies the caller and `--allow` supplies its grants. Use
`read` for inspection, `work` for work and evidence mutations, and
`policy` for editing Sources, Concerns and vault guidance. A fresh vault
starts with empty guidance at revision 1. Use `ctx.revise_guidance` with
the policy grant to set instructions shared by agents in that vault.
[CLI and capability contract](handoff/docs/03-api-and-execution.md#1-cli-and-capability-boundary)

## Capture and replay

From the checkout root, use the installed CLI to capture a synthetic
Observation twice against a scratch vault. The later CLI examples use
the same scratch directory in `work_dir`.

```sh
work_dir=$(mktemp -d)
cv init --vault "$work_dir/vault"
cat > "$work_dir/input.json" <<'JSON'
{
  "title": "Support excerpt",
  "captured_text": "The upload timed out.",
  "provenance": {
    "origin": {
      "service": "desk",
      "namespace": "demo",
      "object_type": "ticket",
      "external_id": "47",
      "provider_version": "1",
      "selector": "whole"
    }
  },
  "request_id": "capture-47"
}
JSON
for attempt in 1 2; do
  cv exec --vault "$work_dir/vault" --actor intake --allow read,work \
    --file handoff/examples/capture.py --args "$work_dir/input.json"
done
```

On the second execution, the same actor, request ID and arguments return
the original item, exact ref and commit sequence with `replayed` set to
`true`. [Capture and replay evidence](STATUS.md#m1-gate)

## Read files and run saved scripts

Use checked `ctx.read_text` with `/index.md`, `/guidance.md` or stable item
paths such as `/observations/<id>.md`. To read exact history, use an ItemRef
or `/history/<id>/<revision>.md`. Pass `next_cursor` as `cursor` on the
same read to continue a long document. `ctx.list_paths` accepts patterns
such as `/observations/*`. `ctx.search_text` finds a literal phrase, with
optional kind filtering. Both lookups report whether another page remains.

Save a named script with `ctx.save_script` and the work grant. Use expected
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

Use the [coordinator runbook and worker prompt](packages/convault/src/internal/scheduled_coordination/RUNBOOK.md)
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
Use `cv backup` and `cv restore` for operational recovery. Convault opens
and restores vaults with the current SQLite schema version.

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

## Claim work and recover an interrupted call

Poll the vault with a stable request ID and the worker's capability hints.
The scratch vault from the capture example has no Tasks, so this poll
returns an empty claim.

```sh
cat > "$work_dir/poll.json" <<'JSON'
{"capabilities":["draft"],"request_id":"worker-a-poll-1"}
JSON
cv run worker.next --vault "$work_dir/vault" --actor worker-a --allow read,work \
  --args "$work_dir/poll.json"
```

Inspect the execution report's `value.executable` before acting. A successful
empty poll has `value.claim.value` set to `null`. Use a fresh request ID for
the next poll. When a reply is lost, retry the original poll with the same
actor and arguments.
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
cv run planner.inbox --vault "$work_dir/vault" --actor planner --allow read \
  --args "$work_dir/inbox.json"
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

## Development setup

Use the pinned Rust toolchain and put cargo-nextest 0.9.150, Python 3.9 or
later, and Fireweed 0.3.x on `PATH` for the repository checks. The
[Cargo recipe](.fireweed/recipes/rust-cargo.md) covers nextest and the
Fireweed hooks. In a fresh checkout, fetch the locked dependencies before
running the offline checks. Set `MONTY_BINARY` so the workspace-built
test binaries can use the worker installed above.

```sh
cargo fetch --locked
export MONTY_BINARY="$install_dir/bin/monty"
cargo check --locked --offline --workspace
cargo nextest run --locked --offline --workspace
fireweed check
```

From a committed checkout, `fireweed doctor --no-agent` exercises the Cargo
hooks and recovery canaries in a scratch worktree. Run
`cv probe "$MONTY_BINARY"` to check the Rust-to-Monty callback round trip
with the installed CLI.

## Project references

- [Roadmap and milestone acceptance gates](ROADMAP.md)
- [Consolidated design](handoff/context-vault-design.md)
- [Scheduled coordination addendum](handoff/context-vault-coordination-addendum.md)
- [Handoff package and contracts](handoff/README.md)
- [Repository conventions](SYSTEM.md)
