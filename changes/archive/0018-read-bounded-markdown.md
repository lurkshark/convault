---
module: views
phase: applied
run: 20261205T082622-b2cbd97f4aa12d24cf16f041
---

## Motivation

An agent needs to inspect the same evidence through small structured briefs and stable Markdown links.

## Interface

Expose a shared read-only projection for direct read_text and Monty virtual OS reads. Support root, paginated kind indexes, seven record directories and /history/<id>/<revision>.md. Account for the delivered item revisions, ranges and sizes using the same host-supplied invocation ID across direct and virtual reads. Keep Markdown output useful for reading prose, finding record IDs and following versioned evidence links.

## Added

### VW-004
Selected-vault Markdown reads MUST expose stable root and kind indexes and current and historical records with followable pinned links. Honor inclusive one-based line ranges and a finite UTF-8 byte limit. Reject invalid paths, traversal, unknown items, revisions and wrong-kind paths before returning content. Use the same view for virtual and direct file reads.

### VW-005
Task, goal and Assessment briefs MUST identify omitted content and included references within their compact JSON byte budget. Preserve mandatory task/goal guidance and all active guardrails, report a usable minimum budget when they cannot fit, and distinguish missing items from omissions. Include dependency outcomes in task briefs. Indicate the encoded size, and report delivered content for per-invocation materialization accounting.

## Modified

## Removed

## Decisions

- Kind indexes use `/<plural-kind>/index.md` and link to the next page using a `cursor` query parameter. Each page lists up to 50 records.
- Markdown reads allow up to 64 KiB of UTF-8 per response after selecting the requested lines. Over-limit reads return a typed error for the path and limit.
- Briefs include `encoded_bytes`, revisioned `included` references, and revisioned `omitted` references that name the omitted field. An Assessment brief may omit the observation body of a direct basis record while retaining the pin and review signal.
- Task briefs report each direct predecessor's current ID, revision, state, and result. For invocation accounting, a brief reports each delivered record projection at its compact JSON size, including evidence envelopes whose bodies were omitted.

## Notes

- `fireweed verify read-bounded-markdown --json` accepted 10 expected failures and 8 passing existing evals. VW-004 reached the Markdown stub. VW-005 exposed missing encoded sizes and dependency outcomes, and the Assessment brief rejected a budget that fits once the observation body is omitted.
- Fireweed reported advisory `B03` for the ratio of eval lines to disposable code in the eval phase, with the implementation still stubbed.
- `cargo test --offline --workspace --tests --no-run` compiled all workspace test targets.
- `packages/views/src/internal/markdown.rs` is the disposable Markdown delegate for both read entry points. Brief assembly and budgeting are implementation-writable in `packages/views/src/internal.rs`, and `packages/views/src/internal/brief_delivery.rs` holds the disposable invocation delivery delegate.
- The views evals check the virtual OS entry point directly. Monty callback integration is assigned to `execute-saved-procedures`.
## Audit

No findings; checked VW-004, VW-005
## Provenance

- evals 2026-12-05T08:33:02.213847Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=18 failing=10 passing=8
- audit 2026-12-05T08:33:24.41974Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T08:39:21.964729Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=51 failing=0 passing=51

