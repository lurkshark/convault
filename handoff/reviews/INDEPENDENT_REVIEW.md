# Independent design and handoff review

> Historical scope: this report records draft 0.1. See [ASSESSMENT_ADDENDUM.md](ASSESSMENT_ADDENDUM.md) for the draft 0.2 Assessment extension and its checks.

Reviewed 2026-12-04 by an agent separate from the package author.

## Disposition

The architecture and proposed product scope are coherent. The confirmed local CLI,
multiple-worker, file-like interchange, and advisory external-guardrail decisions
are represented consistently. The handoff can guide implementation of a useful
vertical slice without adding a scheduler, integration platform, or policy engine.

**Final disposition: suitable as an implementation handoff draft. No unresolved
blocking design inconsistency was found after the corrections below.** This is a
review of an implementation handoff, not certification of a completed application
or a sandbox security audit.

## Scope and method

Reviewed README.md, AGENTS.md, docs/01 through docs/06, the Python API sketch,
the representative JSON record schema, batch contract and example, all three guest
examples, the six-kind record fixture, the Markdown interchange bundle, the scenario
document, both prototype reports, and relevant SQLite implementation/test code.
The Monty report was checked for the distinction between executed runtime checks
and capabilities that remain unimplemented in this application.

An independent static check parsed all example programs and the API stub, verified
that the examples call declared API methods with supported keyword names and
required arguments. It passed for `blocked_work.py`, `sentry_planner.py`, and
`worker_next.py`. A final independent check also validated all six example records
against the supplied Draft 2020-12 schema with date-time format checking, validated
the completion batch envelope, checked the observation content hash, and verified
all seven files listed in the interchange manifest.

These checks establish syntax, supplied-schema, and fixture consistency only. They
do not execute the proposed production services or implement an import round trip.
The guest examples target the proposed API and cannot be run against the smaller
spike as written. Execution results for the actual prototypes belong in their
reports and the package validation report.

## Findings addressed during review

| Finding | Correction observed |
| --- | --- |
| Source identity and provider revision alone collide for different excerpts of the same object. | Capture selectors now participate in observation identity; body hashes detect conflicting captures under the same selector. The SQLite spike was updated to match. |
| Lease heartbeats initially changed item revisions and the semantic feed. | The contract and updated spike keep renewal in attempt metadata, preserving semantic revisions and avoiding read/heartbeat-driven planner loops. |
| The API originally lacked planner operations for cancellation, revocation, and unblocking. | `set_task_state` now defines revision-checked transitions and explicit claim revocation. Task completion remains a distinct token-checked operation. |
| Observation state named `current` could be mistaken for evidence freshness. | The state is now `recorded`; retrieval telemetry and explicit check reports have distinct meanings. |
| Stored historical revisions were not retrievable through the guest API. | `read_item(..., revision=...)` and `list_revisions` now expose history. Links retain target-revision provenance. |
| Rechecking unchanged external content had no explicit representation. | `record_check` records an attributed check against a content revision, supported by a separate check receipt. Deduplication does not rewrite the original capture time. |
| Epoch behavior was ambiguous for imports into an existing vault. | Same-vault import preserves epoch and unrelated claims; creating a vault and restoring a backup have explicit identity/ownership rules. |
| Import controls introduced an unnecessary separate procedure-enable state. | Imported procedure source now requires ordinary explicit invocation under caller capabilities. Import never executes it. Policy adoption still requires the policy operation/capability. |
| Built-in procedure aliases differed between the CLI example and catalog. | The worker alias is consistently `builtin.worker.next`. |
| Request receipt scope could be misunderstood after a worker restart. | Retry and receipt recovery explicitly preserve the original actor label as well as request ID. |

## Final example and contract corrections verified

1. **Planner example replay.** `sentry_planner.py` initially reused a fixed triage
   request ID while reading a newer `expected_revision` on each run. After the
   first successful triage, replay would conflict with its recorded argument
   hash. The corrected example checks for the committed receipt and uses the stable
   trigger snapshot returned by the idempotent ingestion response when constructing
   that exact request. A stale-revision conflict requires a new planning decision;
   it is not resolved by changing arguments under an already successful request ID.
2. **Task-definition mismatch.** The planner example checks an existing goal's
   `definition_matches` result and now applies the same check to the task before
   presenting the plan as accepted.
3. **Procedure continuation.** `blocked_work.py` returns a continuation cursor but
   initially did not accept it on the next invocation. It now passes the caller's
   cursor through to `list_items`.
4. **Small contract omissions.** Source event-time arguments now match the
   documented `source_occurred_at` field. The read schema and record examples
   contain update-actor metadata. New task creation under a terminal goal is
   explicitly disallowed, while receipt replay remains available.
5. **Batch references.** The contract now defines backward-only structured
   references such as `{"$ref": "evidence.item.id"}`, with a concrete atomic
   completion fixture and an explicit command allowlist.

## Residual prototype differences

These are bounded experiment limitations, not unresolved product requirements:

- The SQLite spike's goal creation rejects a mismatched dedupe payload; the proposed
  production `ensure_goal`/`ensure_task` contract instead returns the existing record
  with `definition_matches`. Its small API and result shapes are not drop-in
  implementations of the production stubs.
- The spike's generic state operation is deliberately incomplete. It does not prove
  every production lifecycle restriction, explicit goal-criteria assessment, or the
  full planner revocation protocol.
- The spike retains one live lease on the item row, exposes raw internal records,
  and has no complete attempt-history or caller-permission model. Production tokens
  and historical read records have a stricter defined boundary.
- Spike request IDs are scoped to its database, while production receipts also use
  the actor namespace. Spike retrieval counters count individual calls rather than
  deduplicating per item/revision/invocation. Its cursors do not implement the full
  production epoch, fixed high-water pagination, and restoration protocol.
- The Monty experiment uses in-memory host fixtures. It verifies the execution
  boundary independently of the SQLite experiment; it is not an end-to-end vault.

The README's contract-precedence rule and prototype reports correctly prevent
these shortcuts from becoming silent production defaults. Implement and test the
documented service behavior rather than copying a spike wholesale.

## Assessment of scope and guarantees

The six kinds have distinct purposes. Separating a captured observation from a
trigger's work disposition prevents evidence history from changing when a planner
changes its decision. Goals express outcomes, while tasks and attempts express
execution. Keeping interpretation in explicit assessments is a modest initial
choice; a general-purpose knowledge graph or seventh note type is not required.

The additional machinery serves the stated concurrent-agent use case: atomic
claims, expiring ownership, request receipts, business deduplication, revisions,
bounded batches, and late evidence handling each address a concrete failure mode.
SQLite authority with read-only Markdown views avoids a second writable source
of truth. Fresh Monty sessions and source-based procedures avoid making interpreter
snapshots responsible for durable work state.

The limitations are stated candidly. A local capability check is not an identity
boundary against another process under the same OS account. A guardrail document
does not control an unrelated Slack or GitHub tool. One current lease does not
guarantee exactly-once external execution. A retrieval counter does not prove
freshness, attention, or truth. No additional human approval gate is needed to
implement the confirmed scope.

## Remaining implementation work

The two prototypes test separate architectural seams. They do not establish a
combined Monty/SQLite CLI, all six domain kinds, complete procedure management,
deadline behavior around host callbacks, or round-trip interchange. The first
implementation milestone should exercise the documented synthetic workflow through
the real CLI with independent workers and a fresh context reconstruction.

Keep the production acceptance checklist, pinned-runtime verification, and explicit
prototype limitations. Do not add remote access, automatic scheduling, embeddings,
or external-action enforcement solely to close hypothetical future requirements.
