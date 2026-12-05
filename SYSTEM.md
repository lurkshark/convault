# Context Vault

Context Vault is a local CLI for agents sharing durable context and coordinating
work on one machine. It records triggers, immutable observations, assessments,
concerns, goals, tasks, and guardrails. Agents supply source data and carry out
external actions through their own tools.

The host is a Rust Cargo workspace. The planned architecture uses one SQLite
database per vault and runs short Python programs in fresh Monty sessions. A
small host API owns validation, metadata, and transactions. Agents retrieve
context through file-like reads and exchange snapshots through Markdown
import and export. Keep domain services independent of the CLI and Monty.

Use the [handoff](handoff/README.md) to draft the first Fireweed change and
consult its [implementation guidance](handoff/AGENTS.md). Keep one Cargo package
per Fireweed module and test observable behavior through retained interfaces.
The first milestone follows a synthetic trigger through planning, a concurrent
task claim, evidence and completion, and context reconstruction in a fresh
process.
