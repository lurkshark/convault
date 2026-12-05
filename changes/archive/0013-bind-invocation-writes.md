---
module: vault
phase: applied
run: 20261205T064824-d81b751602b6b333cede0dd1
---

## Motivation

After competing requests or a lost reply, the host needs an accurate account of the writes acknowledged by this invocation. The process deadline must also govern time spent waiting for SQLite.

## Interface

Extend the selected session with an invocation-scoped way to receive compact commit information and supply an absolute monotonic deadline. Preserve the session's vault, actor, mode and the ordinary operation results. The runtime uses this interface to retain receipts before converting results for Python. A subsequent invocation starts with its own deadline and empty receipt list.

## Added

### VLT-021
The host MUST be able to observe each successful mutation's operation, request ID and original-commit or replay outcome from the transaction that resolved it. Concurrent identical requests from the same actor report exactly one original commit. Batch children, failed writes and reads produce no entries. Historical results stay identical. Publish the outcome after durable commit or confirmed replay, before any guest-side conversion.

### VLT-022
An invocation deadline MUST limit write lock waits to the smaller of the handle's configured wait and the remaining invocation time. An expired invocation cannot start or commit a new mutation. Distinguish a busy lock from an exhausted invocation deadline. Preserve earlier committed receipts, leave failed writes uncommitted, and preserve the original wait budget for ordinary callers.

## Modified

## Removed

## Decisions

- `VaultSession::with_invocation` binds a monotonic `Instant` and a synchronous host observer. The observer receives a `CommitReceipt` with `operation`, `request_id`, and `replayed`.
- The Rust diagnostic for exhausted invocation time is `VaultError::DeadlineExceeded`.

## Notes

- `fireweed verify bind-invocation-writes --json` accepted the fail-first run with no diagnostics. All 51 existing vault evals passed, and both new evals for each of VLT-021 and VLT-022 failed.
- VLT-021 observed empty receipt lists after successful writes. VLT-022 observed a committed batch after expiry and a contended write that returned `Busy` after about 752 ms with 60 ms remaining in the invocation.
- The invocation binding stub and private session state are in `packages/vault/src/internal/invocation.rs`. The implementation can replace the stub there, forward the bound session through `src/internal/observation.rs`, publish outcomes and guard mutations in `src/internal/requests.rs`, and manage the SQLite lock wait in `src/internal.rs`. These files are writable in the implementation phase.
## Audit

No findings; checked VLT-021, VLT-022
## Provenance

- evals 2026-12-05T06:53:18.16706Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=55 failing=4 passing=51
- audit 2026-12-05T06:53:40.603712Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T06:57:15.957427Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=81 failing=0 passing=81

