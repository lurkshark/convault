---
audit_rounds: 1
module: context-vault
phase: audit
run: 20261206T071227-65087a6f75ba8fdcaaeccc20
---

## Motivation

Chapter 5 requires an agent to inspect or transfer selected knowledge without copying ownership, replacing local policy or activating an imported queue.

## Interface

Provide cv export --vault DIR --actor ACTOR --allow read --args JSON --output NEW_DIR. The selection JSON contains items as exact refs, optional guidance_revision, optional script alias/revisions, and a bounded historical expansion budget. Include an application-versioned manifest with origin, host time, watermark, exact refs, per-file SHA-256 and explicit linked-revision resolution or omission. Preserve canonical bodies. Capture the selected records, included history and optional config from one SQLite read transaction and render after it closes. Enforce explicit maximum items, expansion and bytes, fail without a published pack on validation or capacity failure and never overwrite existing output.

Provide cv ingest --vault DIR --actor ACTOR --allow GRANTS --root DIR --file RELATIVE --operation OP --args JSON. Read one bounded UTF-8 Markdown or Python input under the selected root. Reject traversal, escaping symlinks and protected fields using normal operation validators. The caller selects observation, assessment, source, concern, guidance or script and provides ordinary args with body/code supplied by the file. Observation mode preserves an exported document as historical text and accepts explicit capture/origin provenance. Assessment basis is explicitly supplied and local. Policy modes use ordinary policy checks, guidance CAS, and script mode delegates to work-authorized save without execution. Only allowed mappings apply, one operation per invocation, preserving existing request deduplication and conflict behavior.

## Added

### CV-036
Knowledge export MUST publish a bounded manifest and readable files from one committed watermark with origin, hashes and exact-reference coverage. Missing historical references remain visible with their exact revisions. Files exclude operational secrets.

### CV-037
Ingestion MUST accept only explicit bounded local content mappings through normal authorization and validators. Imported text confers no local identity, revision, workflow state, policy authority or automatic execution.

## Modified

## Removed

## Decisions

- The export request accepts `items`, `history_budget`, optional `guidance_revision` and optional `scripts` with alias and exact revision. Exported Markdown uses the same frontmatter as virtual reads. References omitted by the expansion budget are named in the manifest and in the referring document's generated metadata.
- Ingestion treats the selected file as literal UTF-8 and supplies its body or code to the selected ordinary operation. Ingestion rejects a caller-supplied body, code or kind. Creation by ingestion creates an ordinary local record in its default state. Input paths are relative to the selected root and pass containment checks before reading.
- The pack is an application profile named `context-vault-markdown` at version 1. Its manifest names the origin vault and snapshot epoch, export time, watermark, exact selection, file paths with SHA-256, and exact-reference resolution. A limit or missing selection does not publish the destination.

## Notes

- The two CLI evals compile through existing public dispatch and check the new command paths. Fireweed verified fail-first behavior on both specs while the 199 existing evals passed.
- The retained export entry point delegates to the temporary `src/internal/knowledge.rs` stub. Implementation can add snapshot reads under the disposable store and wire the CLI through `src/internal/probe.rs`.
## Provenance

- evals 2026-12-06T07:23:12.066585Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=201 failing=2 passing=199
- audit 2026-12-06T07:25:41.963035Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-06T07:28:34.821265Z agent=manual fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=203 failing=26 passing=177

## Audit

- CV-036: "a bounded manifest" — Exercise a selection above the documented limit and verify there is no pack.
- CV-036: "from one committed watermark" — Pin the expected sequence and verify the exact revisions included at the recorded watermark.
- CV-036: "Missing historical references remain visible with their exact revisions." — Assert the referring Markdown contains the omitted revision as well as checking the manifest.
- CV-036: "Files exclude operational secrets." — Export claimed work and assert its token is absent from the output.
- CV-037: "only explicit bounded local content mappings" — Reject an oversized input and verify that selected Markdown has no authority to activate a queue.
- CV-037: "Imported text confers no local identity" — Include a foreign ID in the file and verify that the new record receives a distinct local identity.
- CV-037: "automatic execution" — Save an imported work-capable script and verify its write occurs only on explicit invocation.
