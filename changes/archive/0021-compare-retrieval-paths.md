---
module: app
phase: applied
run: 20261205T091823-ecb73332dcc555f2fd9a3f81
---

## Motivation

CLI users need repeatable evidence that both retrieval paths can support the same response draft.

## Interface

Expose run ALIAS with JSON args and optional expected revision, describe and procedures list using the production runtime and existing CLI authority, output and exit conventions. Allow read-only discovery with --vault DIRECTORY describe [TOPIC] and procedures list. Preserve the explicit actor and mode on exec and run. Use the runtime invocation identity in the JSON envelope for calls that reach Monty. Retain a runnable fresh-process comparison that prints the measured evidence IDs, host response and final answer byte counts, and actual host calls for STATUS.md.

## Added

### APP-007
Independent CLI processes MUST run a saved read procedure twice with validated args and fresh globals, discover and describe it, and expose resolved revision and hash. Verify read ceilings and lower-privilege callers, including direct, batch and virtual-write denial, traversal and cross-vault isolation. Exercise the supplied guest examples through production services.

### APP-008
On the same support task corpus, structured queries and bounded Markdown reads MUST answer the same historical evidence question. Compare evidence IDs, returned bytes and host calls from the two real runs. Acquire the task with builtin.worker.next, verify its no-post guardrail and save a support-response draft citing the evidence. Prove a post-claim brief failure is recoverable in a fresh process.

## Modified

## Removed

## Decisions

- `run ALIAS` accepts its JSON object through `--args-file FILE` and its current-revision guard through `--expected-revision REVISION`.
- CLI invocation envelopes expose the runtime's resolved procedures and counters under `metadata.procedures`, `metadata.host_calls`, `metadata.returned_bytes`, and `metadata.result_bytes`. The runtime invocation ID occupies the existing top-level `invocation_id` field.

## Notes

- `fireweed verify compare-retrieval-paths` accepted the fail-first results. Eleven app evals passed, including vault isolation and bounded reads. The other five failed with `INVALID_ARGUMENTS` at the CLI parser for `describe` or `run`, covering APP-007 and APP-008.
- A disposable probe using the public production Runtime passed the authority, supplied guest, claim recovery, and comparison scenarios. On that probe both retrieval paths returned the same two revision-1 observations in five host calls and produced a 266-byte final answer. The structured path delivered 4,457 host response bytes and the Markdown path delivered 2,577. The retained CLI comparison can report its own measurements once the commands and metadata are wired.
- The implementation-writable command parser, runtime dispatch and invocation envelope are in `packages/app/src/internal.rs`. No stubs were needed. Run the retained comparison from the workspace root with `python3 -IB packages/app/tests/support/retrieval.py target/debug/context-vault` after building the CLI.
- Implementation passed `fireweed verify compare-retrieval-paths`. The standalone CLI comparison returned the same two revision-1 Observations in both runs: `obs_21dba9d42e406dbd32405b407a1a10e5` and `obs_7cdcba395c81eeda8794a9746bcdcbc9`. The structured run delivered 4,457 host response bytes and the bounded Markdown run delivered 2,577. Each made five host calls and produced a 266-byte final answer. The retained eval reconciles the envelope counters against vault deliveries by invocation ID and checks the saved draft and post-claim recovery.
## Provenance

- evals 2026-12-05T09:25:12.923221Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=16 failing=5 passing=11
- audit 2026-12-05T09:25:31.3191Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0
- impl 2026-12-05T09:28:49.286325Z agent=python3 fireweed=0.3.1 playbook=5f856d6bcab308b9ff1a8a7c03b9d2547744112aba81dd30dea8f61ec8062b03 tests=16 failing=0 passing=16

## Audit

No findings; checked APP-007, APP-008
