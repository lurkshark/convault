---
module: runtime
---

## Motivation

A caller needs reproducible saved programs and bounded evidence through either retrieval interface.

## Interface

Expose the handoff guest signatures for retrieval, checks and procedures, and a Rust run entry point returning execution metadata and commit references. Provide inspectable guest stubs and describe from the dispatch signatures. Use production Monty sessions. Count bytes delivered by host reads to the guest separately from the final serialized guest answer so a caller can measure retrieval cost. Use one host-assigned invocation identity across all of its reads. Both OS and direct readers can start at /index.md. Keep the existing execute and execute_with_receipts interfaces usable by prior callers, including app’s error envelopes.

## Added

### new:run-procedures
Resolve and pin one compatible procedure revision and hash before execution. Validate args against its saved parameter schema, inject them as data in a fresh Monty session and apply the caller/procedure mode intersection. A top-level exec can call run_procedure under the same invocation budgets and receipt accounting. Reject a procedure calling another procedure. Reports MUST identify the resolved revision and hash, host calls and returned bytes, preserving earlier receipts on failure.

### new:retrieve-from-guest
Guests MUST get bounded search, exact records and revisioned Markdown through direct helpers and the read-only virtual filesystem. Both read paths share vault selection and accounting. Deny writes through virtual files, unsupported OS operations, arbitrary SQL and caller-supplied host metadata. Expose attributed check reporting. describe, catalog discovery and generated or verified stubs must agree with callable signatures, including injected args.

### new:run-builtins
Provide the six reserved built-ins specified in handoff/docs/04-retrieval-procedures-and-interchange.md with discoverable schemas, modes and pinned source that can be saved verbatim under a user alias. worker.next MUST use the atomic claim and return mandatory guidance. A later brief failure retains its claim receipt and recoverable token. Other aliases return bounded inbox, goal and Assessment briefs, changes and due review results including explicitly stale evidence. Expose a continuation when a filtered scan has further candidates.

## Modified

## Removed

## Decisions

- For `builtin.review_due`, an Observation explicitly reported stale by a `record_check` with scope `freshness` and outcome `contradicted` is due for review. A later confirmed freshness report for that content revision clears the signal. Expose this convention in discovery and keep unrelated check scopes independent.
