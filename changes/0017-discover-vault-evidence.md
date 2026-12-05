---
module: vault
---

## Motivation

Workers need to locate relevant evidence and distinguish a read from a reported recheck.

## Interface

Expose bounded full-text discovery, invocation-scoped materialization accounting and explicit check reports through VaultSession. Support the v0.2 record_check input, including in apply_batch. Use the existing deadline, receipts and versioned records.

## Added

### new:search-evidence
A vault-local full-text query MUST return bounded summary pages matching current record text, with optional kind and goal filters and a query-bound continuation. Include records in existing vaults and reflect later edits. Search and listing leave materialization counters unchanged.

### new:account-materialization
The host MUST be able to register and inspect content returned to a caller, including actor, invocation, item, semantic revision, operation, time, bytes and line range when applicable. Count a given item and revision at most once per invocation across operations. Telemetry preserves record history, authored freshness and the semantic feed.

### new:record-recheck
An authorized work or policy caller MUST be able to record and recover an attributed check against an exact content revision with outcome, method, scope, supporting Observation IDs and note. Reject unknown revisions, invalid outcomes, missing evidence and read-mode writes. Preserve historical reports across edits. A batch check uses the outer receipt and rolls back with the batch.

## Modified

## Removed

## Decisions
