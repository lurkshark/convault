# Paste this into the implementation session

Implement the Context Vault described in this package in **Rust**.

It is a local CLI used by several cooperating agents on one machine. Each vault has its own authoritative SQLite database. Agents compose bounded operations through Python snippets executed in Monty and through saved Python scripts. Agents retrieve data and act through their own external tools; this application provides no LLM, connector runtime, scheduler, or external-action executor.

Use the six domain kinds Source, Observation, Concern, Assessment, Goal, and Task. Sources contain retrieval instructions. Observations preserve captured material. Concerns guide recurring interpretation and goal selection. Assessments retain reusable, attributed reasoning. Goals state outcomes; Tasks coordinate independently claimable actions. There is no Trigger kind. Vault-wide guidance is one protected versioned Markdown document, not a record kind.

Read the numbered design chapters and contracts before implementation. Keep one canonical Markdown body and one public revision per item. Use exact historical references, deterministic deduplication, stable Goal/Task work keys, short transactions, idempotent receipts, and atomic task claims. Implement read-only file-like views, bounded queries/context packs, and explicit recovery for partial or uncertain outcomes.

Start with the Rust/Monty spike and packaging gate in docs/06-rust-runtime.md. Its included scaffold was source-reviewed but not compiled in the handoff environment. Verify the current compatible crate/worker versions and compile it before relying on it. Keep Rust as the host language. Then implement the SQLite service and one complete vertical workflow before broadening the CLI.

Follow docs/07-implementation-and-acceptance.md. Prioritize real two-process claim/retry tests and exact-reference behavior over superficial test coverage. Keep the schemas, guest stubs, examples, and docs synchronized as implementation details become concrete. Explain any necessary contract adjustment and preserve the product invariants.

Do not introduce a network service, automatic external side effects, embeddings, editable authoritative Markdown, snapshot merge, or a general workflow DSL. A small, complete CLI with reliable worker coordination is the target.
