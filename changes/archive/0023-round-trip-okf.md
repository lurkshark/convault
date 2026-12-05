---
module: interchange
phase: applied
run: 20261205T162220-8c2504ae91eda4e4884eff44
set:
    depends_on:
        - vault
    interface:
        - src/lib.rs
        - Cargo.toml
---

## Motivation

Operators need portable Markdown they can inspect, edit and carry into another vault.

## Interface

Provide filesystem export, import planning and verified apply using the vault snapshot operations. Read and write the handoff OKF v0.3 / profile v0.2 layout, including its YAML frontmatter. The plan records its version, actual input hashes, destination identity/epoch, record base revisions and a reviewable action/conflict report. Apply reads and validates the actual inputs again. Use the supplied seven-kind bundle as a retained compatibility case.

## Added

### OKF-001
Export and import MUST round-trip the seven-kind fixture and a live vault with an older, transitively pinned Assessment basis. Preserve stable IDs, source selectors, typed links, safe unknown extensions, procedure source and distinct historical bodies. Manifest hashes and versioned history paths identify the bounded snapshot.

### OKF-002
Planning and apply MUST reject duplicate identities, escaping or symlink inputs, invalid version mappings and unresolved references. Bind plans to input bytes including manifest, plan version, expected revisions, destination vault and epoch. Changed content or stale destination revisions require a new plan. Apply exactly the verified bytes in one bounded batch.

## Modified

## Removed

## Decisions

- Exported manifest hashes describe the files as written. Import planning accepts authored Markdown edits and uses the current file bytes and manifest bytes to compute the plan hashes.
- Historical record versions use `history/<id>/<revision>.md`, with each included version covered by the manifest file hashes.

## Notes

- `cargo test --offline -p interchange --test round_trip_okf` compiled all eight evals. Both OKF-001 evals and all six OKF-002 evals reached the disposable export or planning stubs and failed as expected.
- `fireweed verify round-trip-okf` passed the evals phase with eight fail-first cases. Fireweed reported its eval-to-disposable line ratio warning while the implementation consists of stubs.
- The implementation phase can replace the export, planning and apply stubs in `packages/interchange/src/internal.rs` and add helpers under `packages/interchange/src/internal/`. The retained signatures and plan types are in `packages/interchange/src/lib.rs`.
## Provenance

- evals 2026-12-05T16:29:43.001797Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=8 failing=8 passing=0
- audit 2026-12-05T16:30:01.41078Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T16:39:57.899994Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=8 failing=0 passing=8

## Audit

No findings; checked OKF-001, OKF-002
