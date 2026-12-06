---
bases:
    CV-030: "16712328"
module: context-vault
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
