---
depends_on: []
id_prefix: CV
interface:
    - src/lib.rs
    - src/bin/cv.rs
name: context-vault
---

# context-vault

## Specs

### CV-001
With a matching worker, a checked program MUST be able to import ctx, use its supplied module stub, and pass the caller's bound args body to fixture_add_observation. A subsequent fixture_read_record in the same invocation returns the same plain nested record including body, integer revision, tags and source provenance. The host returns the guest's final plain value. The cv probe exits successfully on the supplied roundtrip.py fixture and reports its result.

### CV-002
The host MUST require an existing absolute worker executable whose successful version response matches monty-runtime 1.7.0. Missing, relative and incompatible worker paths fail before guest execution.

## Decisions

- roundtrip-monty-callback: Worker validation failures return `FixtureError::Worker` with the requested path. Guest execution failures return `FixtureError::Execution`.
