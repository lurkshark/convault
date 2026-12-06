---
module: context-vault
---

## Motivation

Callers need to reuse checked Python compositions and know which immutable source revision ran. Chapter 5 requires a saved ceiling, value-bound args and the same fresh session used for inline execution.

## Interface

Expose save_script, read_script and list_scripts through direct dispatch and checked ctx. Save under work grant with alias, description, code, expected_revision (zero for creation), max_capabilities and optional bounded args_schema. Use an explicitly documented JSON Schema subset for object arguments with named fields, primitive/container types and required fields. Reject unsupported schema shapes at save. Require the ceiling to be a subset of the saving invocation, reserve worker.next and planner.inbox, bound catalog results, and preserve source history and stale-revision conflicts. Offer read-only /scripts discovery and source via the virtual file adapter. Resolve cv run ALIAS once, optionally pin --revision, return alias and revision in the execution envelope even when a resolved program fails, and bind runtime data in args. Apply caller/ceiling intersection and validate args before any guest effects. Keep both builtins' existing argument rules, result budgets and capabilities through this path. No nested execution, semantic event, execution on save/read or persistent Python state.

## Added

### new:saved-script-catalog
Saved scripts MUST have immutable source revisions, compare-and-swap edits, reserved builtins, bounded discovery, and a declaration of capabilities no greater than those of the work-authorized save invocation.

### new:saved-script-dispatch
An explicit named invocation MUST resolve one revision, report it after resolution, validate bound args, and run in the ordinary fresh session with the intersection of caller grants and script ceiling. Catalog reads and saves do not execute source.

## Modified

## Removed

## Decisions
