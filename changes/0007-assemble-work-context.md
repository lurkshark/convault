---
module: views
set:
  depends_on: [vault]
  interface: [src/lib.rs, Cargo.toml]
---

## Motivation

A new process needs enough context to act on a claim and later explain its result without the previous worker's memory.

## Interface

Expose task, goal and Assessment briefs assembled from the selected vault using its retained reads. Add the matching vault path dependency. Return plain serializable data and respect an output budget.

## Added

### new:worker-brief
The task brief MUST include the task action, expected result, owning goal and criteria, relevant concerns, all active vault guardrails, linked evidence, pinned interpretations and attempts with prior results. Keep claim secrets out of briefs. A subsequent independent handle can recover the same evidence. Reads preserve authored freshness and content revisions.

### new:evaluation-brief
The goal brief MUST distinguish task progress, evaluation status and criteria, and include task result evidence and exact cited Assessments. An Assessment brief MUST distinguish conclusion, uncertainty and the unsupported basis note, and resolve each based_on target at its recorded revision after later edits. Use bounded traversal. Reject a budget too small for mandatory guidance.

## Modified

## Removed

## Decisions
