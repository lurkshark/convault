---
module: context-vault
phase: applied
run: 20261206T024759-bdfd6e68d528150a9bc41418
---

## Motivation

A CLI caller requesting 512 KiB received a 263,897-byte Task context pack. The API resource table sets a 256 KiB maximum even when the caller asks for more.

## Interface

Apply the handoff context response ceiling to the serialized get_context value in the direct service, checked guest and worker.next. Preserve the 64 KiB default and caller-selected smaller budgets. Clamp larger requests so a small pack still succeeds. Use the same effective limit for mandatory Task, Goal and full guidance and for optional material, omission metadata and budget_bytes. If optional records do not fit, return a bounded pack with visible omissions. If mandatory context cannot fit, return BUDGET_EXCEEDED. A failed read in the builtin preserves its recoverable claim. Verify explicit budgets below, at and above 262144 and maintain exact accepted-byte accounting.

## Added

### CV-024
Task context MUST fit the smaller of the requested byte budget and 256 KiB, including budget and omission metadata. Both the service and worker.next must visibly omit optional records or report BUDGET_EXCEEDED when mandatory content exceeds that ceiling.

## Modified

## Removed

## Decisions

## Notes

- `NEXTEST_TEST_THREADS=4 fireweed verify cap-task-context` passed the fail-first gate with Monty 1.7.0. All 129 existing evals passed and all four CV-024 evals failed. With a 524,288-byte request, direct dispatch and the checked guest returned 267,014-byte packs, and `worker.next` returned a 267,404-byte pack. The mandatory-content case marked the claim executable even though the Task, Goal and guidance bodies alone exceeded 262,144 serialized bytes.
- `packages/context-vault/src/internal/store/context.rs` is implementation-writable and owns the shared mandatory and optional pack assembly, omission metadata and byte accounting. Direct dispatch, checked guest calls and `worker.next` already reach this builder through the existing interface.
## Audit

No findings; checked CV-024
## Provenance

- evals 2026-12-06T02:54:02.352171Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=133 failing=4 passing=129
- audit 2026-12-06T02:54:27.623943Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T02:56:00.518914Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=133 failing=0 passing=133

