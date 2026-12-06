# Interrupted draft PR

The original milestone run at `13e5e50` used independent `cv` processes, a real Monty 1.7.0 worker and vault
`5807f084ee5fda82213a584df9956608` on macOS arm64. A separate local SQLite database
simulated the draft provider. The runner controlled lease time through the
host process environment, `CV_TEST_NOW`.

## Claim race

Two `cv run worker.next` processes (PIDs 30843 and 30844)
reached a barrier at the Monty claim callback with one eligible Task.
Releasing both gave worker `one` the only live token at
`2026-12-01T12:00:00Z`. Its peer received a successful empty poll.

| Attempt | Exact Task | Exact Goal | Guidance revision |
| --- | --- | --- | --- |
| 1 | `tsk_d228074a9964f88eac227a69e4b883df@2` | `gol_e76b419c22dfcc54093be70c4582d140@1` | 2 |
| 2 | `tsk_d228074a9964f88eac227a69e4b883df@3` | `gol_e76b419c22dfcc54093be70c4582d140@2` | 3 |

At `2026-12-01T12:10:00Z`, status returned `expired`.
The losing worker replayed its original empty poll and then used a fresh request
ID to acquire attempt 2. Replaying the winning poll returned the historical
claim, status `replaced` and `executable=false`. The race eval also
contends at the expiry boundary with a dependent Task in the queue.
[Barrier and dependency evals](../packages/context-vault/tests/support/claim_eligible_work.rs)

## Recovery

1. The original owner recorded intent and the marker `kaj:upload/fix:draft` before
   calling the provider. The provider committed a draft to its own database
   and exited before returning any acknowledgement.
2. After replacement, the original owner reported `obs_2872169c2ca2c8445400b76b2c03a260@1`.
   The report identified the owner and marked the evidence late. An attempted
   completion with the original token returned `CLAIM_NOT_CURRENT`.
3. A 64-byte context budget returned `BUDGET_EXCEEDED` with the
   successor's claim available for recovery. Replaying that claim with the
   normal budget returned 4,182 bytes at snapshot sequence 9. The successor
   read the prior attempt's marker and URL from the pack, looked up the marker at the provider and verified the
   draft state, target `demo/upload` and URL `sim://drafts/1`.
   The provider contained **1 draft**.
4. A fresh reader followed attempt 1's pins after the Goal and guidance edits.
   Its exact Task, Goal and guidance matched the original claim-time records,
   including Markdown line endings. The SHA-256 digests of the bodies were
   `3bc2a329e008a0e5913bf41939cc74e415f518b9c64dbf110e312b67733e9755` (Task),
   `fed0b442283d909d419198345ad025c346630a8a47f54cff917aee9148dd1f5f` (Goal) and
   `8ed4c667baf99f9e9d18070cbc64e4c0d0f9b89377547e96ca6d32bbee4f2edc` (guidance).
5. The planner paused the Goal during attempt 2. The current owner completed
   `tsk_d228074a9964f88eac227a69e4b883df@4` with the late evidence. Its response reported
   `goal_state=paused`, `definition_changed=true` and `guidance_changed=true`.
   A separate eval revoked a live attempt and verified that its token lost
   authority in the same transaction.

The retry eval held the Task blocked while writing each `not_before`,
then requeued it. Polls before the 30- and 60-second backoffs elapsed were
empty. The third provider failure left the Task blocked.
[Recovery and retry evals](../packages/context-vault/tests/support/recover_worker_context.rs) · [Revocation and completion evals](../packages/context-vault/tests/support/settle_worker_attempt.rs)

## Goal evaluation

A fresh read after Task completion still showed a paused Goal. Separate CLI
processes tried `finish_goal` with a stale Goal revision and a stale guidance
revision. Each received `REVISION_CONFLICT`. The planner then submitted its
evaluation against `gol_e76b419c22dfcc54093be70c4582d140@4` and guidance revision 4.

> I verified that the draft targets demo/upload and that its marker and URL match the late observation.

The terminal `gol_e76b419c22dfcc54093be70c4582d140@5` pinned the completed Task and
`obs_2872169c2ca2c8445400b76b2c03a260@1`. The evidence had already advanced to revision 2.
Replaying the evaluation returned the original receipt. A new Task under the terminal Goal returned
`VALIDATION_ERROR`. Both post-claim Task records, the completed Task, the
evaluated Goal, its terminal revision and the late Observation validated
against the handoff's 0.4 record schema.
[Goal evaluation evals](../packages/context-vault/tests/support/evaluate_finished_goal.rs)

## Review checks

| Check | Result through independent CLI processes |
| --- | --- |
| Resume before lease expiry (CV-023) | An owner recorded a pending marker, then restarted with the original poll ID. The replay returned executable work, the open attempt's evidence and the exact revision 1 Observation after it had advanced to revision 2. [Open-attempt evals](../packages/context-vault/tests/support/recover_open_attempt_evidence.rs) |
| Revoke during context retrieval (CV-020) | The first process stopped at the Monty `get_context` callback after its first ownership check. A second process revoked the claim and blocked the Task. On resuming, the first process reported `revoked`, `recovery_required=true` and `executable=false`. |
| Context ceiling (CV-024) | With a 500,000-byte request, the pack omitted one optional record and reported the omission. When mandatory records exceeded 256 KiB, the same poll returned `BUDGET_EXCEEDED` with its original claim. [Context limit evals](../packages/context-vault/tests/support/cap_task_context.rs) |
| Canonical completion body (CV-025) | For both Task and Goal, 262,145 UTF-8 bytes including the generated heading returned `VALIDATION_ERROR`. The same request ID then succeeded at exactly 262,144 bytes. The rejected Task completion retained current ownership. [Task boundary](../packages/context-vault/tests/support/settle_worker_attempt.rs) · [Goal boundary](../packages/context-vault/tests/support/evaluate_finished_goal.rs) |
| Recoverable receipt (CV-026) | JSON escaping made a Goal completion reply exceed the fixed callback budget while the Markdown still fit its limit. The call returned `BUDGET_EXCEEDED` and left the Goal at revision 1 with no receipt. A shorter note under the same key committed revision 2. Both replay and receipt lookup returned its exact ref. [Receipt boundary and historical replay](../packages/context-vault/tests/support/keep_worker_receipts_deliverable.rs) |

The interrupted-draft scenario also passed again after these changes. Two
workers raced, the old token returned `CLAIM_NOT_CURRENT`, the successor reused
one provider draft, and the planner committed Goal revision 5.

## Reproduce the checks

From the checkout with the matching worker installed, run the spec-linked
integration evals. They create temporary vaults and a local provider fixture.

```sh
export MONTY_BINARY=/absolute/path/to/monty
cargo nextest run --locked --offline --workspace -E 'test(/test_cv_0(1[89]|2[0-6])_/)'
```
