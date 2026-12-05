---
module: interchange
phase: applied
run: 20261205T171551-a30c2ffe408bd7d4a826744e
---

## Motivation

A planner uses a pinned Assessment as the basis of a decision. In a copy of the seven-kind bundle containing a newer Assessment and its earlier revision under history, changing the historical Markdown before planning produced a conflict-free plan in a fresh destination. That plan attributed the changed text to the original revision.

## Interface

Use the manifest SHA-256 as the base for read-only historical documents. Check it while loading the bounded bytes used by plan and apply. Keep the existing edit workflow for current Markdown documents. Report the affected history path so the caller can recover the original file.

## Added

### OKF-003
Import planning and apply MUST reject a read-only historical document whose bytes differ from its manifest hash, identify its path, and leave the destination unchanged. A current document can still be edited and included in a new plan.

## Modified

## Removed

## Decisions

## Notes

- The fail-first case changed the body of a previously exported historical Assessment. A new plan succeeded with zero conflicts. The destination had no prior copy against which to compare the substituted content.
- Running the previous fixture evals from two successive scratch directories with one Cargo target reproduced a missing-file failure after the first directory moved. The fixture locator now uses the active package working directory.
## Provenance

- evals 2026-12-05T17:16:34.994619Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=9 failing=1 passing=8
- audit 2026-12-05T17:16:47.902451Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T17:17:47.82538Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=30 failing=0 passing=30

## Audit

No findings; checked OKF-003
