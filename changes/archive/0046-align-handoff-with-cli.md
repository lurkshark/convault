---
already_satisfied:
    - CV-032
bases:
    CV-032: eff799cb
module: context-vault
phase: applied
run: 20261206T191414-94d27da57c19099cefd76238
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
## Audit

No findings; checked CV-032
## Provenance

- evals 2026-12-06T19:15:05.615741Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=223 failing=0 passing=223
- audit 2026-12-06T19:15:18.111064Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T19:15:52.673865Z agent=manual fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=223 failing=0 passing=223

