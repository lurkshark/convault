# Context Vault

Agents share a local vault through a Rust CLI. They use their own tools to
observe and act. The vault records Sources, Observations, Concerns, Assessments,
Goals, and Tasks. A single versioned guidance document applies across a vault.
Each item has one canonical Markdown body and one public revision.

One SQLite database per vault owns current state, exact history, attempts,
successful request receipts, and the semantic change feed. A host operation
commits its effects together. The transaction ends before the guest resumes.
The host binds vault, actor, independent capabilities, and limits. Python runs
in a fresh Monty session using a compatible worker subprocess. A worker must
check current ownership before acting on a claim.

## Development

The Cargo package and Fireweed module are both named `convault` and live in
`packages/convault`. Fireweed spec IDs use the `CV` prefix. The retained Rust
interface lives in `src/lib.rs`. Put private Rust modules under `src/internal/`
and exercise public behavior from `tests/`. The CLI is a thin caller of the
same library. The [roadmap](ROADMAP.md) assigns responsibilities and identifies
when each part first needs to exist. The diagnostic crate in `handoff/runtime/`
is archived input and sits outside the Cargo workspace.

Use the [Cargo recipe](.fireweed/recipes/rust-cargo.md) and the worker and
separate auditor configured in `fireweed.yaml`. Product contracts come from
the [0.4 handoff](handoff/README.md). Accepted module specs and changes govern
implementation. Record observed milestone results in [STATUS.md](STATUS.md).
