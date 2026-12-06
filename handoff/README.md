# Context Vault — Rust implementation handoff

**Version 0.4 · December 5, 2026 · Design and implementation handoff**

Build a local, multi-agent context vault with a Rust host, SQLite persistence, and short Python programs executed by Monty. The agent uses its own tools to observe and act; the vault stores context, makes relationships and progress durable, and coordinates work.

This package consolidates the discussion and supersedes the earlier draft 0.3 handoff. It does not require the implementing agent to read earlier drafts.

## Decisions carried forward

| Area | Decision |
| --- | --- |
| Implementation | Rust host. Python is the Monty guest language only. |
| Deployment | Local CLI; several cooperating agents on the same machine. |
| Storage | One authoritative SQLite database per vault. Local filesystem only. |
| Domain | Source, Observation, Concern, Assessment, Goal, Task. |
| Trigger | Removed. A Concern-guided review decides what an Observation warrants. |
| Guidance | One protected, versioned vault-wide Markdown document. No Guardrail record kind. |
| Content | One canonical Markdown body; structured fields only where behavior or retrieval needs them. |
| Versioning | One public revision per item; exact historical references remain resolvable. |
| Retrieval | Bounded typed queries plus read-only file-like Markdown views. |
| Execution | Fresh Monty sessions; short atomic host calls; explicit bounded atomic batch. |
| Reuse | Named Python scripts with descriptions, versions, and capability ceilings. |
| External tools | Used by the calling agent. No credentials, connectors, or external-action executor inside the vault. |
| Interchange | Readable exports and deliberate ingestion as new local content/configuration. |
| Deferred | Server, scheduler, embeddings, full snapshot merge, editable authoritative files, global truth engine. |

Sources are retrieval recipes, not executable integrations. One Source can support both routine intake and targeted investigation; both produce Observations. Assessments are optional reusable interpretations. A routine review need not create one.

## Read order

1. **IMPLEMENTATION_PROMPT.md** and **DECISIONS.md** — starting instruction and consolidated rationale.
2. **docs/01-product-and-model.md** — domain and lifecycle.
3. **docs/02-intake-and-planning.md** — acquisition, reviews, deduplication.
4. **docs/03-api-and-execution.md** — CLI, guest contract, operation behavior.
5. **docs/04-storage-and-workers.md** — transactions, claims, retries, recovery.
6. **docs/05-files-and-delivery.md** — file views, exports, ingestion, packaging.
7. **docs/06-rust-runtime.md** — current Monty Rust integration and dependency evidence.
8. **docs/07-implementation-and-acceptance.md** — build sequence and required tests.
9. **context-vault-coordination-addendum.md** and **docs/08-coordination-brief.md** — scheduled coordination and the read-only brief.
10. **contracts/**, **examples/**, and **templates/** — declarations, runnable guest examples, and body conventions.
11. **reviews/** — historical validation and independent consistency review.

The numbered chapters describe the design. The repository's [module spec](../packages/context-vault/SPEC.md) governs the implementation, and the [usage guide](../README.md) gives commands for the installed CLI.

## How the six kinds relate

The arrows show context and ownership relationships. Agents perform the interpretation and decisions; the database does not automatically execute this loop.

```mermaid
flowchart TD
    S["Source"] -->|guides capture| O["Observation"]
    C["Concern"] -->|uses| S
    O -->|supports| A["Assessment"]
    O -->|informs| G["Goal"]
    A -->|informs| G
    C -->|motivates| G
    G -->|owns| T["Task"]
    T -->|produces| O
    T -->|may produce| A
```

## Runtime and validation status

The host language is fixed as Rust. Current Monty documentation recommends a pool of worker subprocesses for untrusted guest code. Distribute or locate a compatible Monty worker executable alongside the Rust CLI; do not assume a self-contained application binary.

The runtime directory preserves the original integration scaffold and its source-review metadata. The original handoff validation exercised the guest examples with synthetic callbacks. See the repository's [implementation status](../STATUS.md) for later Rust builds, tests and release evidence.

## Package boundaries

There is no copied Tagore implementation and no dependency on old Python-host prototypes. Tagore is the original interaction-pattern inspiration. This handoff intentionally uses a current Monty integration rather than assuming that Tagore's pinned integration is current.

The package manifest lists the handoff files and their hashes. `context-vault-design.md` is an archived reading copy from the original handoff.
