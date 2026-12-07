---
already_satisfied:
    - CV-008
    - CV-029
    - CV-034
    - CV-035
bases:
    CV-008: 8fcfbe50
    CV-029: c5926141
    CV-034: fc75695e
    CV-035: 8dbf4258
module: convault
phase: applied
run: 20261207T082535-32b9f0dc136cf227aaca54c2
---

## Motivation

Callers recovering receipts, acknowledging filtered feed positions or running
saved scripts need to know the required grants, how to distinguish failures
and when argument validation prevents execution. Record the implemented
guarantees under the existing spec IDs so the eval audit covers them.

## Interface

`get_receipt` requires `read` and the grant required by the original
operation. `put_checkpoint` distinguishes a stale expected version from a
filter or processor mismatch without an explicit reset. `save_script`
rejects schemas outside the documented subset, and `cv run` rejects bound
arguments that fail the saved schema before guest execution.

## Added

## Modified

### CV-008
A checked guest MUST be able to create an Observation and recover its exact ref, item and successful receipt through `get_item`, `get_receipt` or retry across CLI processes. Validate the host-bound actor, grants, plain arguments and request ID. Atomically commit current state, exact history, semantic events and the actor-scoped receipt. Match the operation and canonical validated semantic arguments before stale-state checks. Return the original value and replay flag on matching retries and `IDEMPOTENCY_CONFLICT` on mismatches. Deny unauthorized replay. `get_receipt` requires `read` and the grant of the original operation. Ordinary guest computation holds no database transaction.

### CV-029
Filtered changes MUST advance by scanned position through a fixed, immutable window. Only a checkpoint cursor may acknowledge a position for its bound consumer, filters and epoch. A compare-and-swap write stores that position and the next poll opens a fresh window. `put_checkpoint` returns `CHECKPOINT_CONFLICT` for a stale expected version and `DEFINITION_CHANGED` for a filter or processor mismatch without an explicit reset. Reads, receipts and acknowledgements emit no events.

### CV-034
Saved scripts MUST have immutable source revisions, compare-and-swap edits, reserved builtins, bounded discovery, and a declaration of capabilities no greater than those of the work-authorized save invocation. `save_script` rejects any supplied argument schema outside the [supported subset](../../handoff/contracts/README.md#saved-script-argument-schemas) with `VALIDATION_ERROR`.

### CV-035
An explicit named invocation MUST resolve one revision, report it after resolution, validate bound args, and run in the ordinary fresh session with the intersection of caller grants and script ceiling. Arguments that fail the saved schema return `VALIDATION_ERROR` before guest execution. Catalog reads and saves do not execute source.

## Removed

## Decisions

- The vault database is `vault.sqlite3` with SQLite application ID `0x43564c54` (`CVLT`) and the schema version in `user_version`. Schema version 1 stored `vault_id` and `instance_epoch` in `vault_metadata` at singleton key `1`. The v1-to-v2 migration enforced the singleton constraint and preserved both values.

## Removed decisions

- initialize-local-vault: The database is `vault.sqlite3`, marked with SQLite application ID `0x43564c54` (`CVLT`), and `user_version` records its schema version. Version 1 stores `vault_id` and `instance_epoch` in `vault_metadata` at singleton key `1`; current version 2 enforces the singleton constraint and preserves those values when upgrading.

- replay-durable-capture: `get_receipt` requires both read and the grant of the original operation. It returns the stored mutation value and its original receipt in the read envelope's `value` as `{value, receipt}`; absent keys in the caller's scope return `NOT_FOUND`.

- checkpoint-filtered-changes: A stale expected checkpoint version returns `CHECKPOINT_CONFLICT`. A filter or processor mismatch without a reset returns `DEFINITION_CHANGED`.

- save-and-run-scripts: A supplied `args_schema` must be a JSON Schema object with root `type: "object"`, at most 8 KiB in compact UTF-8 JSON and at most eight nested schema levels below the root. Each schema node has one `type` from `null`, `boolean`, `integer` (signed 64-bit), `string`, `array`, or `object`. Object nodes may use `properties` (named child schemas), `required` (distinct declared names), and boolean `additionalProperties` (default true). Array nodes use `items` (one child schema). Reject every other keyword or shape at save with `VALIDATION_ERROR`.

- save-and-run-scripts: An omitted or null schema accepts the same plain bound values as inline execution. A schema mismatch returns `VALIDATION_ERROR` before Python starts.
## Notes

The eval run used system Python 3.8.2 and failed the scheduled-coordination
fixture on dictionary union syntax. The final verification uses Python 3.11.

## Audit

No findings; checked CV-008, CV-029, CV-034, CV-035
## Provenance

- evals 2026-12-07T08:27:28.993332Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=226 failing=1 passing=224
- audit 2026-12-07T08:27:44.7967Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-07T08:29:53.826549Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=226 failing=0 passing=225
