---
audit_rounds: 1
module: vault
phase: applied
run: 20261205T072528-ac38da34f819fbb1e12df9d1
---

## Motivation

After competing requests or a lost reply, the host needs an accurate account of the writes acknowledged by this invocation. The process deadline must also govern time spent waiting for SQLite.

## Interface

Extend the selected session with an invocation-scoped way to receive compact commit information and supply an absolute monotonic deadline. Preserve the session's vault, actor, mode and the ordinary operation results. The runtime uses this interface to retain receipts before converting results for Python. A subsequent invocation starts with its own deadline and empty receipt list.

## Added

### VLT-021
The host MUST be able to observe each successful mutation's operation, request ID and original-commit or replay outcome from the transaction that resolved it. Concurrent identical requests from the same actor report exactly one original commit. Batch children, failed writes and reads produce no entries. Historical results stay identical. Publish the outcome after durable commit or confirmed replay, before any guest-side conversion.

### VLT-022
An invocation deadline MUST limit read and write lock waits, including contention for the same handle, to the smaller of the handle's configured wait and the remaining invocation time. An expired invocation cannot start or commit a new mutation. Stop long-running SQLite statements at the deadline. Distinguish a busy lock from an exhausted invocation deadline. Preserve earlier committed receipts, leave failed writes uncommitted, and preserve the original wait budget for ordinary callers.

## Modified

## Removed

## Decisions

- `VaultSession::with_invocation` binds a monotonic `Instant` and a synchronous host observer. The observer receives a `CommitReceipt` with `operation`, `request_id`, and `replayed`.
- The Rust diagnostic for exhausted invocation time is `VaultError::DeadlineExceeded`.

## Notes

A shared-handle change-feed read with a 40 ms deadline returned success after 2.008 seconds while another caller held the connection. The four original invocation evals also exercise concurrent replay identity, deadline rollback and independent writer contention.
The corrected provider passed all 23 continuation cases, including the new shared-handle read and in-progress eligibility scan checks. All session reads and writes use the same deadline-aware connection access.

## Provenance

- evals 2026-12-05T07:26:28.468667Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=56 failing=5 passing=51
- audit 2026-12-05T07:27:06.226832Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-05T07:27:31.711541Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=57 failing=6 passing=51
- audit 2026-12-05T07:27:52.162273Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T07:29:35.515028Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=83 failing=0 passing=83

## Audit

No findings; checked VLT-021, VLT-022
