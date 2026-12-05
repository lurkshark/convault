---
module: views
phase: applied
run: 20261205T045417-57fd1e30bc42f4b1549a064b
set:
    depends_on:
        - vault
    interface:
        - src/lib.rs
        - Cargo.toml
---

## Motivation

A new process needs enough context to act on a claim and later explain its result without the previous worker's memory.

## Interface

Expose task, goal and Assessment briefs assembled from the selected vault using its retained reads. Add the matching vault path dependency. Return plain serializable data and respect an output budget.

## Added

### VW-001
The task brief MUST include the task action, expected result, owning goal and criteria, relevant concerns, all active vault guardrails, linked evidence, pinned interpretations and attempts with prior results. Keep claim secrets out of briefs. A subsequent independent handle can recover the same evidence. Reads preserve authored freshness and content revisions.

### VW-002
The goal brief MUST distinguish task progress, evaluation status and criteria, and include task result evidence and exact cited Assessments. An Assessment brief MUST distinguish conclusion, uncertainty and the unsupported basis note, and resolve each based_on target at its recorded revision after later edits. Use bounded traversal. Reject a budget too small for mandatory guidance.

## Modified

## Removed

## Decisions

The Rust brief functions take a selected `VaultSession` and return JSON objects that use vault envelope field names for record data. An open goal has a null resolution, and the goal brief associates result evidence with the task that produced it.

Measure the budget against the compact JSON encoding of the whole brief. The typed budget error reports the requested record ID, the supplied budget and the minimum required bytes.

Task and goal briefs omit observation bodies from their evidence sections when the full brief exceeds the budget. They retain every observation's identity, revision and other envelope fields in the minimum-sized brief.

## Notes

The task, goal and Assessment entry points delegate to disposable stubs in `packages/views/src/internal.rs`. That file is implementation-writable and can be replaced without changing the retained interface.

`cargo test --offline -p views --test work_context` ran five cases. All five reached the brief stubs and failed, covering both VW-001 and VW-002. `fireweed verify assemble-work-context` accepted the fail-first results and reported an eval-to-disposable line ratio warning for the stubbed module.

After implementation, `fireweed verify assemble-work-context` and all 53 tests in `cargo test --offline --workspace` passed. A temporary probe verified guardrails across multiple pages and the exact compact size boundary for a brief with a large observation body.

## Provenance

- evals 2026-12-05T04:59:09.294509Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=5 failing=5 passing=0
- audit 2026-12-05T04:59:27.924307Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T05:02:32.838187Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=5 failing=0 passing=5

## Audit

No findings; checked VW-001, VW-002
