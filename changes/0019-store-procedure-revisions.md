---
module: vault
---

## Motivation

Agents need to store and discover reusable source without changing what another invocation is running.

## Interface

Add a vault-local procedure catalog with immutable source revisions, revision-checked saves, current and historical reads and source-free discovery. Expose a shared argument validator for a resolved schema so stored and bundled procedures use the same rules at invocation. Reject unsupported schema keywords at save time. Provide a capability-narrowed session for the runtime. The runtime supplies the bundled definitions under builtin.*.

## Added

### new:procedure-catalog
Saving a user procedure MUST validate the alias, bounded source, description, mode and supported object parameter schema, stamp API version, actor, time, revision and SHA-256 source hash, and use a replayable receipt. Use the same validator for saved and bundled arguments, including nullable fields expressed as a type paired with null. Preserve immutable older revisions and reject stale updates or writes to builtin.*. Reads and discovery are scoped to this vault. Read mode cannot save, and work mode cannot create, replace or downgrade a policy procedure.

### new:procedure-authority
Narrowing a bound session to a procedure mode MUST enforce the lesser of caller and procedure authority across semantic operations, including batches, while retaining vault, actor, deadline and commit reporting.

## Modified

## Removed

## Decisions
