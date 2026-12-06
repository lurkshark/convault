---
module: context-vault
---

## Motivation

A restarting poller needs to tell durable captures from acknowledged provider coverage.

## Interface

Expose get_source_progress and record_scan through checked ctx and direct dispatch. Follow handoff/examples/README.md and intake_report.json for validation, exact refs, outcomes and progress modes. Bind to Source, definition, stream, purpose and canonical parameters. Preserve the exact historical report with host actor/time. Permit a report against an old or paused Source without advancing current progress. On a definition change require an explicit restart/backfill/boundary with a reason. Reject unavailable or ad hoc advancement and unresolved captures atomically. Distinguish invalid input, incompatible definition and stale CAS from success. A matching receipt replay precedes live validation. Start new scopes at revision 0 and null cursor. Verify safe restart after capture, before reporting, and out-of-order pollers using separate invocations.

## Added

### new:record-source-scans
Source scan reports MUST distinguish complete, partial and unavailable coverage. Only a compatible current definition and expected progress revision may advance the scoped opaque cursor after exact Observation refs resolve. Failed advancement preserves prior coverage. Bookkeeping emits no semantic event.

## Modified

## Removed

## Decisions
