---
bases:
    CV-005: 5ad98086
module: context-vault
---

## Motivation

The host currently stops polling the interrupt and deadline after receiving the final Monty value. A caller can receive success after its deadline while the host expands the result into JSON. The runtime contract includes host work in the invocation deadline.

## Interface

Keep the same public runners and failure categories. Observe interruption and the invocation deadline from checkout acquisition through bound input construction, turn processing and final value conversion. Keep conversion work bounded between checks, preserve result size and depth checks, and avoid leaving background conversion work after return. Cleanup has its own finite budget. Exercise the point where the worker has returned a value and host work is still pending, using a deterministic test where possible.

## Added

## Modified

### CV-005
Invocations MUST start with fresh globals. Interrupting an executing worker MUST return an interruption outcome with its observed exit confirmation. After confirmed cleanup the next session can complete a typed callback without access to the interrupted session's globals. Caller interruption and the active checkout deadline MUST remain effective through host value conversion, including when the deadline has already elapsed before the first turn.

## Removed

## Decisions
