# Implementation status

| Milestone | Status | Next dependency or first action |
| --- | --- | --- |
| M0. Rust and Monty | Passed | Typed callback, worker interruption and clean recovery verified on macOS arm64 |
| M1. Durable vault core | Passed | Replayed a lost capture, recovered exact history, and verified identity and revision races across processes |
| M2. Safe worker coordination | Passed | Raced CLI claims, recovered an interrupted draft, and evaluated its Goal against exact evidence |
| M3. Recurring intake and planning | Passed | Recovered intake and feed positions and completed both synthetic CLI scenarios |
| M4. Files, scripts, and recovery | Passed | Verified clean arm64 installations, deliberate transfer and restored-vault reconciliation |
| M5. Coordination brief | Passed | Verified bounded, read-only Source, Goal, Concern and worker-profile reads |
| M6. Scheduled coordination | Passed | Demonstrated same-cycle Goal completion, feed replay and recovery on later fixture ticks |

See the [roadmap](ROADMAP.md) for milestone assignments and the [handoff validation](handoff/reviews/VALIDATION.md) for the original fixture checks.

## Code and handoff review

- [CV-048 and CV-049](changes/archive/0044-bind-worker-allocation.md) bind a
  scheduled claim to the exact Task revision checked against the attempt
  budget. The real CLI fixture claimed the allocated Task and left a
  higher-priority Task ready. Direct and CLI evals covered stale selections,
  receipt replay, and compatibility with `worker.next` revision 1.
- [CV-050](changes/archive/0045-acknowledge-empty-final-feed-page.md) advances
  the scheduled checkpoint by scanned position. At 00:06 on the fixture
  clock, zero events matched and the checkpoint advanced from version 2 to 3.
  A second poll at the same watermark kept version 3.
- [CV-032 clarification](changes/archive/0046-align-handoff-with-cli.md)
  records the existing checked Markdown read by exact ItemRef. The 33 guest
  declarations matched the runtime. The handoff validator verified 46 file
  digests and ran 14 checked Monty sessions with synthetic callbacks. A
  separate real CLI smoke test covered initialization, info, Markdown reads,
  `worker.next`, export, backup and restore.

The manual Fireweed implementation gates passed all 223 workspace evals
on macOS arm64 with Rust 1.98.0 and Monty 1.7.0. Formatting and strict Clippy
checks passed.

## M6 gate

[CV-047](changes/archive/0042-scheduled-coordination.md) adds a
[coordinator runbook and worker prompt](packages/context-vault/src/internal/scheduled_coordination/RUNBOOK.md),
a [sample configuration](packages/context-vault/src/internal/scheduled_coordination/fixture.json),
and a [deterministic external runner demonstration](packages/context-vault/src/internal/scheduled_coordination/demo.py).
The demo runs fresh `cv` processes with the matching Monty worker against a
scratch vault. Each tick and the overlap contender run in independent
coordinator processes. Later ticks recover from the on-disk journal. Agent
judgments and provider replies are scripted fixtures.

### Runner invocation

```sh
cargo build --locked --offline -p context-vault --bin cv
recipe=packages/context-vault/src/internal/scheduled_coordination
export MONTY_BINARY=/absolute/path/to/monty
python3 -IB "$recipe/demo.py" "$PWD/target/debug/cv" "$recipe/fixture.json"
```

The fixture clock advances by two minutes per tick. The initial cycle has a
30-second simulated deadline, two worker slots, two starts, one follow-up
round, two entries per sweep page and one new disposition per feed pass.

### Sample report

Selected fields from the observed JSON report. Times are UTC on the
fixture clock.

| Tick | Coverage | Goal and Task outcomes | Continuation and recovery |
| --- | --- | --- | --- |
| 00:00 | `updates` partial. The earlier compatible `baseline` was complete at 23:59. | Created and completed `incident` in one follow-up after `verify` returned evidence. `joint-investigation` blocked. Two polls started. `external-delivery` still claimed. | Feed version 0 with one unfinished disposition. Goal and Concern pages remain. Deadline rejected another poll. `external-poll` reply unknown. Overlap coalesced with one outstanding allocation and zero new claims. |
| 00:02 | Latest routine scan still partial. Direct provider lookup confirmed delivery separately. | One worker slot occupied at entry. Revoked the recovered live claim, cancelled `external-delivery` and completed `external`. Zero new polls. | Replayed the initial plan and original claim request, verified current ownership and observed one provider effect. Acknowledged the recovered page at version 1. Newer feed scope stayed pending. Both sweeps reached their end. |
| 00:04 | Latest routine scan still partial. | Reviewed one newer heartbeat association and recorded a no-action disposition. | Checkpoint advanced to version 2 and the Concern sweep began another rotation. |
| 00:06 | Latest routine scan still partial. | `time-review` came due and was explicitly superseded. `timed` became eligible and stayed available at the fixture observation boundary. | The feed returned zero matching events and its semantic high water stayed at 33 from the end of the previous tick. |

### Section 8 case evidence

| Required case | Observed evidence |
| --- | --- |
| Newly uncovered Concern need | A new acquisition link led to one atomic plan containing an `incident` Goal, a `verify` Task and its Concern review. |
| Worker produces useful evidence | `worker.next` claimed `verify`. After settlement, one follow-up read the exact result and evaluated the Goal to done in the same tick. |
| All Tasks terminal, outcome unmet | The old log Task was cancelled. The Goal remained active and gained the distinct `joint-investigation` Task to compare current traces. |
| Valid claim, future execution time or external wait | The later pass found the delivery claim still live, deducted its slot and found no additional eligible delivery Task. The timed Task stayed unclaimable until its boundary. |
| External resolution | The filtered listing was empty. A direct synthetic lookup returned a delivery receipt. The coordinator captured it, revoked and cancelled the outstanding work and completed the Goal against the exact capture. |
| Unavailable or partial Source | The partial scan preserved the complete baseline and its acknowledged Source cursor. Independent planning continued. CV-043 also covered a later unavailable scan and an incompatible prior Source revision. |
| New Source association for existing Observation | The event referenced the existing exact Observation. Reopening the unadvanced feed replayed the same plan receipt and retained one Goal and one Task. |
| Deferred or timed work without new events | At 00:06 the semantic watermark was unchanged. The deferred review became due and the timed Task preview returned a candidate. |
| Repeated failure or missing capability | The missing-capability path recorded a blocking transition with a reason, unblock condition and recheck instruction, visible from Goal context. Its Task received no claim. |
| Split worker capabilities | The verifier had backend access and the delivery worker had frontend access. Both live profiles independently got null previews for the joint Task. |
| More than one page or budget | The first cycle surfaced both sweep continuations and left the feed checkpoint at version 0. The first two ticks covered every stable active Goal and Concern. A fresh coordinator acknowledged the recovered page at version 1 and reported its newer scope as pending. The next tick disposed of the newer association and acknowledged version 2. |
| Read-only brief | The demo checked token-free output, no receipts and independent-read consistency. CV-044/CV-045 verified authoritative or explicitly unknown counts and denied claim, mutation and checkpoint acknowledgement attempts. |
| Next tick while workers run | A separate contender process failed to acquire planning ownership and left journal progress untouched. The next accepted pass still counted the existing live worker against capacity. CV-018 exercised the independent-process claim race and exact expiry. |
| Deadline or uncertain outcome | A successful CLI poll reply was discarded at the runner boundary. At the deadline the runner submitted no further poll. A fresh coordinator looked up the receipt, reused the persisted actor, request ID and arguments, verified live ownership and resolved the synthetic provider effect. |

The recipe reuses `coordinator.brief`, Source progress and scans, existing
Concern reviews, `changes` and checkpoint CAS, the atomic plan example,
`worker.next`, live claim status, exact context and `finish_goal`. The
runbook uses the existing epoch reset and Goal/Task reconciliation rules
after restore. CV-029 and CV-039/CV-040 verified those contracts. A production
deployment still needs an external scheduler, authorized provider adapters
and an agent harness that enforces the runbook's allocation and recovery
rules.

### Verification

On macOS 26.5.1 arm64, Rust/Cargo 1.98.0, Fireweed 0.3.1 and
cargo-nextest 0.9.150, the new CV-047 eval failed against the placeholder
before implementation. The deterministic demo produced byte-identical
reports on two independent scratch-vault runs. `cv doctor` reported linked
SQLite 3.54.1 and Monty 1.7.0. The focused nextest run passed 43 evals, and
the Fireweed implementation gate passed all 221 evals. A
[follow-up Fireweed change](changes/archive/0043-recover-coordination-feed-scope.md)
added fail-first coverage for newer scope and fresh-process recovery. Full
Fireweed CI, including the doctor canaries, passed on `f4dadfb` with the existing C17
and C19 specification length warnings. Formatting, strict Clippy and the
working diff whitespace check passed.

```sh
cargo nextest run --locked --offline -p context-vault \
  -E 'test(/test_cv_0(18|20|27|28|29|39|4[3-7])/)'
NEXTEST_TEST_THREADS=2 CARGO_TARGET_DIR="$PWD/target" fireweed ci origin/main..HEAD
cargo fmt --all --check
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
```

## M5 gate

`coordinator.brief` revision 1 is a reserved saved script with a `read`
ceiling. It uses the checked Monty execution path. The runner supplies
Source scopes, actual worker profiles and the due-review cutoff. Calls
compose independent snapshots. The response carries check times and exact
refs for revalidation.

### Read contracts

| Contract | M5 use |
| --- | --- |
| `get_source_progress` (CV-043) | The optional `include_scans` projection adds the current Source ref and state plus distinct latest-scan and latest-complete summaries for the normalized scope. Each summary retains its exact Source revision and reports whether it matches the current active definition. The default checkpoint read and saved scan receipts retain their original fields. |
| `get_context` (CV-044) | Goal context adds exact totals across all owned Tasks, live and expired claim counts, and bounded Task, attempt, result and blocker details within one snapshot. A Task context read also exposes the blocker for its current blocking interval. SQLite schema version 14 stores authored blocking transition notes alongside the existing attempt-close notes. |
| `peek_next_task` (CV-018, CV-045) | Reuses the eligibility and ordering shared with claiming. The optional `summary` projection returns a compact candidate or null, the exact Goal ref when available, and the check time. The brief calls it once per selected actual profile and Goal. |
| `list_items`, Concern `get_context`, `list_reviews` (CV-029, CV-031, CV-045) | Reuses active list cursors, current Concern context and linked Goal refs, and the due-cutoff and supersession rules. The brief carries separate Goal, Concern and review cursors. CV-046 adds `get_context(summary=True)` for exact Concern and Goal refs with a check time and link omission count. |
| `read_guidance`, `cv run` (CV-010, CV-034, CV-035, CV-045) | Reuses the complete versioned guidance and the saved-script catalog. `with_check_time` adds a timestamp on request to guidance and the list and review pages. |

### Bounded, read-only CLI results

- A complete scan followed by partial and unavailable scans retained its
  earlier coverage and acknowledged cursor. Revising the Source marked both
  summaries incompatible. Scope matching excluded Source-less scans and
  neighboring scopes.
- A 25-Task Goal retained all state totals with fewer than 25 Task details.
  Omitted Tasks were discoverable via the Goal-scoped Task list. Context
  attributed the current blocking note and a release note to their exact
  transitions, identified an unknown explanation, reported lease expiry at
  the exact boundary and retained completed result refs without tokens.
- Two split-capability profiles got null candidates. Two fully capable
  profiles saw the same Task on separate profile pages. Goal, Concern and
  due-review cursors resumed independently. The due page included a review
  at the cutoff and excluded superseded and later deferrals.
- Two large Source summaries in one invocation returned `BUDGET_EXCEEDED`.
  Paging one stream at a time retained complete guidance and finished the
  requested scope. A Goal whose mandatory context exceeded the brief's
  budget returned null totals with an explicit capacity error.
- A host probe invoked through the saved alias requested a claim, guidance
  mutation and checkpoint acknowledgement while the CLI supplied
  `read,work,policy`. All three calls returned `CAPABILITY_DENIED`. The
  reads and probe left receipts, semantic events, checkpoint and Task state
  unchanged. The invocation without `read` returned an authorization error.
- During pre-PR review, the brief returned the current exact Goal link
  with 90,000-byte Markdown bodies on both records. A smaller summary
  budget reported the omitted link. A Source page with only a failed read
  reported a null section check time and marked the scope unexamined.

The [CLI contract and example](handoff/docs/08-coordination-brief.md) describe
selection limits and continuations. The scheduled runner and its lifecycle
are the M6 deliverable.

### Verification

Fireweed archived CV-043 through CV-046 after fail-first evals,
independent audits and passing implementation gates. The final
implementation gate ran 220 evals, including eight focused M5 evals, with
zero failures or skips. The standalone M5 filter also passed all eight. The
guidance-only CLI smoke returned the full nonempty revision 2 document,
labeled all optional sections omitted and returned no receipts.

`fireweed ci origin/main..HEAD` passed on `def9442`, including the doctor
canaries. Fireweed reported C17 and C19 specification length warnings.

Verification ran on macOS 26.5.1 (25F80), arm64, with Rust/Cargo 1.98.0,
cargo-nextest 0.9.150 and Fireweed 0.3.1. `cv doctor` reported linked SQLite
3.54.1 and Monty 1.7.0. Formatting, locked offline Clippy across all targets
with warnings denied, and the working diff whitespace check passed.
The branch diff whitespace check ignores final blank lines generated in the
immutable Fireweed phase archives.

Run just the M5 CLI evals with the installed worker bound explicitly:

```sh
MONTY_BINARY=/absolute/path/to/monty cargo nextest run --locked --offline \
  -p context-vault -E 'test(/test_cv_04[3456]/)'
```

## M4 gate

The release build at `c48d76e200743f823ad483ba43990ee39323a7e5` passed
the chapter 7 checks with the matching Monty 1.7.0 worker. Both clean source installations ran all five supplied
guest examples, both builtins and the files, scripts, transfer and recovery
scenarios from outside the checkout. The fixture represented the provider
with synthetic draft records. [Installed scenario](evidence/m4_scenarios.py)

| Platform | Linked runtime | Results |
| --- | --- | --- |
| macOS 26.5.1 (25F80), Darwin 25.5.0 arm64 | Rust/Cargo 1.98.0, aarch64-apple-darwin, SQLite 3.54.1, Monty 1.7.0 | 212 evals passed, 0 skipped. Installed guest, transfer, restore, Sentry, support and checkpoint scenarios passed. [Recorded M4 run](evidence/m4-macos-arm64.json) |
| Debian 12.15, Linux 6.8.0-100-generic aarch64 in Colima, glibc 2.36 | Rust/Cargo 1.98.0, aarch64-unknown-linux-gnu, SQLite 3.54.1, Monty 1.7.0 | 212 release-profile evals passed, 0 ignored. The same installed scenarios passed. [Recorded M4 run](evidence/m4-linux-arm64.json) |

The linked SQLite is from rusqlite 0.43.0 and libsqlite3-sys 0.40.0.
Both worker executables match the pinned platform wheel RECORD. The
Monty host crates and worker package are version 1.7.0 from upstream
`46a2daa8a6273216bd3969d23576bfcfa998b460`. Python 3.12.9 on macOS and
3.11.2 on Debian ran the release scenarios.

### Chapter 7 results

| Chapter 7 check | Verification |
| --- | --- |
| Creation, history, work keys and revision conflicts | [M1 process checks](#m1-gate) and the workspace evals passed on both targets. |
| Observation identity, scans, reviews, Assessment provenance and change feed | The installed CLI passed the [M3 Sentry, support and checkpoint scenarios](#m3-gate), plus the workspace evals. |
| Atomicity, policy separation, failure and uncertainty | [M1 and M3 rollback checks](#m1-gate) and ordinary, batch, script and ingestion grant checks passed. |
| Claims, pause, terminal transitions, dependencies, late evidence and exact context | [M2 interrupted external-action scenario](#m2-gate) and retained process evals passed with the matching worker. |
| Resource budgets | Checked-worker evals rejected excessive source, bound values, output, calls and computation. Process barriers exercised transaction and reply boundaries. |
| File views | Stable paths, exact revisions, UTF-8 pagination, bounded literal excerpts, traversal denial and token redaction passed. [CV-032 and CV-033](changes/archive/0032-virtual-file-reads.md) |
| Saved scripts | The installed CLI ran revisions 1 and 2, rejected stale CAS and invalid bound args, and denied mutation under a read ceiling. Evals verified fresh globals, fixed resolution during a concurrent save and both builtins. [CV-034 and CV-035](changes/archive/0033-save-and-run-scripts.md) |
| Export and ingestion | Packs resolved an exact Observation after its current state changed and named omissions with zero expansion. A foreign Task became attributed local Observation content. Root traversal, escaping symlinks, foreign Assessment basis and work-only Source adoption failed. The saved Python source produced its mutation only on explicit invocation. [CV-036 and CV-037](changes/archive/0034-exchange-markdown-knowledge.md) |
| Transfer validation review | Duplicate arguments fail before publication or mutation. Ingestion retains its selected directory while opening files and rejects out-of-root and nonregular targets. [CV-042](changes/archive/0037-validate-transfer-inputs.md) |
| Backup, migration and restore | A committed WAL snapshot preceded the simulated drafts. Restore held ready and claimed work, invalidated old ownership and cursors, and required separate Goal and Task decisions. [CV-038 through CV-040](changes/archive/0035-restore-and-reconcile-vaults.md) |
| Packaging | Both clean installs ran outside the checkout with the colocated worker. Missing and mismatched workers produced distinct doctor diagnostics. Each unpacked release archive matched its installed worker hash and returned `"roundtrip-ok"`. [CV-041](changes/archive/0036-install-matching-worker.md) |

### Recovery run

In both installed runs, a separate connection held a read transaction
while the source vault committed the ready Task and the consumer
checkpoint. The WAL held 70,072 bytes on macOS and 70,072 on Debian
when each snapshot ran. After backup, a source worker claimed the Task
that was previously ready. The fixture then created separate provider
drafts for the ready-at-cutoff Task and the already claimed Task.

Restore preserved the vault ID and historical claim receipt. It changed
the epoch, cleared the checkpoint and exposed a paused Goal and two
blocked Tasks with their original states. The old cursor returned
`VALIDATION_ERROR` and the old token returned `CLAIM_NOT_CURRENT`.
The original vault still recognized its claim. After checking the
provider markers, a planner reconciled the Goal, cancelled one Task and
explicitly resumed the other to review its existing draft. Claiming
started only after the Goal and the selected Task were reconciled.

Both installations upgraded a populated M3 vault from schema 12 to 13,
replayed the original capture receipt, and verified the prior-schema
backup with SQLite integrity and foreign-key checks.

### Measurements

Each row has 15 fresh installed CLI and worker invocations against the
same exact Observation. Latency includes process startup, the version
probe, checking, the query and response transfer. Response sizes are
compact UTF-8 JSON for the callback and emitted bytes for the CLI report.

| Platform and lookup | Guest source / bound args | Callback / CLI response | Median / max latency |
| --- | ---: | ---: | ---: |
| macOS typed | 68 / 63 B | 903 / 1039 B | 25.38 / 31.07 ms |
| macOS markdown | 39 / 61 B | 996 / 1132 B | 24.62 / 30.93 ms |
| Debian typed | 68 / 63 B | 903 / 1037 B | 20.34 / 20.93 ms |
| Debian markdown | 39 / 61 B | 996 / 1130 B | 18.66 / 20.50 ms |

Planner and worker context JSON measured 3,155 and 4,605 bytes on both
targets. The platform runs shared the Apple host, with Debian in a
container. The size-boundary evals and installed responses fit the
existing defaults. The measurements cover this fixture and hardware.

### Artifact SHA-256

| Artifact | macOS arm64 | Debian arm64 |
| --- | --- | --- |
| Release tar.gz | `92f46c47ca1d2c70dab4a6d8080e541a0dfd0a8e6e6fd47e7faf863c75241d41` | `90cabc60ad83846df58e53d4bef50603fbb392fcaae04022ccff4b377d1653fb` |
| Installed cv | `6284d3e8cb612f53c43985f6bc89356173e3ac4eceb4933e5a8b1c4b6878e9f6` | `9e890d56476c5c2a43433acb514db671f00381c15694f04cedfce49a04e4f1ec` |
| Installed monty | `b3d4f60e0c1211e003d685c527c6b341baac8a209462f1bdfbb3e180644b8718` | `1233dffa47442b2bcb85415a5e682d7a596b6ab72fc65ba09398f6dbf3aed5fb` |
| Monty 1.7.0 wheel | `206a7533bdb1743f6ac1d55dd608dbaca509da7d0c865a9ebc0ea3244d2ca112` | `061c3fc7a3a66726571b467c76aca4b0994b075332d6ce3915e6f79739df3580` |

The workspace lockfile SHA-256 is `7d13ded089f44959f3a0dd9dbd2d86ef8ed13eda9dca5b6c914496b5aaf38e3a`.
The archives include both executables and the Context Vault and Monty licenses.

### Release commands

From the current checkout, use the locked Rust 1.98.0 toolchain, Fireweed
0.3.1, cargo-nextest 0.9.150, uv 0.13.13 and Python 3.11 or later.
For the populated-vault migration check, build the M3 CLI from
`fb54009` in a separate tree on the same target and set `m3_cli` to that
executable's absolute path.

```sh
cargo fetch --locked
release_dir=$(mktemp -d)
sh packages/context-vault/src/internal/install.sh "$release_dir/install"
python3 -IB evidence/m4_scenarios.py "$release_dir/install/bin/cv" "$m3_cli"
COPYFILE_DISABLE=1 tar -C "$release_dir/install" -czf "$release_dir/cv-macos-arm64.tar.gz" bin
shasum -a 256 "$release_dir/cv-macos-arm64.tar.gz" \
  "$release_dir/install/bin/cv" "$release_dir/install/bin/monty"
export MONTY_BINARY="$release_dir/install/bin/monty"
cargo fmt --all --check
cargo clippy --locked --offline --workspace --all-targets -- -D warnings
cargo nextest run --locked --offline --workspace -j 2
NEXTEST_TEST_THREADS=2 CARGO_TARGET_DIR="$PWD/target" fireweed ci origin/main..HEAD
fireweed status
```

For Linux arm64, build [the verification image](evidence/m4-linux.Dockerfile)
with `docker build --platform linux/arm64 -t convault-m4-release-arm64 -f
evidence/m4-linux.Dockerfile evidence`. Run the same source installer and
scenario inside the container against a native M3 reference binary. Run
`MONTY_BINARY=/tmp/cv-release/bin/monty cargo test --locked --offline
--release --workspace -- --test-threads=2` after install. The Linux artifact
was written with `tar -C /tmp/cv-release -czf /tmp/cv-linux-arm64.tar.gz bin`
and hashed with `sha256sum`.

To rerun the installed Sentry and support scenarios, copy the checkout's
fixtures and `evidence/m3_scenarios.py` into a scratch tree. Link
`target/debug/cv` in that tree to the installed binary, set `MONTY_BINARY`
to the installed worker, and run `python3 -IB evidence/m3_scenarios.py`
from the scratch tree. The evidence uses synthetic provider content.

Formatting, strict Clippy and full Fireweed CI passed. Fireweed checked
commit history, module evals, boundaries and doctor canaries. The queue
was empty. The advisory warnings cover older spec clause lengths and
the cumulative Decisions section. The original M0 scaffold passed
five assertions and the archived handoff validator checked 12 fixture
records, resolved 22 exact refs and ran 13 synthetic-host Monty sessions.

### Remaining limitations

- This release was verified on macOS arm64 and Debian Linux arm64. Source
  installation needs the locked Rust build and a matching native wheel
  or an explicitly supplied worker.
- File search uses a case-sensitive literal phrase over current item
  titles and bodies. Directory and search pages reflect current state
  as each page is read. Exact document continuations pin the revision.
- Packs use the application-owned Markdown profile and one bounded
  selection per pack. Ingestion processes one explicitly selected file
  using the local operation and grants. Foreign work enters as evidence.
- Recovery restores to a fresh directory and saves the pre-migration
  database. Consumers start at fresh cursors. Operators reconcile provider
  state per Task and Goal. The release exercised process and synthetic
  provider recovery.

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
