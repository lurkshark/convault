---
module: context-vault
---

## Motivation

A CLI caller requesting 512 KiB received a 263,897-byte Task context pack. The API resource table sets a 256 KiB maximum even when the caller asks for more.

## Interface

Apply the handoff context response ceiling to the serialized get_context value in the direct service, checked guest and worker.next. Preserve the 64 KiB default and caller-selected smaller budgets. Clamp larger requests so a small pack still succeeds. Use the same effective limit for mandatory Task, Goal and full guidance and for optional material, omission metadata and budget_bytes. If optional records do not fit, return a bounded pack with visible omissions. If mandatory context cannot fit, return BUDGET_EXCEEDED. A failed read in the builtin preserves its recoverable claim. Verify explicit budgets below, at and above 262144 and maintain exact accepted-byte accounting.

## Added

### new:context-size-ceiling
Task context MUST fit the smaller of the requested byte budget and 256 KiB, including budget and omission metadata. Both the service and worker.next must visibly omit optional records or report BUDGET_EXCEEDED when mandatory content exceeds that ceiling.

## Modified

## Removed

## Decisions
