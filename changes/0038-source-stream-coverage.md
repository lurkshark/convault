---
module: context-vault
---

## Motivation

Section 6 of the scheduled coordination addendum requires the coordinator to distinguish an incomplete intake scan from a successful empty scan and to identify coverage recorded against old instructions.

## Interface

The read-only get_source_progress operation retains its existing normalized scope and checkpoint fields. It also returns checked_at, current_source_ref, source_state, latest_scan and latest_complete. Each nullable scan summary includes scan_id, outcome, recorded_at, exact source_ref, coverage and definition_compatible. Select the most recently committed matching scan for each summary, by Source ID, stream, purpose and normalized parameters, independently of checkpoint advances. A scan is compatible only with the current active exact Source revision. Source-less scans never match. A reply that exceeds the existing callback budget returns BUDGET_EXCEEDED. Scan mutation receipts and checkpoint behavior retain their existing shape and semantics.

## Added

### new:source-stream-coverage
Reading an exact Source stream scope MUST independently expose the latest scan and latest known complete coverage with attribution, compatibility with the current Source, and the existing checkpoint even when a newer capture is partial or unavailable or the Source has changed.

## Modified

## Removed

## Decisions
