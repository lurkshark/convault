# Consolidated decisions and rationale

**Prepared December 5, 2026.** This record separates explicit deployment/language choices from the concrete design defaults adopted for the implementation handoff. It replaces the older draft's Python-host recommendation and additional types/revision machinery.

## Explicit choices from the user

The host is Rust. Agents access a local CLI, with several agents on the same machine. A file-like interface and Markdown import/export are sufficient; ordinary editors need not mutate the authoritative vault. Guidance applies to external-agent behavior, while the vault enforces only operations within its own API.

The original inspiration is [Tagore](https://github.com/lurkshark/tagore): agents compose operations through embedded Python. This package borrows that interaction pattern and specifies a new context/coordination domain. It contains no copied Tagore implementation source.

## Consolidated domain

| Decision | Why it is useful |
| --- | --- |
| Source is a recipe | Agents already have tools/MCP. Instructions, scope, and capability hints are enough; embedding connector code would duplicate the agent's tool layer. |
| Observation absorbs Trigger | The same message may be routine evidence for one Concern and actionable for another. Concern reviews supply that interpretation without a duplicate input lifecycle. |
| Assessment remains first-class | A diagnosis or synthesis can inform several Goals, remain useful afterward, and change independently of raw captures. Routine reasoning may stay in small review/result notes. |
| One guidance document | The initial vault needs a visible current boundary, not rule-level scope, precedence, or lifecycle machinery. |
| Goals and Tasks stay distinct | An outcome can require several actions and an explicit acceptance decision; worker claiming belongs to discrete Tasks. |
| Canonical Markdown body | Agents do not need to keep outcome/action/conclusion/instruction prose synchronized across body and JSON fields. |
| One public item revision | Agents can make optimistic edits and cite exact history without managing parallel semantic/content version counters. |
| Small scan/review facts | Truthful coverage, no-action/defer decisions, and retries need durability but do not need more authored item kinds. |
| No check subsystem | A fresh retrieval yields an acquisition report and, where needed, an Observation/Assessment. Retrieval counts do not establish verification. |

## Technical defaults

SQLite is authoritative because multi-process task claims, exact history, unique work keys, and coupled receipts benefit from short local transactions. The database can render file-like views and exports without creating a competing source of truth. Start with one Rust package and separate modules; avoid prematurely building multiple storage backends.

The current Monty Rust guide recommends monty-pool and separate worker processes for untrusted code. This handoff uses that integration, with explicit budgets and a narrow ctx host module. A subprocess provides a crash boundary; it is not a complete operating-system isolation boundary. [Monty Rust guide](https://pydantic.dev/docs/monty/quickstart/rust/)

Fresh guest sessions and saved source keep durable state visible in the vault. A persistent interpreter heap would introduce hidden state, replay assumptions, and compatibility issues without improving the first release's core purpose.

Maintain three distinct identities: request ID for a retried mutation, external capture identity for repeated evidence, and work key for the same intended deliverable/action. Collapsing them would either duplicate work or suppress genuinely new occurrences.

Keep page-continuation tokens distinct from durable consumer checkpoint tokens. The former fixes a high water for pagination; the latter starts a later scan from an acknowledged position. Event filtering uses historical event data, so later edits cannot change earlier pages.

A new Source–Observation association emits one discovery event even if the Observation already existed. Repeated scans remain quiet. This preserves deduplication while making the same evidence discoverable to different Concerns.

Markdown interchange starts with readable knowledge packs and deliberate new-content/configuration ingestion. It does not reactivate work, merge a modified live queue, or substitute for WAL-aware backup/restore. An Open Knowledge Format profile remains an optional future compatibility feature; this package does not claim conformance.

## Boundaries retained deliberately

No embedded model, external connector executor, credentials store, scheduler, automatic goal generator, external-action enforcement, or exactly-once external effects. The agent and its runner perform those functions. The vault supplies coherent context and reliable local state transitions.

No embeddings, contradiction engine, full event sourcing, nested saved programs, source leases, automatic graph repair, or generic workflow language in the first release. Each can be considered only after a concrete workflow demonstrates the need.

## First implementation gate

Compile the pinned Rust/Monty integration scaffold, record actual dependency/toolchain versions, and run it with the matching worker. The handoff validated documentation, record fixtures, and guest examples; the Rust scaffold remains explicitly uncompiled. Proceed to real SQLite coordination only after that boundary works.
