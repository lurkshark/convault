# Implementation status

| Milestone | Status | Next dependency or first action |
| --- | --- | --- |
| M0. Rust and Monty | Passed | Typed callback, worker interruption and clean recovery verified on macOS arm64 |
| M1. Durable vault core | Passed | Replayed a lost capture, recovered exact history, and verified identity and revision races across processes |
| M2. Safe worker coordination | Passed | Raced CLI claims, recovered an interrupted draft, and evaluated its Goal against exact evidence |
| M3. Recurring intake and planning | Passed | Recovered intake and feed positions and completed both synthetic CLI scenarios |
| M4. Files, scripts, and recovery | Ready to start | Add bounded file views and saved scripts to the stable operations |

See the [roadmap](ROADMAP.md) for milestone assignments and the [handoff validation](handoff/reviews/VALIDATION.md) for the original fixture checks.

## M3 gate

Each scenario initialized a local SQLite vault and launched a new checked Monty
session through `cv exec` or `cv run` for each step. The races released two
independent processes at the same host callback. The provider data and draft
artifacts are synthetic.

| Scenario or check | Evidence |
| --- | --- |
| Sentry investigation, planner convergence, worker contention, explicit Goal evaluation and later provider update | [Sentry run](evidence/m3-recurring-intake.md#sentry-investigation) |
| Support request and follow-up, separate Concern priorities, delivered response draft | [Support run](evidence/m3-recurring-intake.md#support-response) |
| Restart after capture, opaque cursor CAS, partial and unavailable scans, definition rebinding | [Intake run](evidence/m3-recurring-intake.md#restartable-intake) · [CV-027 evals](packages/context-vault/tests/support/source_scans.rs) |
| Exact Assessment basis, competing interpretations, retained supersession and retraction history | [Sentry evidence](evidence/m3-recurring-intake.md#sentry-investigation) · [Assessment and review evals](packages/context-vault/tests/support/concern_reviews.rs) |
| Scoped no-action, time-only deferral, explicit supersession and historical decisions | [Scoped reviews](evidence/m3-recurring-intake.md#scoped-reviews) · [CV-028 evals](packages/context-vault/tests/support/concern_reviews.rs) |
| Empty filtered pages, immutable event-time matching, checkpoint CAS and reset, later writes | [Restarted planner](evidence/m3-recurring-intake.md#checkpoint-recovery) · [CV-029 evals](packages/context-vault/tests/support/checkpoint_filtered_changes.rs) |
| Atomic work, review and checkpoint, stale completion after staging evidence, ordinary partial success | [Rollback measurements](evidence/m3-recurring-intake.md#batch-rollback) · [CV-030 evals](packages/context-vault/tests/support/atomic_batches.rs) |
| Batch size, command allowlist, typed backward references, replay, mixed policy/work grants and lost reply | [Batch verification](changes/archive/0028-apply-atomic-batches.md) · [Grant and receipt checks](evidence/m3-recurring-intake.md#batch-rollback) |
| Read-only planner inbox, current Concern and guidance, relevant work, bounded context and visible read errors | [Inbox verification](changes/archive/0029-read-planner-inbox.md) · [CV-031 evals](packages/context-vault/tests/support/planner_inbox.rs) |
| First acquisition through a scan report, repeated acquisition and later delivery | [Discovery and checkpoint recovery](evidence/m3-recurring-intake.md#checkpoint-recovery) · [Scan association verification](changes/archive/0030-discover-reported-captures.md) |
| Reads, scans, reviews and checkpoint acknowledgements leave the semantic feed quiet after the first acquisition | [Review watermark](evidence/m3-recurring-intake.md#scoped-reviews) · [Feed and acknowledgement results](evidence/m3-recurring-intake.md#checkpoint-recovery) |
| Complete receipt after a later guest error | [Recovered event range](evidence/m3-recurring-intake.md#batch-rollback) · [Receipt verification](changes/archive/0031-retain-batch-receipt-ranges.md) |
| M0–M2 regressions, M2 database migration, formatting, Clippy and Fireweed CI | [Gate commands and results](evidence/m3-recurring-intake.md#verification) |

All 179 workspace evals passed with zero skipped at implementation commit `758fdf7`. The [scenario runner](evidence/m3_scenarios.py) reproduces the [recorded CLI outcomes](evidence/m3-scenarios.json).

## M2 gate

Two independent CLI workers raced for one eligible Task. The winner recorded a
draft marker before its provider committed the draft and lost the reply. At
exact lease expiry, the successor recovered the same draft from the marker
and late evidence. It reconstructed the first worker's Task, Goal and guidance
after all three references had advanced. The Goal stayed paused until a
planner evaluated the verified draft and pinned the evidence.

| Specs | Observed result |
| --- | --- |
| CV-018 | One live claim at the callback barrier. An empty poll and a replaced claim both replayed their original receipts. [Race results](evidence/m2-interrupted-action.md#claim-race) |
| CV-019, CV-020, CV-022 | The old owner could report the late URL. Its completion failed. The successor found one provider draft and recovered from an impossible context budget with the same claim. [Recovery, exact history and retry results](evidence/m2-interrupted-action.md#recovery) |
| CV-021 | Stale Goal and guidance versions each failed. The accepted terminal Goal pinned its pre-transition revision, guidance, completed Task and the original late Observation. [Goal evaluation results](evidence/m2-interrupted-action.md#goal-evaluation) |

The M2 review added CV-023 through CV-026. A restarting worker recovered
its open attempt’s exact evidence. Boundary checks confirmed that a failed
context read preserved the claim and an oversized completion preserved
the work for retry. [Review results](evidence/m2-interrupted-action.md#review-checks)

A schema 6 vault created with the M1 binary retained its vault ID, epoch, exact
Task and original creation receipt after upgrade to schema 7. The worker then
claimed that Task. After upgrade to schema 8, the same worker renewed and
released its claim. [Claim and migration change](changes/archive/0015-claim-eligible-work.md) · [Settlement change](changes/archive/0016-settle-worker-attempt.md)

All 142 workspace evals passed with zero skipped on macOS 26.5.1 arm64,
Rust 1.98.0, Monty 1.7.0 and SQLite 3.54.1. This includes all 99 M0/M1
evals. Formatting, strict Clippy and full Fireweed CI passed, including
boundaries, commit history and doctor canaries. The Fireweed queue was empty. Fireweed reported advisory length warnings for
four spec clauses and the Decisions section. The archived handoff validator also ran 13 fresh Monty sessions against its
synthetic host.

```sh
export MONTY_BINARY=/Users/joel/.local/bin/monty
cargo nextest run --locked --offline --workspace
cargo fmt --all --check
cargo clippy --all-targets --offline --locked -- -D warnings
fireweed ci origin/main..HEAD
fireweed status
```

## M1 gate

On macOS arm64, separate `cv init` and `cv info` processes reported vault `0818a18bc93eab42f028b862d0537b8c`, epoch `08cef9a9d803d77facd10ba2da3a7556`, and schema 2 at initialization commit `195c2b5`. Both reported linked SQLite 3.54.1, WAL, FULL synchronization, foreign keys enabled and a 1,000 ms busy timeout. The binary uses rusqlite 0.43.0 and bundled libsqlite3-sys 0.40.0. SQLite documents the WAL-reset fix in 3.51.3 and later. [SQLite WAL-reset fix](https://sqlite.org/wal.html#walreset)

The CV-007 evals raced three initializers, reopened persisted data, rejected foreign and unsupported databases, upgraded a v1 fixture and rolled back a failed migration. A separate connection held an exclusive lock until both the service and CLI returned BUSY, then a fresh open succeeded. [Initialization evals](packages/context-vault/tests/local_vault.rs)

At capture commit `41fac82`, reopening that vault upgraded it to schema 3 and kept both identities. PID 76536 ran `handoff/examples/capture.py` as `ingest` with request `capture-1` and created `obs_a8c58b7e3700e33538f77d837d047a13@1`. PID 76539 retried the same request and received the original value and commit sequence 1 with `replayed=true`. PID 76542 independently read revision 1. After PID 79247 archived the Observation at revision 2, PID 79250 recovered the original body bytes `6f6e650d0ae99baa0a` at revision 1, including the CRLF and UTF-8 character.

The CV-008/009 evals stopped the host after staging a transaction and again after committing before acknowledgment. They checked rollback, the unknown request ID, recovery through a separate CLI process, and earlier receipts on a subsequent guest exception or print-limit failure. The transaction-release eval paused delivery of a post-capture worker response while a second connection acquired a write transaction with zero busy timeout. [Capture and recovery evals](packages/context-vault/tests/durable_capture.rs)

### Record and identity checks

| Specs | Observed through separate processes |
| --- | --- |
| CV-010, CV-011 | The same vault upgraded to schema 4 at `6c7786c`. The reader resolved the original Observation, and five more `cv exec` processes created a Source, Concern, Assessment, Goal and Task linked through exact refs or current IDs as specified by kind. All six returned records validated against the 0.4 JSON schema. After editing the Goal to revision 2, a fresh reader reconstructed its revision 1 body. Separate evals exercised the guidance history and the same capability-denial matrix on checked callbacks and direct Rust dispatch. |
| CV-011, CV-013 | On the final schema at `7d80cc0`, planner PIDs 30889 and 30890 returned the same `gol_3f544db8343666b14fcfe3c2a3a8ebb9@1`. Exactly one creation succeeded as new. Competing writer PIDs 30900 and 30899 produced one revision 2 and one `REVISION_CONFLICT`. Revision 1 still hashed to `020dbe239e26396719a4845a1c30f866aa0e05af1c8277e00fa71a3f4a7e4556`. A stale no-op failed. A valid no-op returned `changed=false` and null `commit_seq`. The synchronized evals also raced Task creation within one Goal and competing Goal intents. |
| CV-012 | Adding a second Source to `obs_58c19fba8d24fb2341e0524094813a06@1` produced one `source_observation` event at sequence 9. Repeating the acquisition returned the same capture and a receipt with no new sequence. The second Source's item query found it. Changing selector or provider version created distinct captures. Conflicting versioned bytes returned `CAPTURE_CONFLICT` with the existing ref. With no provider version the byte hash distinguished LF from CRLF. |
| CV-013 | Recreating a cancelled Goal with its original work key returned the same terminal record. Schema 5 also found the original schema 3 capture and the edited schema 4 Goal under new request IDs. An original request replay still returned revision 1, while business-key reuse returned current revision 2. |

[Six-kind and grant evals](packages/context-vault/tests/versioned_records.rs) · [Process races](packages/context-vault/tests/support/identity_race.rs) · [Migration and historical receipts](packages/context-vault/tests/support/prior_identities.rs)

### Final verification

Schema 6 migrated the original vault's `ingest/capture-1` receipt to a 32-byte SHA-256 fingerprint. An independent calculation over the canonical JSON frame produced the stored digest `1efc3bac9ff61b5d05fb8932f80f29d1fd9d6de354cf203ea4aff5bbf811065e`. Fresh CLI processes replayed the original response and resolved the edited Goal. SQLite returned `ok` for the integrity check and zero foreign-key violations. CV-014 also covers rollback of a failed fingerprint migration. [Receipt fingerprint evals](packages/context-vault/tests/support/receipt_fingerprints.rs)

At implementation commit `7d80cc0`, 84 workspace evals passed with zero skipped, including all 38 prior M0 evals. Formatting and Clippy passed. The README capture example returned the same value on both invocations. The M0 probe printed `"roundtrip-ok"`, and the archived Rust host passed its five original assertions against the matching worker. The archived handoff validator independently validated 12 fixture records, resolved 22 exact refs and ran 13 synthetic-host Monty sessions. [CLI example](README.md#capture-and-replay)

Full `fireweed ci origin/main..HEAD` exited 0, including history checks, module evals, boundaries and doctor canaries. The queue was empty. Fireweed reported advisory length warnings for CV-007, CV-008, CV-012 and the module Decisions section. The archived changes record the fail-first results, audits and implementation runs. [Capture audit and recovery](changes/archive/0008-replay-durable-capture.md) · [Receipt migration and corrected ordering fixture](changes/archive/0011-fingerprint-request-receipts.md)

Run the gate from the workspace root on the tested macOS arm64 host with Rust 1.98.0 and the Monty 1.7.0 executable identified in the M0 record.

```sh
export MONTY_BINARY=/Users/joel/.local/bin/monty
cargo fetch --locked --offline
cargo build --locked --offline --bin cv
target/debug/cv probe "$MONTY_BINARY"
cargo nextest run --offline --locked --workspace
cargo fmt --all --check
cargo clippy --all-targets --offline --locked -- -D warnings
fireweed ci origin/main..HEAD
fireweed status
```

The durability checks use local SQLite connections, fault injection and process restarts. Physical power loss and installed distribution on other platforms were outside this run. M2 adds claim ownership and Goal completion. M3 extends the bounded event reads with the full consumer feed and checkpoints, and M4 adds backup-before-migration and restore.

### Pre-merge review

The review found three cases where public reads or execution results disagreed with the handoff. Each fix went through a fail-first Fireweed eval, independent audit and implementation verification.

| Spec | Regression and verification |
| --- | --- |
| CV-015 | A second Source could acquire an existing Observation, but link traversal omitted the acquisition. After the fix, independent CLI readers traversed the same edge outbound from the Source and inbound to the Observation. Both refs retained their acquisition-time revisions after a Source edit. Pagination covers the combined authored and acquisition links under both record and byte limits. [Acquisition link evals](packages/context-vault/tests/support/acquisition_links.rs) |
| CV-016 | The product runner accepted floats and out-of-range integers in bound args, and coerced tuple results to lists. The checked CLI and Rust execution API now reject invalid inputs before guest effects and preserve earlier receipts on an invalid final value. Signed integer endpoints and nested plain values round-trip. The fixture API retains its existing conversions. [Execution value evals](packages/context-vault/tests/support/execution_values.rs) |
| CV-017 | The unfiltered changes read returned cursors that a fresh caller could not use. The reader now reports the subscription and completion flag, holds the original high water on continuation and opens a fresh window on checkpoint resume. The evals exercise the prior token format, cross-process writes and invalid bindings. [Event pagination evals](packages/context-vault/tests/support/changes_pagination.rs) |

At `55f77d2`, all 99 workspace evals passed with zero skipped. Formatting and Clippy passed. A separate CLI run traversed events 1–6 exactly once while event 7 was written, then read event 7 from the checkpoint. On the original M1 vault, two fresh CLI processes consumed a continuation and a checkpoint saved before the fix. Each resumed after sequence 1 and reached sequence 8.

## M0 gate

The Rust `cv probe` executed the handoff's `roundtrip.py` against the separately installed Monty worker and printed `"roundtrip-ok"` (exit 0). A separate build of the archived host in a temporary directory passed its five original assertions against the same executable.

| Spec | Gate evidence |
| --- | --- |
| CV-001 | The checked guest imported `ctx`, used the supplied stub, and passed the UTF-8 body from bound `args` through add and read. Both returned records matched, including integer revisions, tags and nested source provenance. |
| CV-002 | Missing, relative, non-executable and incompatible worker paths failed. The version-rejection eval checked that the rejected executable never started a worker session. |
| CV-003 | A mistyped call with checking enabled failed before the first fixture callback. With checking disabled, the host raised a callback type error. Reading in the same session confirmed no record had been created. An unknown callback and a read of an existing host-only file were both denied. |
| CV-004 | Chapter 7's resource-budget checks rejected oversized source, bound arguments, an expanded result, excessive nesting, aggregate print bytes, excess callback attempts, and an infinite loop. A program exactly at its configured host limits returned the expected JSON. |
| CV-005 | Both caller interruption and a 1.5 s deadline returned `Interrupted` with the expected reason and `worker_exit_confirmed: true`. Each Unix eval observed a guest print from the live worker, checked that its PID was gone after cleanup, then completed a typed add/read in a new session where the previous global was absent. |

At implementation commit `91ba4d9`, all 24 nextest evals passed with zero skipped. Full `fireweed ci origin/main..HEAD` exited 0, including spec and history checks, module evals, boundaries and doctor canaries. The Fireweed queue was empty. [Accepted specs](packages/context-vault/SPEC.md) · [Integration evals](packages/context-vault/tests/fixture_roundtrip.rs)

Fireweed recorded fail-first evals, independent audits and passing implementation runs for all three changes. The first implementation was restored from its saved attempt after a setup commit fixed the Cargo boundary hook for registry dependencies and the macOS scratch interpreter. [Round trip](changes/archive/0001-roundtrip-monty-callback.md) · [Dispatch limits](changes/archive/0002-bound-monty-dispatch.md) · [Interruption](changes/archive/0003-interrupt-monty-session.md)

### Review follow-up

- CV-002 now caps raw version stdout at 256 bytes, discards version stderr, and terminates a rejected probe. Before the fix, a one-megabyte version banner was copied into the CLI diagnostic. The regression verifies prompt rejection with a bounded diagnostic, including when stdout stays open. [Worker startup](changes/archive/0004-bound-worker-version-response.md)
- CV-005 keeps caller interruption and deadlines active through bound input construction and final JSON conversion. Real-worker evals cover a zero deadline and interruption after the final worker reply arrives. [Invocation deadline](changes/archive/0005-honor-invocation-through-conversion.md)
- CV-006 lets a Rust caller supply add-observation and read-record operations for one invocation. The checked guest received their nested results, including an exact `u64::MAX`. Invalid calls reached neither operation, and replies exceeding the byte or depth budget failed. The adapter uses Monty 1.7.0's public value APIs. [Operation binding](changes/archive/0006-bind-fixture-operations.md) · [Integration evals](packages/context-vault/tests/support/fixture_operations.rs)

At implementation commit `35f18cc`, all 38 evals passed with zero skipped against the worker recorded below. The CLI printed `"roundtrip-ok"`. Full `fireweed ci origin/main..HEAD` passed and the queue was empty. Formatting and Clippy passed with `cargo fmt --all --check` and `cargo clippy --all-targets --offline --locked -- -D warnings`.

### Tested host and worker

| Component | Observed on 2026-12-05 |
| --- | --- |
| Platform | macOS 26.5.1 (25F80), Darwin 25.5.0, Apple arm64 |
| Rust host | context-vault 0.1.0, rustc 1.98.0 (88d9e12ae), cargo 1.98.0 (797e8a9bc), aarch64-apple-darwin |
| Host dependencies | monty-pool and monty-types 1.7.0, tokio 1.54.1, serde_json 1.0.154. The workspace Cargo.lock pins transitive dependencies. |
| Upstream | pydantic/monty v1.7.0, commit `46a2daa8a6273216bd3969d23576bfcfa998b460`. Both published host crates report this commit in their Cargo VCS metadata. |
| Worker | `/Users/joel/.local/bin/monty` resolves to `/Users/joel/.local/share/uv/tools/pydantic-monty-runtime/bin/monty`. The installed pydantic-monty-runtime 1.7.0 wheel is tagged `py3-none-macosx_11_0_arm64`. Its Mach-O executable reported `monty-runtime 1.7.0`. |
| Artifact identity | 31,656,256 bytes, SHA-256 `b3d4f60e0c1211e003d685c527c6b341baac8a209462f1bdfbb3e180644b8718`. The bytes and digest matched the installed wheel's RECORD. |
| Verification tools | Fireweed 0.3.1, cargo-nextest 0.9.150 (d225b1daf) |

### Reproduce the gate

Run from the workspace root with an absolute path to the matching worker. On a fresh Cargo cache, run `cargo fetch --locked` once before using the offline commands. The commands below use the tested installation.

```sh
export MONTY_BINARY=/Users/joel/.local/bin/monty
"$MONTY_BINARY" --version
shasum -a 256 "$MONTY_BINARY"
cargo fetch --locked --offline
cargo tree --locked --offline -p context-vault --depth 1
cargo run --locked --offline --bin cv -- probe "$MONTY_BINARY"
cargo nextest run --offline --locked --workspace
fireweed ci origin/main..HEAD
```

For the original handoff assertions, build a temporary copy so Cargo leaves the archive intact.

```sh
m0_spike=$(mktemp -d)
cp -R handoff/runtime/. "$m0_spike/"
cargo run --manifest-path "$m0_spike/Cargo.toml" --offline -- "$MONTY_BINARY"
```

The fixture is invocation-local. M1 adds database-backed operations and tests callback and database waits. Installed distribution checks across supported platforms belong to M4.
