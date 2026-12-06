---
module: context-vault
phase: applied
run: 20261206T063857-10095fc43eab62aeee85ed8e
---

## Motivation

Agents need stable Markdown views of the same local evidence they read through typed callbacks. Chapter 5 requires bounded discovery and historical rendering without access to the real filesystem.

## Interface

Expose read_text, list_paths and search_text through checked ctx and direct VaultStore dispatch with read grant. Use absolute virtual paths for the six item directories, /guidance.md, /history/<id>/<revision>.md, /index.md and per-kind index.md. Also accept an exact local ItemRef as an argument to read_text for historical reads. Return the stable path, visible revision, rendered text and explicit truncation/continuation for sliced reads. Use generated JSON frontmatter followed by the unchanged canonical body, once. List paths with bounded pages and opaque continuations bound to vault, epoch and directory. Search current titles and bodies for a literal lexical phrase with optional kind and bounded excerpts, pages and continuation. Unknown paths and foreign references fail without filesystem fallback. Render only public item/guidance data, never operational tokens, receipt rows or host paths. Keep these reads outside the semantic feed.

## Added

### CV-032
Read-authorized file views MUST expose stable item paths, exact historical revisions, one canonical body, and bounded directory discovery with continuation. Invalid or foreign paths and references fail with no filesystem access or mutation, and rendering excludes live ownership secrets.

### CV-033
Read-authorized lexical search MUST return bounded current exact references and excerpts, support kind filtering and disclose truncated excerpts and additional results.

## Modified

## Removed

## Decisions

- `read_text` accepts a path or ItemRef as its `path` argument and returns `path`, `revision`, `text`, `truncated`, and `next_cursor`. Resume with the same target and the cursor, which can identify a UTF-8 position within a long line. The line range starts at 1 and applies to the rendered document.
- Render item and guidance metadata as a JSON object between two `---` lines, followed immediately by the canonical body. ItemRef reads report the same historical path as the corresponding explicit history read.
- `list_paths` returns absolute strings in `paths`. The root pattern includes the root index and guidance, and the root index links to guidance and the six kind indexes, which link to current item paths.
- `search_text` accepts the kind in `filters.kind` and returns `items` with `ref`, `excerpt`, and `excerpt_truncated` per hit. Excerpts are contiguous text of at most 1,024 UTF-8 bytes from the matching title or body.
- Directory and search pages expose `truncated` and nullable `next_cursor`, with search cursors scoped to the query and kind filter.
- Malformed arguments, mismatched cursors and foreign refs return `VALIDATION_ERROR`. Unknown well-formed targets and missing revisions return `NOT_FOUND`.
- A text cursor pins the item or guidance revision from its first slice. Generated indexes report `revision: null` and read current directory membership on each page.
- A text cursor supplies the starting position, so an explicit `start_line` with a cursor is invalid. Slice limits must be positive, and a byte budget too small for the next whole UTF-8 character returns `BUDGET_EXCEEDED`.
- Lexical matching is case-sensitive. Search returns one hit per item in item ID order and takes the excerpt from the title when both the title and body match.

## Notes

- Fail-first run with Monty 1.7.0 through the Fireweed Cargo eval hook. All 179 existing evals passed. The five CV-032 evals and two CV-033 evals failed on the current implementation. Direct dispatch returned `VALIDATION_ERROR` with `unknown vault operation`, and checked calls reported `TYPING_ERROR` for unresolved `ctx` members.
- The Cargo boundary hook and `git diff --check` passed.
- CV-032 can be implemented in the disposable `src/internal/dispatch.rs`, `src/internal/execute.rs`, and `src/internal/execute/arguments.rs` for dispatch and checked calls, with file rendering and directory traversal under `src/internal/store/`. CV-033 uses the same dispatch and argument files, with lexical lookup and pagination under `src/internal/store/`. The existing public Rust dispatch and execution methods already provide the entry points.
- Implementation verification passed all 186 evals with Monty 1.7.0 and the Fireweed boundary check. A separate checked CLI run verified revision pinning across an edit, cursor scope rejection, a literal match containing a NUL byte, and reconstruction of a sliced kind index.
- Formatting, Clippy with warnings denied, and `git diff --check` passed.
## Provenance

- evals 2026-12-06T06:45:52.704329Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=186 failing=7 passing=179
- audit 2026-12-06T06:46:24.008256Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T06:56:22.327854Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=186 failing=0 passing=186

## Audit

No findings; checked CV-032, CV-033
