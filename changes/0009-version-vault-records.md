---
module: context-vault
---

## Motivation

Agents need to preserve the evidence, policies and work they actually used and detect competing revisions. A work writer must not be able to rewrite policy.

## Interface

Extend the shared Rust service and typed ctx entry points for create_item, get_item, list_items, list_links, revise_item, set_state, read_guidance and revise_guidance. Follow the 0.4 authored and returned shapes, exact refs, edit boundaries and canonical relationships in handoff/docs/03-api-and-execution.md and handoff/contracts/. Keep each mutation and receipt inside one transaction. Support the initial lifecycle and cancellation transitions needed by M1. Claiming, completion with evaluation, worker coordination, feed pagination and reviews belong to later gates.

Expose direct Rust operation dispatch without a Monty worker so Rust callers can use the same transactional domain and authorization rules as checked ctx calls. Exercise denial at both entry points. Carry existing v3 captures, revisions, events, and receipts forward through a numbered migration. Historical request retries across migration must still recognize the original validated intent. Record initial intent at creation for later work-key comparisons.

## Added

### new:versioned-items
All six kinds MUST round-trip with host-owned metadata, valid kind-specific fields and state, exact refs, and one canonical Markdown body. Reject invalid keys, invalid initial states, edits to immutable capture or work identity and unresolved, foreign or wrong-kind relationships. Historical get_item and read_guidance MUST reconstruct the exact requested versions after edits in other processes. Typed discovery and link reads MUST expose validated relationships, including their exact revisions where specified. Each vault has one versioned guidance document.

### new:authorized-revision
Host-bound read, work and policy MUST be independent on the direct service and CLI callbacks. Creating, revising or changing the state of Source and Concern and revising guidance require policy. Other mutations require work and inspection requires read. Concurrent writers with one expected revision permit only one distinct edit. A stale no-op fails, while a valid no-op creates only a successful changed=false receipt without changing the revision, timestamp or event stream.

## Modified

## Removed

## Decisions
