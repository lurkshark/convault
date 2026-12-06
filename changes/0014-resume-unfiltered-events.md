---
module: context-vault
---

## Motivation

A caller reading more events than fit on the first unfiltered changes page receives a next_cursor which the next call rejects. The same happens with the returned checkpoint_cursor. An existing M1 caller cannot follow either advertised token. The handoff distinguishes continuing one read window from starting a new poll.

## Interface

Honor the tokens already emitted by unfiltered changes through the direct API and checked CLI, including when reopened in another process. Bind tokens to the vault, epoch, subscription and empty filters. Keep explicit after_seq for starting a read without a cursor. Reject incompatible or malformed tokens and ambiguous input, preserving the database. Add the documented complete and subscription fields. Scope this fix to the currently supported unfiltered event read. Consumer checkpoint storage, filtered feeds and planner workflows belong to M3.

## Added

### new:unfiltered-event-continuation
An unfiltered changes page MUST report its subscription, high_water, scanned_through and complete flag. A returned next_cursor resumes within the same high water. A checkpoint_cursor resumes after the last scanned sequence with a fresh high water. Reject invalid or mismatched cursors and a cursor combined with explicit after_seq. Fresh CLI processes can traverse every event once across pages despite intervening writes.

## Modified

## Removed

## Decisions
