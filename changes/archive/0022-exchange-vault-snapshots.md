---
module: vault
phase: applied
run: 20261205T155253-dd4a8c9dce4501f17cccb1ef
set:
    interface:
        - src/lib.rs
        - src/records.rs
        - src/planning.rs
        - src/work.rs
        - src/portability.rs
---

## Motivation

A caller moving work needs the exact basis of a decision and a safe way to adopt records without transferring ownership.

## Interface

Expose a bounded, consistent snapshot of current records plus the transitive closure of their pinned targets, portable work details and saved procedures. Accept a bounded import batch through a bound session, with a read-only planning operation and atomic apply. Keep stable IDs in the new namespace, validate record envelopes, typed references, payloads, source identities and business keys, map represented revisions and retain extension/provenance data per version. Existing typed reads, deduplication, briefs, procedure invocation and lifecycle operations must work on imported data.

## Added

### VLT-028
A portable snapshot MUST include all seven kinds, current procedure definitions, selectors, typed links, extensions and exact historical link closure. Visit each version once and reject over-limit snapshots. Include claimed state marked for reconciliation and meaningful task results and goal resolutions while omitting live ownership, tokens, receipts and telemetry.

### VLT-029
Planning MUST report creates, updates, unchanged entries and blocking conflicts. Atomic apply MUST recheck destination identity/epoch, expected revisions, exact version mappings, authority, duplicate IDs, unresolved or wrong-kind references and domain invariants. For foreign snapshots stamp local authorship and retain origin versions as provenance. Reconcile claimed work to blocked with a reason. Preserve policy only on explicit adoption with policy capability. Store validated procedure source without executing it.

### VLT-030
Same-origin imports MUST compare base revisions and accept only authorized authored edits. Preserve immutable observations, protected metadata, workflow state, epoch and unrelated claims. Preserve safe unknown extensions across export. Failures leave records, authority, receipts and feed intact.

## Modified

## Removed

## Decisions

- The default bounds are 1,000 record versions, 100 current procedures and 8 MiB of compact UTF-8 JSON. Export callers can tighten each bound, and historical targets count against the same version limit as current records.
- A current record's envelope revision serves as the base revision for same-origin edits. Import plans bind the supplied batch to the destination vault and epoch and report blocking conflicts with a code and subject.
- Foreign policy records and policy-mode procedures are staged unless a policy session explicitly adopts them. Successful apply uses one actor-scoped request receipt.

## Notes

- `fireweed verify exchange-vault-snapshots` accepted the fail-first run. Nextest reported 72 passing existing vault evals and nine expected failures across VLT-028, VLT-029 and VLT-030. The new evals reached the export or planning stub after building fixtures through public vault operations.
- The export, planning and apply stubs are in `packages/vault/src/internal/portability.rs`. The implementation phase can replace all three entry points and add helpers under `packages/vault/src/internal/` without editing the public interface.
## Audit

No findings; checked VLT-028, VLT-029, VLT-030
## Provenance

- evals 2026-12-05T16:03:21.979249Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=81 failing=9 passing=72
- audit 2026-12-05T16:04:05.339367Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T16:22:08.327446Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=163 failing=0 passing=163

