---
module: runtime
---

## Motivation

A caller needs reproducible saved programs and bounded evidence through either retrieval interface.

## Interface

Expose the handoff guest signatures for retrieval, checks and procedures, and a Rust run entry point returning execution metadata and commit references. Provide inspectable guest stubs and describe from the dispatch signatures. Verify behavior with the pinned Monty worker.

## Added

### new:run-procedures
Resolve and pin one compatible procedure revision and hash before execution. Validate args against its saved parameter schema, inject them as data in a fresh Monty session and apply the caller/procedure mode intersection. Reject nested procedure calls. Reports MUST identify the resolved revision and hash, host calls and returned bytes, preserving earlier receipts on failure.

### new:retrieve-from-guest
Guests MUST get bounded search, exact records and revisioned Markdown through direct helpers and the read-only virtual filesystem. Both read paths share vault selection and accounting. Deny writes through virtual files, unsupported OS operations and arbitrary SQL. Expose attributed check reporting. describe, catalog discovery and generated or verified stubs must agree with callable signatures, including injected args.

### new:run-builtins
Provide the six reserved built-ins specified in handoff/docs/04-retrieval-procedures-and-interchange.md with discoverable schemas, modes and pinned source. worker.next MUST use the atomic claim and return mandatory guidance. A later brief failure retains its claim receipt and recoverable token. Other aliases return bounded inbox, goal and Assessment briefs, changes and due review results.

## Modified

## Removed

## Decisions
