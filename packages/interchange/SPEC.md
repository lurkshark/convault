---
depends_on:
    - vault
id_prefix: OKF
interface:
    - src/lib.rs
    - Cargo.toml
name: interchange
---

# interchange

## Specs

### OKF-001
Export and import MUST round-trip the seven-kind fixture and a live vault with an older, transitively pinned Assessment basis. Preserve stable IDs, source selectors, typed links, safe unknown extensions, procedure source and distinct historical bodies. Manifest hashes and versioned history paths identify the bounded snapshot.

### OKF-002
Planning and apply MUST reject duplicate identities, escaping or symlink inputs, invalid version mappings and unresolved references. Bind plans to input bytes including manifest, plan version, expected revisions, destination vault and epoch. Changed content or stale destination revisions require a new plan. Apply exactly the verified bytes in one bounded batch.

### OKF-003
Import planning and apply MUST reject a read-only historical document whose bytes differ from its manifest hash, identify its path, and leave the destination unchanged. A current document can still be edited and included in a new plan.

## Decisions

- round-trip-okf: Exported manifest hashes describe the files as written. Import planning accepts authored Markdown edits and uses the current file bytes and manifest bytes to compute the plan hashes.

- round-trip-okf: Historical record versions use `history/<id>/<revision>.md`, with each included version covered by the manifest file hashes.
