---
module: context-vault
phase: applied
run: 20261206T040453-a986b22aa005982c70dab258
---

## Motivation

A restarting poller needs to tell durable captures from acknowledged provider coverage.

## Interface

Expose get_source_progress and record_scan through checked ctx and direct dispatch. Follow handoff/examples/README.md and intake_report.json for validation, exact refs, outcomes and progress modes. Bind to Source, definition, stream, purpose and canonical parameters. Preserve the exact historical report with host actor/time. Permit a report against an old or paused Source without advancing current progress. On a definition change require an explicit restart/backfill/boundary with a reason. Reject unavailable or ad hoc advancement and unresolved captures atomically. Distinguish invalid input, incompatible definition and stale CAS from success. A matching receipt replay precedes live validation. Start new scopes at revision 0 and null cursor. Verify safe restart after capture, before reporting, and out-of-order pollers using separate invocations.

## Added

### CV-027
Source scan reports MUST distinguish complete, partial and unavailable coverage. Only a compatible current definition and expected progress revision may advance the scoped opaque cursor after exact Observation refs resolve. Failed advancement preserves prior coverage. Bookkeeping emits no semantic event.

## Modified

## Removed

## Decisions

- `get_source_progress` returns `source_id`, `stream`, `purpose`, and `parameters` alongside `progress_revision`, `cursor`, and the last acknowledged exact `source_ref`. An unbound scope has a null `source_ref`, and rebinding to a changed definition advances the same scope's CAS revision.
- `record_scan` returns `scan_id`, the historical payload under `report`, and host attribution in `recorded_by` and `recorded_at`. Its optional `progress` uses the same shape as `get_source_progress`, and `diagnostic` accepts text or null.
- Advancement uses `DEFINITION_CHANGED` for an old or inactive Source, or `continue` without a compatible binding. A stale expected progress revision against the current definition returns `CHECKPOINT_CONFLICT`.
- The exact Source revision serves as the definition binding. A new Source revision requires an explicit progress mode even when the edit only changes metadata.
- Omission and null are equivalent for the optional `source_ref`, `diagnostic`, and `progress` fields in receipt matching. The saved report retains the original field presence and Observation reference order.

## Notes

- `NEXTEST_TEST_THREADS=4 fireweed verify record-source-scans` passed the fail-first gate with Monty 1.7.0. All 142 existing evals passed. All six CV-027 evals failed because direct dispatch returned `VALIDATION_ERROR` for unknown operations or the checked CLI type checker could not resolve `ctx.get_source_progress`.
- `cargo fmt --all -- --check`, `cargo clippy --offline --workspace --all-targets -- -D warnings`, and `git diff --check` passed.
- Implementation can register and validate the operations in `src/internal/dispatch.rs`, `src/internal/execute.rs`, and `src/internal/execute/arguments.rs`. The migration and durable scan/progress transaction can live under `src/internal/store.rs` and `src/internal/store/`, using the receipt path in `src/internal/store/capture.rs`. The existing public dispatch and execution entry points suffice for these evals.
- Implementation passed `NEXTEST_TEST_THREADS=4 fireweed verify record-source-scans` with all 148 evals. Formatting, Clippy with warnings denied, and the diff check passed.
- A schema 8 upgrade smoke test preserved the vault identity, capture receipt, and event count. Separate CLI invocations recorded and replayed a report using the pre-upgrade capture and recovered its opaque cursor.
## Audit

No findings; checked CV-027
## Provenance

- evals 2026-12-06T04:11:31.18741Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=148 failing=6 passing=142
- audit 2026-12-06T04:11:53.17943Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T04:16:47.775773Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=148 failing=0 passing=148

