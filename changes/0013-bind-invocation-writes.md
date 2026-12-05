---
module: vault
---

## Motivation

After competing requests or a lost reply, the host needs an accurate account of the writes acknowledged by this invocation. The process deadline must also govern time spent waiting for SQLite.

## Interface

Extend the selected session with an invocation-scoped way to receive compact commit information and supply an absolute monotonic deadline. Preserve the session's vault, actor, mode and the ordinary operation results. The runtime uses this interface to retain receipts before converting results for Python. A subsequent invocation starts with its own deadline and empty receipt list.

## Added

### new:observe-commits
The host MUST be able to observe each successful mutation's operation, request ID and original-commit or replay outcome from the transaction that resolved it. Concurrent identical requests from the same actor report exactly one original commit. Batch children, failed writes and reads produce no entries. Historical results stay identical. Publish the outcome after durable commit or confirmed replay, before any guest-side conversion.

### new:deadline-waits
An invocation deadline MUST limit read and write lock waits, including contention for the same handle, to the smaller of the handle's configured wait and the remaining invocation time. An expired invocation cannot start or commit a new mutation. Stop long-running SQLite statements at the deadline. Distinguish a busy lock from an exhausted invocation deadline. Preserve earlier committed receipts, leave failed writes uncommitted, and preserve the original wait budget for ordinary callers.

## Modified

## Removed

## Decisions
