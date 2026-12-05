# Context Vault — Rust implementation handoff

**Version 0.4 · December 5, 2026 · Implementation specification, not a completed application**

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
9. **contracts/**, **examples/**, and **templates/** — concrete implementation inputs.
10. **reviews/** — validation actually performed and independent consistency review.

When a declaration or example appears less restrictive than the prose invariants, apply the invariant and report the mismatch. The contract is proposed product behavior; the diagnostic runtime scaffold is not its implementation.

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

The runtime directory contains a small integration scaffold with explicit verification status. This environment has no Rust compiler or Cargo, so its Rust source has **not been compiled or executed here**. Source inspection is evidence of the intended integration, not proof of a working build.

The final validation report distinguishes schema/example checks and any executed guest-language checks from Rust integration and full-product tests. The implementation acceptance tests in chapter 07 are requirements to build, not tests claimed to have passed.

## Package boundaries

There is no copied Tagore implementation and no dependency on old Python-host prototypes. Tagore is the original interaction-pattern inspiration. This handoff intentionally uses a current Monty integration rather than assuming that Tagore's pinned integration is current.

The package includes a manifest of its files and hashes. The standalone context-vault-design.md is a reading copy of the current documentation; the ZIP includes contracts, examples, templates, and runtime source.
