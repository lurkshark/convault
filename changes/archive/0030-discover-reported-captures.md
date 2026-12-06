---
bases:
    CV-027: 7655db20
module: context-vault
phase: applied
run: 20261206T052053-64eac8c03228708a0c68fa52
---

## Motivation

A second Source can retrieve an Observation that another poller has already stored. Chapter 3 requires a Source-bearing report to establish the acquisition. At ee5b973 the report succeeded and a fresh CLI reader saw zero events after the preceding watermark. A planner subscribed to the second Source would skip that evidence.

## Interface

record_scan uses the report's exact Source and Observation revisions for the first association of each pair. Reuse the acquisition relationship shared with create_item. Stage new associations in the same transaction as the scan, progress and receipt. Return the last new sequence in the receipt when a report adds any associations. A later report, a capture of an existing pair, and replay keep the original acquisition refs. Source-less reports add no association. Validate all refs and progress claims before a successful commit. Verify discovery through changes, list_items and list_links and rollback on a rejected scan. The only semantic event produced by a scan is the first discovery of each pair.

## Added

## Modified

### CV-027
Source scan reports MUST distinguish complete, partial and unavailable coverage. Only a compatible current definition and expected progress revision may advance the scoped opaque cursor after exact Observation refs resolve. Failed advancement preserves prior coverage. A Source-bearing report establishes each missing acquisition with one discovery event pinned to its reported refs. Repeated acquisitions and other bookkeeping emit no event.

## Removed

## Decisions

## Notes

- `fireweed verify discover-reported-captures` passed the evals gate.
  The module eval hook ran 175 tests against `12dbc2a` with Monty 1.7.0.
  All 173 existing tests passed. Both new CV-027 tests reached successful scan
  responses and failed on missing discovery events. The fresh Source subscription
  returned zero of two expected events. The retry after rejected scans and an
  injected precommit rollback advanced progress but returned zero of one expected
  event in the unfiltered feed.
- The evals use checked `cv exec` and the retained `VaultStore` API. The
  implementation-writable scan handler is `packages/context-vault/src/internal/store/scans.rs`.
  `packages/context-vault/src/internal/store/capture.rs` owns the shared acquisition
  writer and mutation receipt transaction. The existing public entry points
  exercise the missing behavior without a stub.
- Implementation verification passed all 175 evals with Monty 1.7.0. The two
  discovery evals covered exact refs in `changes`, `list_items`, and `list_links`,
  and confirmed rollback on rejected scans and an injected precommit failure.
## Audit

No findings; checked CV-027
## Provenance

- evals 2026-12-06T05:24:43.062086Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=175 failing=2 passing=173
- audit 2026-12-06T05:25:04.163229Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T05:27:45.170166Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=175 failing=0 passing=175

