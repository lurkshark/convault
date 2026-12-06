---
module: context-vault
---

## Motivation

The canonical relationships contract lets a planner use list_links to find evidence acquired through a Source. A second Source that acquired an existing Observation appears in the source_id filter and changes, yet list_links currently omits its connection to that Observation.

## Interface

Use the existing list_links operation on the Rust service and checked CLI. Derive a source_observation edge from the durable first association for each Source and Observation pair. Its source_ref is the exact Source ref and its target_ref is the exact Observation ref recorded at acquisition. Treat the separate Observation.source_ref authored field as its own edge with its existing direction. Preserve the per-page record and byte limits and report a continuation when more edges remain.

## Added

### new:traverse-acquisitions
list_links MUST expose each durable source_observation association once, outbound from its Source and inbound to its Observation, including both-direction queries. Return its acquisition-time endpoint revisions after either item changes. Page the combined authored and acquisition links without skips or duplicates on an unchanged vault.

## Modified

## Removed

## Decisions
