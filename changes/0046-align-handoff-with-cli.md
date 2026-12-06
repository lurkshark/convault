---
already_satisfied:
    - CV-032
bases:
    CV-032: eff799cb
module: context-vault
---

## Motivation

Chapter 05 promises Markdown reads of exact ItemRefs, but the handoff stub
only accepts paths. The handoff also lists CLI and guest commands that
callers cannot use in the current build. Align the handoff and examples
with the implementation so callers can run checked programs and reproduce
the documented local workflows.

## Interface

Clarify the existing `read_text` target forms. Reading an exact ItemRef in
a checked guest returns the same historical view as its explicit virtual
path. The documented CLI uses `cv info` for vault metadata and a checked
`ctx.read_text` to read Markdown. The handoff guest declarations follow
the registered `ctx` API, and the worker example checks current ownership
again after loading context.

## Added

## Modified

### CV-032
Read-authorized file views MUST expose stable item paths, exact historical revisions, one canonical body, and bounded directory discovery with continuation. Checked `read_text` accepts a virtual path or exact local ItemRef. Invalid or foreign paths and references fail with no filesystem access or mutation, and rendering excludes live ownership secrets.

## Removed

## Decisions
