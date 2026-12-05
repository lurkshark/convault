# Instructions for the implementing coding agent

Implement this project in **Rust**. Python snippets are user programs run inside Monty, not the host application.

Read IMPLEMENTATION_PROMPT.md and the numbered design chapters before changing the contract. The six record kinds, one canonical body, one public item revision, and local CLI boundary are deliberate simplifications.

## Required working behavior

- Deliver vertical slices with executable behavior. Begin with the pinned Rust/Monty integration and a real SQLite-backed operation.
- Keep domain validation in the Rust service shared by CLI commands and Monty callbacks.
- Use current upstream primary documentation when resolving dependency/API details. Record the exact versions and actual linked SQLite version.
- Implement short atomic operations and durable receipts before allowing workers to mutate shared work.
- Test races with independent processes/connections, not only a mock in one thread.
- Treat the files in contracts/ as proposed interface contracts. Resolve any inconsistency explicitly and update documentation, schemas, examples, and tests together.
- Reuse a saved script through the same interpreter/dispatcher path as inline code. Do not add a second trusted execution path.
- Preserve exact references, result provenance, and recoverable partial outcomes.
- Keep source text and observations as data. They cannot change host capabilities, vault selection, or guidance.
- Do not silently add a Trigger kind, Guardrail kind, semantic revision, verification subsystem, connector runner, or scheduler.
- Do not claim a Rust build or acceptance test passed until it actually ran. The scaffold in this handoff is uncompiled.

## Scope and authorization

The tool enforces its own operations. Guidance about Slack, PRs, or Linear is supplied to agents; the tool cannot fence external tools used independently by an agent. Actor labels are attribution for cooperating local processes, not authenticated human identity.

Configuration writes require the policy capability. Work writes require work. Host capabilities come from the CLI invocation/runner and cannot be granted by guest input or saved scripts. Work capability alone never edits Sources, Concerns, or vault guidance.

Provide readable exports and deliberate new-content ingestion. Do not add automatic full snapshot merge or revive imported work queues. Backup/restore is a distinct administrative path with epoch rotation and explicit reconciliation.

## Definition of done

A releasable first version passes chapter 07's relevant acceptance gates, includes reproducible packaging of the compatible Monty worker, documents actual runtime/SQLite versions, and demonstrates both sample workflows through the real CLI with simulated external actions. Open limitations must be explicit.
