---
module: context-vault
phase: applied
run: 20261206T001535-8eed25061feed362ecadf5e3
---

## Motivation

The canonical relationships contract lets a planner use list_links to find evidence acquired through a Source. A second Source that acquired an existing Observation appears in the source_id filter and changes, yet list_links currently omits its connection to that Observation.

## Interface

Use the existing list_links operation on the Rust service and checked CLI. Derive a source_observation edge from the durable first association for each Source and Observation pair. Its source_ref is the exact Source ref and its target_ref is the exact Observation ref recorded at acquisition. Treat the separate Observation.source_ref authored field as its own edge with its existing direction. Preserve the per-page record and byte limits and report a continuation when more edges remain.

## Added

### CV-015
list_links MUST expose each durable source_observation association once, outbound from its Source and inbound to its Observation, including both-direction queries. Return its acquisition-time endpoint revisions after either item changes. Page the combined authored and acquisition links without skips or duplicates on an unchanged vault.

## Modified

## Removed

## Decisions

## Notes

- `fireweed verify traverse-acquisition-links` passed the fail-first gate with
  Monty 1.7.0. The full nextest run had 84 passing existing evals and three
  failing CV-015 evals.
- The Rust service returned zero outbound links for the second Source after
  both endpoints advanced beyond their acquisition revisions. The checked CLI
  returned one of three links with a record limit of one and no continuation.
  With a record limit of 200 and 72 combined links exceeding the reply byte
  budget, the Rust service returned only the 36 authored links and no
  continuation.
- `packages/context-vault/src/internal/store/discovery.rs` is
  implementation-writable for reading durable acquisition edges and including
  them with authored edges in pagination. `list_links` already routes both
  public entry points to that file.
## Audit

No findings; checked CV-015
## Provenance

- evals 2026-12-06T00:19:23.744141Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=87 failing=3 passing=84
- audit 2026-12-06T00:19:41.119236Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T00:20:59.618419Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=87 failing=0 passing=87

