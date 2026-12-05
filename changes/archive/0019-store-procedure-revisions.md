---
module: vault
phase: applied
run: 20261205T091303-63af0e010cddec81d08f9be7
---

## Motivation

Agents need to store and discover reusable source without changing what another invocation is running.

## Interface

Add a vault-local procedure catalog with immutable source revisions, revision-checked saves, current and historical reads and source-free discovery. Expose a shared argument validator for a resolved schema so stored and bundled procedures use the same rules at invocation. Reject unsupported schema keywords at save time. Provide a capability-narrowed session for the runtime. The runtime supplies the bundled definitions under builtin.*.

## Added

### VLT-026
Saving a user procedure MUST validate the alias, bounded source, description, mode and supported object parameter schema, stamp API version, actor, time, revision and SHA-256 source hash, and use a replayable receipt. Use the same validator for saved and bundled arguments, including nullable fields expressed as a type paired with null. Preserve immutable older revisions and reject stale updates or writes to builtin.*. Reads and discovery are scoped to this vault. Read mode cannot save, and work mode cannot create, replace or downgrade a policy procedure.

### VLT-027
Narrowing a bound session to a procedure mode MUST enforce the lesser of caller and procedure authority across semantic operations, including batches, while retaining vault, actor, deadline and commit reporting.

## Modified

## Removed

## Decisions

- User aliases have 1 to 128 ASCII bytes in dot-separated segments. Each segment starts with a lowercase letter and may continue with lowercase letters, digits, underscores, or hyphens. Source must be nonblank and fit within 256 KiB of UTF-8, matching the local program limit. Descriptions must be nonblank.
- The parameter schema has an object root and an explicit `type` at each node. It supports the JSON types plus `integer`, optional string `description`, object `properties`, `required` and boolean `additionalProperties`, and array `items` as a single schema. Additional properties are allowed when the keyword is omitted.
- The catalog uses `MissingItem`, `MissingRevision`, and `RevisionConflict` with the alias in `item_id`. Invalid schemas report `parameters`, invalid argument data reports `args`, and attempts to save in the reserved namespace report `alias`.
- A nullable field accepts its declared type or null, in either order in the two-element type array. The root remains an object.

## Notes

- Fireweed accepted the fail-first catalog and mode evals. A separate real Monty run against the first catalog implementation returned VALIDATION_ERROR for parameters when saving the discovered builtin.inbox definition. The catalog eval now saves that nullable schema and exercises both valid branches and invalid values.
- The disposable catalog delegates are in packages/vault/src/internal/procedures.rs. The schema setup belongs to packages/vault/src/internal.rs.
## Provenance

- evals 2026-12-05T09:13:53.087101Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=72 failing=6 passing=66
- audit 2026-12-05T09:14:18.126719Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T09:15:34.482469Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=133 failing=0 passing=133

## Audit

No findings; checked VLT-026, VLT-027
