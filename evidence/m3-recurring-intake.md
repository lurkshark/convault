# Recurring intake and planning

The [scenario runner](m3_scenarios.py) used a fresh local vault for each case.
All domain operations ran through `cv exec` or `cv run` with a separate
Monty process and host-bound grants. The Sentry issue, repository excerpt,
draft PR receipt and support thread were fixtures. The row counts below came
from a query-only SQLite connection between CLI invocations.
[Recorded references, receipts and execution IDs](m3-scenarios.json)

## Sentry investigation

For WEB-42, planners 43618 and 43619 reached a callback barrier with
the same occurrence key. One created the Goal and the other recovered its ref.
The planning batch ensured that Goal, created the two dependent Tasks, recorded
the Concern review and saved the consumer checkpoint. Workers 43661 and 43662
contended at a second barrier. Only `worker-a` claimed the diagnosis Task.
The draft Task became eligible after diagnosis completed.

The draft receipt `obs_213009b9527ffd31ccf915c653d17121@1` and diagnosis `asm_01839fff4a57dfa11d02f1c2d7b4ae19@1` formed the
basis of the explicit Goal evaluation. The terminal Goal was `gol_be949184e7e547969b01d93de92bf83d@2`.
Replaying the planning batch, both polls and the settlement recovered their
original results. Reusing the occurrence key after a provider update still
found that Goal and its 2 Tasks.

The alternative interpretation was explicitly superseded at `asm_6839c9fd2142c02ddac43f355e4a6af2@2`.
Its successor retained its own revision. Version 8 of the issue produced
`obs_85cc49ba5f53a118b9760d56a034cbf0@1`. Reading the original `obs_78d9daa61d83618e43613336c874eaed@1` returned the version 7
bytes. The diagnosis still cited that exact capture. Its later retraction at
`asm_01839fff4a57dfa11d02f1c2d7b4ae19@2` preserved the evaluated Goal and the historical diagnosis.

## Restartable intake

The Sentry poller saved the capture and exited before reporting coverage. A new
process observed progress revision 0 and a null cursor,
then replayed the capture. Scan `scan_3fae146e04618d16c41573932ee0d315` advanced the production stream to
revision 1 and provider cursor `example-cursor-8`.
Replaying the report recovered the same scan ID.

The scan evals also cover competing pollers, scope and purpose isolation,
complete-empty versus unavailable outcomes, completed partial prefixes,
missing captures, and an in-flight report against an old or paused Source.
Advancement binds the exact Source revision. After a definition change a
poller supplies a restart, backfill or boundary and its reason.
[Scan evals](../packages/context-vault/tests/support/source_scans.rs)

## Support response

The request `obs_0bc4cb0ef1a88934575c53ce717ba493@1` and its follow-up `obs_6061e647b1c20c85193ccf954b45edff@1` were
considered together. The response Goal completed at `gol_1e5762f7859d1eb5b8ec4df97cb479a5@2` after
a worker saved this proposed response in `obs_11fa63865d18077329555a64b1e39efa@1` for staff review.

> Your export is ready. Open Settings, choose Exports, then select Download.

The workflow ended with the draft in the vault. The read-only inbox returned
current guidance and prior work on restart, with the same checkpoint and zero
mutation receipts.

## Scoped reviews

Review `rev_98ee14da307cb6c50e4e7005935f62a1` recorded no recurring documentation problem. The
response Concern deferred the same messages in `rev_00594723460331bc7920ca705e77c779`. The due query
returned zero reminders at 18:00 UTC and one at `2026-12-05T19:00:00Z`.
The semantic feed stayed at 8 while the clock advanced.
Recording a response Goal left the reminder due. Explicit supersession by
`rev_6ddb38c254276f0bfbcf911fd6ceba03` cleared it. Fresh list queries still found the original
facts by Concern and input.

## Batch rollback

The last command of the planning batch returned `CHECKPOINT_CONFLICT` on a stale
checkpoint version. The Tasks, review and outer receipt were absent, and the
consumer cursor was null. The corrected batch used the same request ID.

A stale Task revision in the [completion fixture](../handoff/examples/complete_with_evidence.json)
returned `REVISION_CONFLICT` after staging the draft Observation.
The claim stayed current. The failed request had no receipt and the following
counts matched before and after rollback.

| Current items | Item history | Feed events | Mutation receipts |
| ---: | ---: | ---: | ---: |
| 9 | 13 | 14 | 15 |

The valid settlement committed events 15–16 under
one outer receipt. Replaying it returned the same ordered results. The grant
probe returned `CAPABILITY_DENIED` when a work-only batch tried to edit a
Source using its ID from an earlier child. Its staged capture also rolled back.

Outside a batch, a stale state change left the preceding capture and its
`ordinary` receipt durable. A separate guest raised after
its two-event batch succeeded. Its confirmed receipt and later lookup both
identified events 8–9.
[Fault injection and batch evals](../packages/context-vault/tests/support/atomic_batches.rs)

## Checkpoint recovery

The overlapping Source reported a capture previously ingested under another
Source. The first report established one association. The repeat produced
no additional event. An already-open filtered scan held its high water at
5 through empty pages with scanned positions
1, 2, 3, 4, 5. An attempt to acknowledge a continuation
returned `VALIDATION_ERROR`. Reading those pages left the stored
checkpoint untouched.

A fresh process acknowledged the completed window. On restart,
`planner.inbox` returned event 6 with Source
`src_4b4b03d727536d2730b8808b8a9fba4d@1` and Observation `obs_f8e56561b61f6d3082d68f6473bcc450@1`.
After an explicit acknowledgement the next poll returned 0 events.
The feed evals also change tags and associations after a window opens, exercise
filter/version/epoch mismatch, and require a reason and boundary on reset.
[Feed evals](../packages/context-vault/tests/support/checkpoint_filtered_changes.rs)

## Verification

At implementation commit `758fdf7`, 179 workspace evals
passed with zero skipped. The run used macOS 26.5.1 arm64, Rust and Cargo 1.98.0,
cargo-nextest 0.9.150, linked SQLite 3.54.1, Fireweed 0.3.1 and
the Monty 1.7.0 worker recorded in [the M0 gate](../STATUS.md#m0-gate).

A vault created with the M2 binary migrated from schema 8 to
12. Its vault ID and epoch, original receipt and exact Observation
`obs_fa17f04bfa8805d48791bf3321b3e864@1` survived. The saved legacy continuation and
checkpoint resumed at sequences 2 and 3.
SQLite returned `ok` for integrity and zero foreign-key violations.

The original M0 host passed its five assertions. The archived handoff validator
validated 12 fixture records, resolved 22 exact references and ran 13 fresh
synthetic-host Monty sessions. On the M2 baseline one test timed out waiting
for its four-second race barrier under default concurrency. A two-slot rerun
passed all 142 baseline tests. The final workspace run retained those tests.

Run from the repository root on a POSIX host with the matching worker.

```sh
export MONTY_BINARY=/absolute/path/to/monty
cargo build --locked --offline --bin cv
target/debug/cv probe "$MONTY_BINARY"
python3 evidence/m3_scenarios.py
cargo nextest run --locked --offline --workspace -j 2
cargo fmt --all --check
cargo clippy --workspace --all-targets --offline --locked -- -D warnings
NEXTEST_TEST_THREADS=2 fireweed ci origin/main..HEAD
fireweed status
```

Formatting, Clippy and full Fireweed CI passed. Fireweed reported advisory
length warnings for four earlier specs and the module's Decisions section.
All seven M3 changes were archived and the queue was empty.
