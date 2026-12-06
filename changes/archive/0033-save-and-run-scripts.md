---
module: context-vault
phase: applied
run: 20261206T065624-4c685478413a353c32e39d41
---

## Motivation

Callers need to reuse checked Python compositions and know which immutable source revision ran. Chapter 5 requires a saved ceiling, value-bound args and the same fresh session used for inline execution.

## Interface

Expose save_script, read_script and list_scripts through direct dispatch and checked ctx. Save under work grant with alias, description, code, expected_revision (zero for creation), max_capabilities and optional bounded args_schema. Use an explicitly documented JSON Schema subset for object arguments with named fields, primitive/container types and required fields. Reject unsupported schema shapes at save. Require the ceiling to be a subset of the saving invocation, reserve worker.next and planner.inbox, bound catalog results, and preserve source history and stale-revision conflicts. Offer read-only /scripts discovery and source via the virtual file adapter. Resolve cv run ALIAS once, optionally pin --revision, return alias and revision in the execution envelope even when a resolved program fails, and bind runtime data in args. Apply caller/ceiling intersection and validate args before any guest effects. Keep both builtins' existing argument rules, result budgets and capabilities through this path. No nested execution, semantic event, execution on save/read or persistent Python state.

## Added

### CV-034
Saved scripts MUST have immutable source revisions, compare-and-swap edits, reserved builtins, bounded discovery, and a declaration of capabilities no greater than those of the work-authorized save invocation.

### CV-035
An explicit named invocation MUST resolve one revision, report it after resolution, validate bound args, and run in the ordinary fresh session with the intersection of caller grants and script ceiling. Catalog reads and saves do not execute source.

## Modified

## Removed

## Decisions

- Script aliases begin with an ASCII lowercase letter and contain at most 64 bytes of ASCII lowercase letters, digits, dots, hyphens, and underscores. `worker.next` and `planner.inbox` are read-only catalog entries at application revision 1, and saving either alias returns `VALIDATION_ERROR`.
- `save_script` uses the ordinary actor-scoped `request_id` receipt contract, with `max_capabilities` treated as a set. A stale save returns `REVISION_CONFLICT` with `details.current_revision` (zero for an absent alias), and missing definitions or revisions return `NOT_FOUND`.
- `list_scripts` uses the ordinary bounded `{items, next_cursor, truncated}` page with a default limit of 50 and a maximum of 200 entries. Each entry exposes the current definition, and a page including its callback envelope fits within 1 MiB of compact JSON.
- The virtual file adapter lists `/scripts/index.md` and `/scripts/<alias>.py` under `/scripts/*` and links the scripts index from `/index.md`. A source path returns the exact Python text and its revision through the ordinary `read_text` slice envelope.
- A supplied `args_schema` must be a JSON Schema object with root `type: "object"`, at most 8 KiB in compact UTF-8 JSON and at most eight nested schema levels below the root. Each schema node has one `type` from `null`, `boolean`, `integer` (signed 64-bit), `string`, `array`, or `object`. Object nodes may use `properties` (named child schemas), `required` (distinct declared names), and boolean `additionalProperties` (default true). Array nodes use `items` (one child schema). Reject every other keyword or shape at save with `VALIDATION_ERROR`.
- An omitted or null schema accepts the same plain bound values as inline execution. A schema mismatch returns `VALIDATION_ERROR` before Python starts.
- A resolved `cv run` reports top-level `alias` and `revision`, including after argument validation, worker selection, typing, or guest failure. An unresolved alias or revision returns `NOT_FOUND` without reporting a resolved revision.

## Notes

- The Fireweed Cargo eval hook ran with Monty 1.7.0. All 186 existing evals passed. Six CV-034 evals and seven CV-035 evals failed against the current implementation. Direct dispatch rejected `save_script` as unknown, checked `ctx.save_script` produced `TYPING_ERROR` for an unresolved member, and both builtin run evals reached the existing CLI path and failed on missing resolved alias metadata.
- The planner budget fixture exceeded 1 MiB in the combined result while fitting the existing callback budgets. The existing builtin returned the fixture successfully before the new assertion checked its alias and revision.
- The Cargo boundary hook, formatting check, Clippy with warnings denied, and `git diff --check` passed.
- CV-034 can use the existing `VaultStore::dispatch` and checked `ctx` entry points through `src/internal/dispatch.rs`, `src/internal/execute.rs`, and `src/internal/execute/arguments.rs`. Script persistence, migrations, receipts, and virtual discovery can live in `src/internal/store.rs` and `src/internal/store/`. CV-035 can use `src/internal/probe.rs` for named resolution and reporting and `src/internal/execute.rs` for the existing checked session. Those files are implementation-writable, and the evals compile through the existing public entry points.
## Audit

No findings; checked CV-034, CV-035
## Provenance

- evals 2026-12-06T07:04:21.79189Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=199 failing=13 passing=186
- audit 2026-12-06T07:04:51.398801Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T07:12:26.522448Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=199 failing=0 passing=199

