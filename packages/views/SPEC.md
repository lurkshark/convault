---
depends_on:
    - vault
id_prefix: VW
interface:
    - src/lib.rs
    - Cargo.toml
name: views
---

# views

## Specs

### VW-001
The task brief MUST include the task action, expected result, owning goal and criteria, relevant concerns, all active vault guardrails, linked evidence, pinned interpretations and attempts with prior results. Keep claim secrets out of briefs. A subsequent independent handle can recover the same evidence. Reads preserve authored freshness and content revisions.

### VW-002
The goal brief MUST distinguish task progress, evaluation status and criteria, and include task result evidence and exact cited Assessments. An Assessment brief MUST distinguish conclusion, uncertainty and the unsupported basis note, and resolve each based_on target at its recorded revision after later edits. Use bounded traversal. Reject a budget too small for mandatory guidance.

### VW-003
Alongside each pinned direct basis record, an Assessment brief MUST identify material content revision differences and relevant lifecycle changes, including retraction and archive. Preserve the original conclusion, historical references, and task eligibility. Reads and unrelated metadata changes do not create review signals.

## Decisions

- assemble-work-context: The Rust brief functions take a selected `VaultSession` and return JSON objects that use vault envelope field names for record data. An open goal has a null resolution, and the goal brief associates result evidence with the task that produced it.

- assemble-work-context: Measure the budget against the compact JSON encoding of the whole brief. The typed budget error reports the requested record ID, the supplied budget and the minimum required bytes.

- assemble-work-context: Task and goal briefs omit observation bodies from their evidence sections when the full brief exceeds the budget. They retain every observation's identity, revision and other envelope fields in the minimum-sized brief.

- review-direct-basis: A changed basis entry includes a `review` object with the current `content_revision` and/or `state`, including only values that differ from its pinned record. An unchanged basis entry has no review signal.
