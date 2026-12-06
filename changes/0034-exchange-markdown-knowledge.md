---
module: context-vault
---

## Motivation

Chapter 5 requires an agent to inspect or transfer selected knowledge without copying ownership, replacing local policy or activating an imported queue.

## Interface

Provide cv export --vault DIR --actor ACTOR --allow read --args JSON --output NEW_DIR. The selection JSON contains items as exact refs, optional guidance_revision, optional script alias/revisions, and a bounded historical expansion budget. Include an application-versioned manifest with origin, host time, watermark, exact refs, per-file SHA-256 and explicit linked-revision resolution or omission. Preserve canonical bodies. Capture the selected records, included history and optional config from one SQLite read transaction and render after it closes. Enforce explicit maximum items, expansion and bytes, fail without a published pack on validation or capacity failure and never overwrite existing output.

Provide cv ingest --vault DIR --actor ACTOR --allow GRANTS --root DIR --file RELATIVE --operation OP --args JSON. Read one bounded UTF-8 Markdown or Python input under the selected root. Reject traversal, escaping symlinks and protected fields using normal operation validators. The caller selects observation, assessment, source, concern, guidance or script and provides ordinary args with body/code supplied by the file. Observation mode preserves an exported document as historical text and accepts explicit capture/origin provenance. Assessment basis is explicitly supplied and local. Policy modes use ordinary policy checks, guidance CAS, and script mode delegates to work-authorized save without execution. Only allowed mappings apply, one operation per invocation, preserving existing request deduplication and conflict behavior.

## Added

### new:knowledge-pack
Knowledge export MUST publish a bounded manifest and readable files from one committed watermark with origin, hashes and exact-reference coverage. Missing historical references remain visible with their exact revisions. Files exclude operational secrets.

### new:deliberate-ingestion
Ingestion MUST accept only explicit bounded local content mappings through normal authorization and validators. Imported text confers no local identity, revision, workflow state, policy authority or automatic execution.

## Modified

## Removed

## Decisions
