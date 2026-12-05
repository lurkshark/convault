# Install and operate Context Vault

## Source install

Use the source revision you intend to install. The installer builds `context-vault`
from that tree with Rust 1.98.0 and its `Cargo.lock`, then installs the native
`pydantic-monty-runtime` 1.7.0 worker. On macOS, have Rustup, the Xcode Command
Line Tools, `uv`, and `python3` available on `PATH`. Cargo and `uv` can use
their local caches when running offline.

From the source tree, install both executables into the same prefix.

```sh
prefix="$HOME/.local/context-vault"
sh packages/app/src/internal/operations/install.sh "$prefix"
export PATH="$prefix/bin:$PATH"
unset MONTY_BINARY
monty --version
```

The worker should report `monty-runtime 1.7.0`. The installed CLI discovers
`monty` on `PATH` from any working directory when `MONTY_BINARY` is unset.

Verified on macOS 26.5.1 arm64 (Apple Silicon). The retained install check
installs into a fresh prefix, runs from a temporary working directory with
only that prefix's `bin` on `PATH`, and runs the original M1 Sentry planner,
worker, and assessment scenarios with the real worker. To repeat the check
from the source tree, run this test.

```sh
cargo test --locked -p app --test operate_portable_vaults \
  test_app_010_runs_the_original_sentry_suite_from_a_clean_install -- --nocapture
```

## Export, review, and apply

Pass `--vault DIRECTORY --actor LABEL --mode read|work|policy` before each
vault-bound command. The actor label supplies attribution. Read mode can
export, back up, or review an import. Apply requires `work` or `policy`.

```sh
context-vault --vault ./source --actor operator --mode read export ./bundle
context-vault init ./destination
context-vault --vault ./destination --actor operator --mode read \
  import-plan ./bundle --output ./review.json
context-vault --vault ./destination --actor operator --mode work \
  import-apply --plan ./review.json
```

Review the entries, revision mappings, and conflicts in the saved JSON before
applying. The plan records the bundle's absolute path, the destination vault
and change-log epoch, and the reviewed file hashes and policy choice. Save a new
plan after editing the bundle or to resolve a stale review. An existing output
file is rejected. Portability commands return one JSON envelope. An apply
rejected with `IMPORT_REJECTED` lists provider codes and subjects at
`error.details.conflicts`. `IMPORT_INPUT_CHANGED` identifies the changed
file at `error.details.path`. An exact apply retry under the same actor can
recover the earlier result, with `replayed` set in its receipt.

Foreign concerns, guardrails, and policy-mode procedures are staged by
default and left out of the applied vault. To adopt them, create a new plan
with `--adopt-policy` in policy mode and apply it in policy mode.

```sh
context-vault --vault ./destination --actor operator --mode policy \
  import-plan ./bundle --output ./adopt.json --adopt-policy
context-vault --vault ./destination --actor operator --mode policy \
  import-apply --plan ./adopt.json
```

Same-vault edits preserve unrelated live claims and the change-log epoch.
In a new vault, formerly claimed work is blocked for review. Inspect its task
context, move the task to `ready` after reconciliation, and have a worker
acquire a fresh claim. Imported procedures are saved as definitions. Invoke one
explicitly with `context-vault --vault DIRECTORY --actor LABEL --mode MODE run ALIAS`.

## Backup and restore

```sh
context-vault --vault ./source --actor operator --mode read backup ./snapshot.sqlite3
context-vault restore ./snapshot.sqlite3 ./recovered
```

Use a new backup file and a restore directory that does not yet exist. The
backup includes committed database changes, including committed WAL data.
Restore keeps the vault ID and history, starts a fresh change-log epoch,
clears consumer checkpoints, and revokes claims from the snapshot. Select
the restored directory in subsequent commands, restart consumers from fresh
cursors, and review blocked work before issuing new claims. Opening a
supported legacy vault through the CLI migrates it and saves the prior
database as `vault.pre-migration.sqlite3`.
