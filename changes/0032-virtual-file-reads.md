---
module: context-vault
---

## Motivation

Agents need stable Markdown views of the same local evidence they read through typed callbacks. Chapter 5 requires bounded discovery and historical rendering without access to the real filesystem.

## Interface

Expose read_text, list_paths and search_text through checked ctx and direct VaultStore dispatch with read grant. Use absolute virtual paths for the six item directories, /guidance.md, /history/<id>/<revision>.md, /index.md and per-kind index.md. Also accept an exact local ItemRef as an argument to read_text for historical reads. Return the stable path, visible revision, rendered text and explicit truncation/continuation for sliced reads. Use generated JSON frontmatter followed by the unchanged canonical body, once. List paths with bounded pages and opaque continuations bound to vault, epoch and directory. Search current titles and bodies for a literal lexical phrase with optional kind and bounded excerpts, pages and continuation. Unknown paths and foreign references fail without filesystem fallback. Render only public item/guidance data, never operational tokens, receipt rows or host paths. Keep these reads outside the semantic feed.

## Added

### new:virtual-files
Read-authorized file views MUST expose stable item paths, exact historical revisions, one canonical body, and bounded directory discovery with continuation. Invalid or foreign paths and references fail with no filesystem access or mutation, and rendering excludes live ownership secrets.

### new:lexical-search
Read-authorized lexical search MUST return bounded current exact references and excerpts, support kind filtering and disclose truncated excerpts and additional results.

## Modified

## Removed

## Decisions
