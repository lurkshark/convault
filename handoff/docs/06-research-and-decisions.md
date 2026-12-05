# 06 — Research and decision record

Researched 2026-12-04. This separates observed upstream behavior, user decisions, and design recommendations. Links describe the sources inspected; verify compatibility when changing dependency versions.

## User-confirmed decisions

| Decision | Basis |
| --- | --- |
| Local CLI, multiple agents on one machine | Explicit answer in this session |
| File-like access and Markdown interchange sufficient | Explicit answer in this session |
| Guardrails advisory for external tools; enforce local API operations | Explicit answer in this session |
| Agent ingests sources, reasons, plans, and performs actions | Original concept |
| Six named kinds, automated metadata, separate vaults, reusable procedures | Original concept |

## Design recommendations made in this draft

| Recommendation | Reason |
| --- | --- |
| SQLite authoritative per vault | Coupled metadata, task coordination, and idempotent writes benefit from local transactions |
| Typed host mutations with read-only file views | Preserves familiar retrieval while keeping state transitions explicit |
| Fresh sessions plus revisioned procedure source | Durable context does not depend on a serialized interpreter heap |
| Python host initially | Real Python binding verified; simple local SQLite implementation; host language can change |
| Atomic operations and bounded batches | Keeps arbitrary Python loops from holding the database writer lock |
| Explicit source selectors and episode keys | Distinguishes excerpts, external object revisions, and renewed reasons for action |
| Independent semantic revisions and retrieval metrics | Reads do not create artificial freshness or wake an incremental planner |
| First-class Assessment in draft 0.2 | Interpretations can precede goals, inform several work items, and survive their completion; added as a recommendation following the user's refinement question |
| Explicit goal acceptance evaluation | Task success alone may not satisfy the intended deliverable |
| Basic search/links before embeddings | Matches the initial workflows with less infrastructure |
| Independent vaults and explicit transfer | Keeps ownership, policy, and cursor scope understandable |

These are concrete implementation defaults. They are not presented as additional user-confirmed requirements.

## Tagore findings

The user-provided repository was read through the GitHub connection. Its README describes Python snippets with built-in file helpers, selected printed output, persisted interpreter sessions, and rooted file access. It documents independent per-file writes and serialization of users sharing one interpreter session. Its driver handles host helper calls; OS calls are deliberately not wired.

Relevant files:

- [README](https://github.com/lurkshark/tagore/blob/main/README.md)
- [Monty driver](https://github.com/lurkshark/tagore/blob/main/src/monty_driver.rs)
- [CLI](https://github.com/lurkshark/tagore/blob/main/src/cli.rs)
- [Cargo dependencies](https://github.com/lurkshark/tagore/blob/main/Cargo.toml)

The inspected Cargo manifest pins Monty revision `31fe1ecf464cf8307f74b87c1abef09342753ea9`. Tagore's integration choices should not be mistaken for limitations of all current Monty bindings. This package borrows the code-mode interaction pattern; it does not copy Tagore implementation source.

## Monty findings

The current documentation exposes host functions/modules, virtual filesystem callbacks, snapshots, resource limits, and Python/JavaScript/Rust integrations. Custom callbacks can render database records as virtual files. Real writable mounts would need separate application validation/metadata machinery. Host callbacks run with host authority, so the application owns their validation.

Primary sources:

- [Overview](https://pydantic.dev/docs/monty/)
- [Host functions](https://pydantic.dev/docs/monty/concepts/host-functions/)
- [Filesystem access](https://pydantic.dev/docs/monty/concepts/filesystem/)
- [Resource limits](https://pydantic.dev/docs/monty/concepts/resource-limits/)
- [Snapshots](https://pydantic.dev/docs/monty/concepts/snapshots/)
- [Security model](https://pydantic.dev/docs/monty/concepts/security/)
- [Rust entry points](https://pydantic.dev/docs/monty/quickstart/rust/)
- [Type checking](https://pydantic.dev/docs/monty/concepts/type-checking/)

Resource budgets for guest execution do not encompass all host callback work. Application deadlines and output/query limits remain necessary. Snapshot restoration is an execution aid with compatibility/trust requirements, not an application transaction or the canonical persistence model. The Rust documentation recommends the pool entry point for crash isolation; an in-process Rust interpreter has different failure isolation.

The included experiment actually installed and ran Python packages `pydantic-monty`, `pydantic-monty-client`, and `pydantic-monty-runtime` at **1.7.0**. See the runtime report for the command, outputs, and the nine grouped checks. No claimed runtime capability in this draft depends on a mocked Monty interpreter.

## SQLite findings

SQLite supplies transactions across related records and serializes writers. WAL improves reader/writer overlap, with same-host/shared-memory constraints. This fits the user's selected local topology. A future remote service could still own a local SQLite database, but clients should not open that database over a network filesystem.

Primary sources:

- [When to use SQLite](https://www.sqlite.org/whentouse.html)
- [Transaction behavior](https://www.sqlite.org/lang_transaction.html)
- [Transactional guarantees](https://www.sqlite.org/transactional.html)
- [Write-ahead logging](https://www.sqlite.org/wal.html)
- [Backup API](https://www.sqlite.org/backup.html)

The current WAL documentation includes a multi-connection WAL-reset race fixed in SQLite **3.51.3** and specified backports. Check the upstream note when choosing packaged SQLite. The actual semantic experiment used **3.53.1**, so it did not depend on an older affected engine. This is a dependency-selection detail, not a claim that passing the experiment proves general database fault tolerance.

Use the documented backup API for live backups. Exported Markdown omits operational state deliberately; it cannot replace a full database backup.

## Open Knowledge Format findings

The likely format referenced by the user is [Open Knowledge Format v0.3](https://github.com/open-knowledge-format/open-knowledge-format/blob/main/SPEC.md). It specifies Markdown concepts with YAML frontmatter, extensible types/fields, provenance and lifecycle conventions, and directory indexes. It does not prescribe runtime/storage or replace this application's domain schema.

Use `x-` extensions for application fields. Its `status` is knowledge lifecycle, `generated.at` concerns content generation, and source `usage_count` is distinct from local retrieval telemetry. The proposed profile keeps these meanings intact while adding IDs, workflow state, and typed relations. Generic OKF readers can inspect the content; they do not thereby implement worker claims.

## Review-driven improvements

Independent reviewers examined domain semantics, storage, runtime feasibility, and the draft package. Changes made during review include distinguishing capture selectors, separating lease renewal from semantic changes, adding explicit planner task-state transitions, preserving late evidence, and distinguishing same-vault imports from new-vault/backup epoch changes. See the final review report for disposition and residual limitations.

## What remains empirical

The architectural seams have small executed experiments. The full CLI, combined Monty/SQLite service, complete seven-kind schema, stored-procedure catalog, full context budgeting, import/export, migrations, backups, and production packaging remain implementation work. Measure whether file-like helpers improve agent efficiency using representative workflows rather than assuming a token-saving percentage.

The next useful design iteration is a complete Sentry-to-draft-PR synthetic workflow and a support-message-to-proposed-response workflow through the implemented CLI. Keep external actions simulated until the application can reliably capture intent, references, and retry outcomes.
