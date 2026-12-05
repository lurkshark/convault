---
module: interchange
set:
    depends_on: [vault]
    interface: [src/lib.rs, Cargo.toml]
---

## Motivation

Operators need portable Markdown they can inspect, edit and carry into another vault.

## Interface

Provide filesystem export, import planning and verified apply using the vault snapshot operations. Read and write the handoff OKF v0.3 / profile v0.2 layout, including its YAML frontmatter. The plan records its version, actual input hashes, destination identity/epoch, record base revisions and a reviewable action/conflict report. Apply reads and validates the actual inputs again. Use the supplied seven-kind bundle as a retained compatibility case.

## Added

### new:okf-bundle
Export and import MUST round-trip the seven-kind fixture and a live vault with an older, transitively pinned Assessment basis. Preserve stable IDs, source selectors, typed links, safe unknown extensions, procedure source and distinct historical bodies. Manifest hashes and versioned history paths identify the bounded snapshot.

### new:verified-plan
Planning and apply MUST reject duplicate identities, escaping or symlink inputs, invalid version mappings and unresolved references. Bind plans to input bytes including manifest, plan version, expected revisions, destination vault and epoch. Changed content or stale destination revisions require a new plan. Apply exactly the verified bytes in one bounded batch.

## Modified

## Removed

## Decisions
