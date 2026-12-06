---
bases:
    CV-027: 7655db20
module: context-vault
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
