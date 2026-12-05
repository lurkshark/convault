# Context Vault — implementation handoff, draft 0.2

Prepared 2026-12-04. Working product name: **Context Vault**.

## Purpose

Build a local CLI that lets agents maintain durable context and coordinate work by running short Python programs in Monty. Host functions manage triggers, observations, assessments, concerns, goals, tasks, and guardrails. The host supplies consistent metadata, validates changes, and coordinates concurrent workers. Agents author interpretations as Assessment records and use their own external tools.

Draft 0.2 adds **Assessment** as a first-class type following the user's question about representing interpretation/synthesis from the start. This is the recommended design revision; its detailed lifecycle and API choices remain implementation recommendations. See [Assessments](docs/07-assessments.md).

This is a concrete design draft and implementation starting point, not a finished application. The Python programs under `prototype/` are bounded feasibility experiments. Read their reports before using their code. The proposed production API is specified in the documents; the smaller spike API is not a complete implementation of it.

## Decisions confirmed by the user

1. First release is a **local CLI used by several agents on the same machine**.
2. A **file-like interface and Markdown import/export are sufficient**; ordinary files need not be authoritative.
3. **Guardrails guide external agents.** This application enforces its own operations, without brokering Slack, GitHub, Linear, or other external actions.

The remaining decisions are explicit implementation recommendations. They can be changed through design review; do not silently treat them as separate user approvals or invent approval gates.

## Recommended implementation baseline

- One SQLite database per vault; short transactions and a transactional change log.
- A Python host for the initial implementation, with a pinned and tested Monty dependency. Rust remains a reasonable alternative if standalone binary distribution becomes a requirement.
- Fresh Monty execution contexts by default; named stored procedures preserve reusable code. Interpreter persistence is an optional later convenience.
- Familiar `list_items`, `read_text`, and `search_text` operations, together with semantic mutations such as `ingest_trigger`, `ensure_goal`, and `claim_next_task`.
- Read-only virtual Markdown documents, explicit validated import/export, and no direct SQL or raw database mount in agent code.
- Deterministic context and coordination functions. Source polling, LLM reasoning, worker launching, and external actions remain with the calling agent or its runner.

## Read in this order

1. [Product and domain model](docs/01-product-and-model.md)
2. [Assessments](docs/07-assessments.md)
3. [Architecture and host API](docs/02-architecture-and-api.md)
4. [Transactions and worker protocol](docs/03-transactions-and-workers.md)
5. [Retrieval, procedures, and interchange](docs/04-retrieval-procedures-and-interchange.md)
6. [Implementation plan and acceptance criteria](docs/05-implementation-and-validation.md)
7. [Research and decision record](docs/06-research-and-decisions.md)
8. [Implementing-agent instructions](AGENTS.md)

`contracts/` contains a proposed Python interface and representative record schema. `examples/` contains synthetic scenarios and procedure source. `prototype/` contains executable experiments and their limitations. `reviews/` records independent review and corrections.

The [validation record](reviews/VALIDATION.md) lists the original executed checks. The [independent review](reviews/INDEPENDENT_REVIEW.md) records review of draft 0.1. The [assessment revision addendum](reviews/ASSESSMENT_ADDENDUM.md) covers the v0.2 extension and its validation.

## Status and authority

The documents define the intended product behavior. Examples illustrate that behavior. Prototypes demonstrate only the properties explicitly listed in their reports. In a discrepancy, use the documented contract and fix or clearly label the experiment; do not broaden the production contract to match a shortcut in a spike.

This package contains no live Slack, Sentry, Linear, or GitHub data, credentials, or integrations. All business examples are synthetic. Research links identify the upstream sources inspected, including the user-provided Tagore repository.

## First implementation milestone

A planner ingests a synthetic Sentry trigger, reuses or creates one goal, creates a task, and hands it to exactly one of two competing workers. The worker records evidence and a result. A fresh agent reconstructs the goal context and explicitly evaluates the outcome. Repeating input or retrying a committed request does not duplicate durable work. Reading an observation does not make it appear newly verified.

See the validation document and prototype reports for what has already been exercised and what remains to implement.
