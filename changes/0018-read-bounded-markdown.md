---
module: views
---

## Motivation

An agent needs to inspect the same evidence through small structured briefs and stable Markdown links.

## Interface

Expose a shared read-only projection for direct read_text and Monty virtual OS reads. Support root, paginated kind indexes, seven record directories and /history/<id>/<revision>.md. Account for the delivered item revisions, ranges and sizes using the same host-supplied invocation ID across direct and virtual reads. Keep Markdown output useful for reading prose, finding record IDs and following versioned evidence links.

## Added

### new:read-markdown
Selected-vault Markdown reads MUST expose stable root and kind indexes and current and historical records with followable pinned links. Honor inclusive one-based line ranges and a finite UTF-8 byte limit. Reject invalid paths, traversal, unknown items, revisions and wrong-kind paths before returning content. Use the same view for virtual and direct file reads.

### new:bound-context
Task, goal and Assessment briefs MUST identify omitted content and included references within their compact JSON byte budget. Preserve mandatory task/goal guidance and all active guardrails, report a usable minimum budget when they cannot fit, and distinguish missing items from omissions. Include dependency outcomes in task briefs. Indicate the encoded size, and report delivered content for per-invocation materialization accounting.

## Modified

## Removed

## Decisions
