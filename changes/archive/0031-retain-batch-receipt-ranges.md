---
bases:
    CV-030: "16712328"
module: context-vault
phase: applied
run: 20261206T052745-3386fbef53b7e6cb279bc54d
---

## Motivation

A planner recovering after a guest exception needs the complete receipts for its confirmed mutations. At 49df254, a checked guest committed two Observations in one batch and then raised. The CLI's confirmed receipt reported only commit_seq 2, while get_receipt for the same request returned seq_range 1 through 2. Chapter 3 specifies that the execution report includes known mutation receipts and that a batch receipt returns its affected sequence range.

## Interface

Carry the stored inclusive first and last sequence into the ordinary Rust ExecutionReport receipt and the CLI report's receipts array. The confirmed receipt, callback envelope and later receipt lookup must agree on a batch's range, including when the final expression discards the callback value, a later guest error occurs, or the call replays after other writes. Use the established callback representation for batches that emit no events and preserve the standalone receipt shape. A failed or unknown batch keeps the existing recovery behavior. Make any necessary retained Rust receipt field available in the eval step so verification can compile while failing on the missing range.

## Added

## Modified

### CV-030
apply_batch MUST atomically commit its allowed commands and one outer receipt or roll back every child and sequence. Typed markers can reference only earlier named results. Authorization and domain checks apply to each child. Matching retries recover the entire ordered outcome. Known batch receipts retain the same inclusive event range in the Rust and CLI execution reports as in the callback and receipt lookup, including after later guest failure.

## Removed

## Decisions

- Rust exposes the range through `MutationReceipt::seq_range() -> Option<SequenceRange>` with inclusive `first` and `last` fields. The accessor returns `None` for standalone mutations and batches that emit no events.

## Notes

- `NEXTEST_TEST_THREADS=4 fireweed verify retain-batch-receipt-ranges` passed the fail-first gate with Monty 1.7.0. Of 179 evals, 176 passed and the three new CV-030 range evals failed at the expected assertions. The CLI omitted `seq_range` after a guest exception and after discarding the callback result. The typed Rust receipt returned `None` after a guest exception even though receipt lookup and the event feed confirmed the inclusive bounds. The no-event and standalone controls passed.
- The formatting check, Clippy with warnings denied, and `git diff --check` passed.
- The existing constructors compile against the temporary receipt definition in `src/internal/receipt.rs`. Implementation can replace its range stub, populate the bounds on new and replayed receipts in `src/internal/store/capture.rs`, and include the range in the execution report JSON in `src/internal/probe.rs`. All three paths are implementation-writable.
## Audit

No findings; checked CV-030
## Provenance

- evals 2026-12-06T05:33:32.40356Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=179 failing=3 passing=176
- audit 2026-12-06T05:33:55.568891Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T05:36:00.956753Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=179 failing=0 passing=179

