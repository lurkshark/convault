---
module: vault
set:
    interface: [src/lib.rs, src/records.rs, src/planning.rs, src/work.rs, src/portability.rs]
---

## Motivation

A caller moving work needs the exact basis of a decision and a safe way to adopt records without transferring ownership.

## Interface

Expose a bounded, consistent snapshot of current records plus the transitive closure of their pinned targets, portable work details and saved procedures. Accept a bounded import batch through a bound session, with a read-only planning operation and atomic apply. Keep stable IDs in the new namespace, validate record envelopes, typed references, payloads, source identities and business keys, map represented revisions and retain extension/provenance data per version. Existing typed reads, deduplication, briefs, procedure invocation and lifecycle operations must work on imported data.

## Added

### new:snapshot
A portable snapshot MUST include all seven kinds, current procedure definitions, selectors, typed links, extensions and exact historical link closure. Visit each version once and reject over-limit snapshots. Include claimed state marked for reconciliation and meaningful task results and goal resolutions while omitting live ownership, tokens, receipts and telemetry.

### new:adopt-snapshot
Planning MUST report creates, updates, unchanged entries and blocking conflicts. Atomic apply MUST recheck destination identity/epoch, expected revisions, exact version mappings, authority, duplicate IDs, unresolved or wrong-kind references and domain invariants. For foreign snapshots stamp local authorship and retain origin versions as provenance. Reconcile claimed work to blocked with a reason. Preserve policy only on explicit adoption with policy capability. Store validated procedure source without executing it.

### new:edit-snapshot
Same-origin imports MUST compare base revisions and accept only authorized authored edits. Preserve immutable observations, protected metadata, workflow state, epoch and unrelated claims. Preserve safe unknown extensions across export. Failures leave records, authority, receipts and feed intact.

## Modified

## Removed

## Decisions
