---
module: interchange
---

## Motivation

A planner uses a pinned Assessment as the basis of a decision. In a copy of the seven-kind bundle containing a newer Assessment and its earlier revision under history, changing the historical Markdown before planning produced a conflict-free plan in a fresh destination. That plan attributed the changed text to the original revision.

## Interface

Use the manifest SHA-256 as the base for read-only historical documents. Check it while loading the bounded bytes used by plan and apply. Keep the existing edit workflow for current Markdown documents. Report the affected history path so the caller can recover the original file.

## Added

### new:verify-pinned-file
Import planning and apply MUST reject a read-only historical document whose bytes differ from its manifest hash, identify its path, and leave the destination unchanged. A current document can still be edited and included in a new plan.

## Modified

## Removed

## Decisions
