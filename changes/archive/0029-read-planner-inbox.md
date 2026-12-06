---
audit_rounds: 1
module: context-vault
phase: applied
run: 20261206T050305-e633d10d8dfde0fce67bd6c2
---

## Motivation

An agent restarting its planning loop needs a read-only view of unacknowledged material and prior decisions.

## Interface

Ship reserved cv run planner.inbox through the normal checked Monty invocation with a read ceiling, args and child envelopes per handoff/examples/planner_inbox.py. Retrieve the consumer checkpoint, bounded change page, current Concern and full guidance, relevant linked work and prior reviews. Use ordinary APIs and preserve recoverable errors from each read. Restrict get_context extensions to the needed Concern subject and report bounded omissions or an impossible budget. Verify missing grant, current context after a policy revision, unchanged checkpoint, absence of mutation receipts and fresh process restart.

## Added

### CV-031
planner.inbox MUST return a bounded change page from the stored consumer position, current Concern and guidance and relevant review/work context. Running it never acknowledges or mutates progress and cannot exceed read authority.

## Modified

## Removed

## Decisions

- Concern context returns current Goals and Tasks linked through Goal motivation, `related_to`, or recorded review decisions, and includes the Tasks owned by those Goals. Earlier Concern revisions still establish a link to the current Concern by identity.

## Notes

- `NEXTEST_TEST_THREADS=4 fireweed verify read-planner-inbox` passed the fail-first gate with Monty 1.7.0. The three CV-031 evals failed on the current implementation. Two reached the CLI's unknown-program validation and one reached the direct `get_context` rejection of a Concern ID. The earlier module run passed all 169 existing evals.
- The Rust boundary hook, formatting check, Clippy with warnings denied, and `git diff --check` passed.
- The retained CLI and Rust dispatch entry points suffice without a stub. The implementation can register the builtin and its grant ceiling in `src/internal/probe.rs`, put the checked guest in `src/internal/execute/planner_inbox.py`, and extend Concern argument validation and context assembly in `src/internal/execute/arguments.rs`, `src/internal/dispatch.rs`, and `src/internal/store/context.rs`. These paths are implementation-writable.
- The read-ceiling eval substitutes a checked write probe through the selected Monty worker. Ordinary `cv exec` with all three grants advanced the checkpoint and revised guidance. The same probe through `cv run planner.inbox` reached the current CLI's unknown-program validation. The eval requires `CAPABILITY_DENIED` for both writes after registration and checks the stored checkpoint, guidance, event feed, and receipt lookups.
- The revised fail-first gate passed with 169 passing evals and four expected CV-031 failures. A read-only `cv exec` control returned `CAPABILITY_DENIED` for both writes. The Rust boundary hook, formatting check, Clippy with warnings denied, and `git diff --check` passed.
- Implementation verification passed all 173 evals on Monty 1.7.0, including the four CV-031 evals. The Rust boundary hook, formatting check, Clippy with warnings denied, and `git diff --check` passed.
- A checked CLI smoke run retrieved a Goal linked only through a review and the Task it owns. Null and Task IDs in `concern_id` returned validation errors for the two Concern reads while preserving the checkpoint and change page.
## Provenance

- evals 2026-12-06T05:08:15.718033Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=172 failing=3 passing=169
- audit 2026-12-06T05:10:02.564482Z agent=manual fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- evals 2026-12-06T05:14:36.62783Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=173 failing=4 passing=169
- audit 2026-12-06T05:15:00.130998Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-06T05:20:53.21802Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=173 failing=0 passing=173

## Audit

No findings; checked CV-031
