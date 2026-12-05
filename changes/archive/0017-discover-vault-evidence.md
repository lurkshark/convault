---
module: vault
phase: applied
run: 20261205T081404-366e0391ae143aaff040eeaf
---

## Motivation

Workers need to locate relevant evidence and distinguish a read from a reported recheck.

## Interface

Expose bounded full-text discovery, invocation-scoped materialization accounting and explicit check reports through VaultSession. Support the v0.2 record_check input, including in apply_batch. Use the existing deadline, receipts and versioned records.

## Added

### VLT-023
A vault-local full-text query MUST return bounded summary pages matching current record text, with optional kind and goal filters and a query-bound continuation. Include records in existing vaults and reflect later edits. Search and listing leave materialization counters unchanged.

### VLT-024
The host MUST be able to register and inspect content returned to a caller, including actor, invocation, item, semantic revision, operation, time, bytes and line range when applicable. Count a given item and revision at most once per invocation across operations. Telemetry preserves record history, authored freshness and the semantic feed.

### VLT-025
An authorized work or policy caller MUST be able to record and recover an attributed check against an exact content revision with outcome, method, scope, supporting Observation IDs and note. Reject unknown revisions, invalid outcomes, missing evidence and read-mode writes. Preserve historical reports across edits. A batch check uses the outer receipt and rolls back with the batch.

## Modified

## Removed

## Decisions

- `search_text` uses the existing summary page and the list limit of 1 to 200 with a default of 50. It matches authored text such as task actions, and continuations are scoped to the vault, query, kind and goal filters.
- The host supplies the invocation ID when registering returned content. Inspection returns each delivery and a distinct count of item and semantic revision pairs scoped to the session actor and invocation.
- `list_check_reports` selects one exact authored content revision. New reports can target existing historical content, and `MissingRevision` uses the supplied content revision for check operations.
- Search treats the query as a literal token phrase and orders matching summaries by item ID.
- Check reports require nonblank method, scope and note fields. They use their own history and receipt without creating a record revision or semantic feed entry.

## Notes

- `cargo test --offline -p vault --tests --no-fail-fast` ran 65 cases. The 57 existing cases passed and all eight new cases failed, covering VLT-023, VLT-024 and VLT-025. Search, telemetry and direct check calls reached the disposable stubs. The batch rejected `record_check` at envelope validation before it could reach the deliberately stale edit.
- `fireweed verify discover-vault-evidence --json` accepted the fail-first results with no diagnostics.
- `packages/vault/tests/fixtures/pre-discovery-vault.sqlite3` was created at baseline `76a740f` through `Vault::initialize` and `add_observation` before adding the new entry points.
- Replace the disposable delegates in `packages/vault/src/internal/evidence.rs` for search, telemetry and direct check reports. The schema and record storage are implementation-writable in `src/internal.rs` and `src/internal/record_store.rs`. Batch dispatch and receipt handling are implementation-writable in `src/internal/continuation/batch.rs` and `src/internal/requests.rs`.
- After implementation, `cargo test --offline -p vault --tests --no-fail-fast` passed all 65 cases.
## Audit

No findings; checked VLT-023, VLT-024, VLT-025
## Provenance

- evals 2026-12-05T08:19:41.563175Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=65 failing=8 passing=57
- audit 2026-12-05T08:20:33.208931Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T08:26:00.058802Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=116 failing=0 passing=116

