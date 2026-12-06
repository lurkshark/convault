---
module: context-vault
phase: applied
run: 20261206T002844-d423d89c121026e38ade3e7a
---

## Motivation

A caller reading more events than fit on the first unfiltered changes page receives a next_cursor which the next call rejects. The same happens with the returned checkpoint_cursor. An existing M1 caller cannot follow either advertised token. The handoff distinguishes continuing one read window from starting a new poll.

## Interface

Honor the tokens already emitted by unfiltered changes through the direct API and checked CLI, including when reopened in another process. Bind tokens to the vault, epoch, subscription and empty filters. Keep explicit after_seq for starting a read without a cursor. Reject incompatible or malformed tokens and ambiguous input, preserving the database. Add the documented complete and subscription fields. Scope this fix to the currently supported unfiltered event read. Consumer checkpoint storage, filtered feeds and planner workflows belong to M3.

## Added

### CV-017
An unfiltered changes page MUST report its subscription, high_water, scanned_through and complete flag. A returned next_cursor resumes within the same high water. A checkpoint_cursor resumes after the last scanned sequence with a fresh high water. Reject invalid or mismatched cursors and a cursor combined with explicit after_seq. Fresh CLI processes can traverse every event once across pages despite intervening writes.

## Modified

## Removed

## Decisions

## Notes

- `fireweed verify resume-unfiltered-events` passed the evals gate with
  Monty 1.7.0. Nextest ran 99 tests. All 94 existing evals and the new
  cursor-rejection eval passed. Four CV-017 evals failed on the current reader.
- The direct API and a fresh checked CLI process rejected a returned
  continuation with `VALIDATION_ERROR`. The empty page omitted `subscription`
  and `complete`. A separate pre-change CLI run confirmed that the cursor
  fixtures match the emitted `next_cursor` and `checkpoint_cursor` byte for
  byte and that a fresh CLI process rejects both tokens.
- `packages/context-vault/src/internal/execute/arguments.rs` and
  `packages/context-vault/src/internal/dispatch.rs` are implementation-writable
  for validating cursor arguments and passing them through both entry points.
  `packages/context-vault/src/internal/store/capture.rs` is implementation-writable
  for validating stored cursor claims, applying the read window and returning
  page metadata. The current reader supplies the fail-first behavior.
- `fireweed verify resume-unfiltered-events` passed the implementation gate
  with Monty 1.7.0. A separate checked CLI run verified pagination across
  a sequence gap, rejection of missing continuation endpoints, and round-trip
  of a checkpoint from an explicit `after_seq` above the current high water.
## Audit

No findings; checked CV-017
## Provenance

- evals 2026-12-06T00:32:45.27306Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=99 failing=4 passing=95
- audit 2026-12-06T00:33:04.159687Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T00:36:29.42134Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=99 failing=0 passing=99

