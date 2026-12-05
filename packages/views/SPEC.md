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

### VW-004
Selected-vault Markdown reads MUST expose stable root and kind indexes and current and historical records with followable pinned links. Honor inclusive one-based line ranges and a finite UTF-8 byte limit. Reject invalid paths, traversal, unknown items, revisions and wrong-kind paths before returning content. Use the same view for virtual and direct file reads.

### VW-005
Task, goal and Assessment briefs MUST identify omitted content and included references within their compact JSON byte budget. Preserve mandatory task/goal guidance and all active guardrails, report a usable minimum budget when they cannot fit, and distinguish missing items from omissions. Include dependency outcomes in task briefs. Indicate the encoded size, and report delivered content for per-invocation materialization accounting.

## Decisions

- assemble-work-context: The Rust brief functions take a selected `VaultSession` and return JSON objects that use vault envelope field names for record data. An open goal has a null resolution, and the goal brief associates result evidence with the task that produced it.

- assemble-work-context: Measure the budget against the compact JSON encoding of the whole brief. The typed budget error reports the requested record ID, the supplied budget and the minimum required bytes.

- assemble-work-context: Task and goal briefs omit observation bodies from their evidence sections when the full brief exceeds the budget. They retain every observation's identity, revision and other envelope fields in the minimum-sized brief.

- review-direct-basis: A changed basis entry includes a `review` object with the current `content_revision` and/or `state`, including only values that differ from its pinned record. An unchanged basis entry has no review signal.

- read-bounded-markdown: Kind indexes use `/<plural-kind>/index.md` and link to the next page using a `cursor` query parameter. Each page lists up to 50 records.

- read-bounded-markdown: Markdown reads allow up to 64 KiB of UTF-8 per response after selecting the requested lines. Over-limit reads return a typed error for the path and limit.

- read-bounded-markdown: Briefs include `encoded_bytes`, revisioned `included` references, and revisioned `omitted` references that name the omitted field. An Assessment brief may omit the observation body of a direct basis record while retaining the pin and review signal.

- read-bounded-markdown: Task briefs report each direct predecessor's current ID, revision, state, and result. For invocation accounting, a brief reports each delivered record projection at its compact JSON size, including evidence envelopes whose bodies were omitted.
