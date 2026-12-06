---
module: context-vault
---

## Motivation

A planner must resume an interrupted filtered scan without skipping inputs or treating its own acknowledgement as new work.

## Interface

Extend changes and expose get_checkpoint and put_checkpoint to direct dispatch and checked ctx per chapter 03. Use the item discovery filters relevant to events (including kind, state, tags_all, origin and source_id), reject unsupported filters. Match immutable event payloads, exact historical versions and associations as of the event. Include source_observation as kind observation and for its newly associated source. Bound events scanned per page even if zero match. Preserve valid legacy unfiltered tokens. Bind tokens to vault/epoch, subscription and normalized filters. Validate token purpose and position. Checkpoint version 0 starts with null cursor. Store resume token by CAS with filters and processor_version; require explicit reset_reason and boundary for reinterpretation or rewind. Reject invalid bindings and stale version without changing existing progress. Exercise a fresh process crossing empty pages and writes above high water, retries and resets.

## Added

### new:checkpoint-filtered-changes
Filtered changes MUST advance by scanned position through an immutable fixed window. Only a checkpoint cursor may acknowledge a position for its bound consumer, filters and epoch. A CAS write stores that position and a subsequent poll opens a fresh window. Reads, receipts and acknowledgements emit no events.

## Modified

## Removed

## Decisions
