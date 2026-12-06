---
audit_rounds: 1
module: context-vault
phase: audit
run: 20261206T100727-d3a46b24c1e9bde667aa075c
---

## Motivation

Section 6 of the scheduled coordination addendum requires the coordinator to distinguish an incomplete intake scan from a successful empty scan and to identify coverage recorded against old instructions.

## Interface

The read-only get_source_progress operation retains its existing normalized scope and checkpoint fields. It also returns checked_at, current_source_ref, source_state, latest_scan and latest_complete. Each nullable scan summary includes scan_id, outcome, recorded_at, exact source_ref, coverage and definition_compatible. Select the most recently committed matching scan for each summary, by Source ID, stream, purpose and normalized parameters, independently of checkpoint advances. A scan is compatible only with the current active exact Source revision. Source-less scans never match. A reply that exceeds the existing callback budget returns BUDGET_EXCEEDED. Scan mutation receipts and checkpoint behavior retain their existing shape and semantics.

## Added

### CV-043
Reading an exact Source stream scope MUST independently expose the latest scan and latest known complete coverage with attribution, compatibility with the current Source, and the existing checkpoint even when a newer capture is partial or unavailable or the Source has changed.

## Modified

## Removed

## Decisions

- Request the scan projection with `include_scans=true`. The default read and mutation receipt keep the original checkpoint-only shape.
## Audit

- CV-043: "Reading an exact Source stream scope MUST independently expose the latest scan and latest known complete coverage with attribution, compatibility with the current Source, and the existing checkpoint even when a newer capture is partial or unavailable or the Source has changed." — Assert the complete report's coverage, the latest report's timestamp and exact Source reference, and that a newer unavailable report preserves the prior complete coverage and checkpoint.
## Provenance

- evals 2026-12-06T10:10:03.278867Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=213 failing=2 passing=211
- audit 2026-12-06T10:12:01.409225Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-06T10:12:46.837289Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=213 failing=1 passing=212

