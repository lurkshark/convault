# Instructions for the implementing agent

## Goal

Implement the local Context Vault described in this handoff. Prioritize a complete vertical slice: ingest, plan, claim, record evidence, finish a task, reconstruct context, and export it.

## Start

Read README.md and docs/01 through docs/07. Inspect any existing repository before choosing package structure. Preserve existing project instructions and user work. The Python prototype is an experiment, not a requirement to copy its implementation.

Create a short STATUS.md in the implementation repository with the current milestone, decisions, checks run, and next step. Log material deviations from the proposed contract. Do not make the user reapprove the three confirmed scope decisions.

## Product boundaries

- The caller supplies source data and performs external actions.
- No internal LLM, connector credentials, agent scheduler, or autonomous external-action broker is needed for this release.
- Guardrails are explicit guidance for external work. API validation protects local records and coordination state; it cannot enforce behavior through unrelated tools.
- Several cooperative workers share a host. Actor labels are attribution, not authenticated proof of human approval.
- A vault is selected outside the submitted Python program. A program must not switch to another vault or reach the raw database.

## Invariants to preserve

1. Host code controls IDs, revisions, commit timestamps, claim tokens, and retrieval telemetry.
2. Reads never advance content revisions or the ordinary domain change feed.
3. Observation payloads are immutable; later captures and corrections are separate records.
4. Claims are atomic, expiring, and token checked. A stale claimant cannot complete current work.
5. External actions may have uncertain outcomes. Preserve late receipts as evidence without allowing stale completion.
6. Important mutations are idempotent under a caller-supplied request ID and canonical request hash.
7. Goal deduplication is distinct from request replay and source deduplication.
8. Each semantic host operation is atomic. A Python program containing several operations can partially commit. Use the explicit bounded batch for coupled updates.
9. A task's completion does not implicitly complete its goal or close an external issue.
10. Saved procedures run with the caller's capabilities, never with the author's authority.
11. Exported Markdown is a snapshot. Import must validate records and report revision conflicts; it must not restore live claims or confer policy authority.
12. Assessments store attributed conclusions and explicit versioned basis links. They do not turn inferences into observations or confer policy authority. Basis changes are review signals, not automatic falsification. Creating an Assessment is optional for short task results and routine decisions.

## Engineering approach

Use the recommended Python host unless the user or repository requirements select another language. Keep domain services independent of Monty and the CLI. Pin versions after running a real Monty smoke test. Never substitute CPython eval/exec and describe it as sandboxed Monty.

Use short SQLite transactions, bounded busy retries, foreign keys on every connection, and a maintained SQLite build. Check the upstream WAL notes referenced in the research document before selecting a bundled engine. Never hold a write transaction while a worker uses external tools or while an arbitrary Monty program computes.

Expose a small documented API with plain values. Generate or verify Python type stubs from the same signatures as runtime validation. Keep public errors stable and structured.

## Validation

Test invariants and failure modes, especially real independent-connection claims, stale-token rejection, uncertain-request replay, read metadata separation, procedure capability checks, and cross-vault rejection. Add end-to-end tests for the documented CLI and proposed interchange profile. Do not replace these with only mocked repositories or tests that repeat implementation logic.

Do not claim a property was tested because it appears in this handoff. Keep a coverage matrix distinguishing executed experiments, production tests, and planned tests. Finish with commands run, results, material limitations, and a concise explanation of behavior.
