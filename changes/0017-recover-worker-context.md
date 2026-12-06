---
module: context-vault
phase: impl
run: 20261206T015528-12e519177ee814dee4ede963
---

## Motivation

After an external draft PR was created but its acknowledgement lost, the replacement worker needs the prior marker, exact evidence and current instructions before deciding whether to act.

## Interface

Implement Task get_context and reserved cv run --vault DIR --actor ACTOR --allow read,work worker.next --args FILE through the same checked Monty runner and service as cv exec. Follow handoff/examples/worker_next.py and its claim/status/context result shapes. Accept optional context byte budget for the builtin. Return an explicit failure/recovery outcome if acquisition fails; preserve the original claim and its receipt on later failures. Enforce the ceiling of read/work. In one read snapshot gather full current Task, Goal and guidance, claim pins, prior attempts with count and attributed evidence, dependency results and selected exact linked records. Return watermark, exact included refs, actual serialized usage and visible bounded omissions. Handle impossible mandatory content with BUDGET_EXCEEDED. Use a runner-side simulated provider outside the vault and demonstrate through independent CLI processes: persist intent and stable marker, create the draft then lose the acknowledgement, expire and replace at a controlled instant, append late URL observation as the old owner, reject its completion, and make successor read evidence and find/reuse one artifact by marker. Demonstrate finite runner retries via not_before backoff and a blocked Task after exhaustion. Make this scenario runnable as an integration eval; keep provider artifacts local.

## Added

### CV-020
A Task context pack MUST report one snapshot watermark, complete current guidance and the Task and Goal, claim-time refs, prior attempts and evidence, dependency results, exact selected references, budget usage and visible omissions. An impossible mandatory budget fails. worker.next MUST return executable work only after confirming live ownership and successfully reading context, preserving recovery information after failure. A replacement can find and reuse a simulated provider artifact from the prior marker and late evidence. The runner bounds attempts, backs off and blocks exhausted work.

## Modified

## Removed

## Decisions

- `worker.next` accepts `max_bytes` in the JSON args file and defaults to 65,536. Changing this read budget on an otherwise identical poll replays the claim and reads fresh context.
- The pack's `items` contains full records, including the current Task and Goal. `included_refs` lists the exact revisions of those records, while `claim_pins` carries the claim's `task_ref`, `goal_ref` and `guidance_revision`.
- `prior_attempt_count` counts earlier attempts independently of how many the pack can include. `prior_attempts` groups attributed `evidence` under each attempt, and `dependency_results` entries carry `task_ref`, `state` and `result_refs`.
- `budget_bytes` counts the compact UTF-8 JSON of the pack value, including its own field. Omissions aggregate counts by section, with `section: "items"` identifying omitted full records.

## Notes

- `fireweed verify recover-worker-context --json` passed the evals gate with Monty 1.7.0. All 115 existing evals passed and all six CV-020 evals failed on the baseline. Direct dispatch returns `VALIDATION_ERROR` for unknown `get_context`, the checked guest reports the missing `ctx.get_context` attribute, and the CLI prints usage for the unrecognized `run` subcommand.
- The recovery and retry scenarios are runnable with `cargo nextest run --offline -p context-vault -E 'test(test_cv_020)'`. The simulated provider stores drafts in the eval's temporary directory outside the vault. The retry fixture uses three attempts with 30-second and 60-second backoffs.
- Implement the context snapshot in `src/internal/store/` and register the operation in `src/internal/dispatch.rs`, `src/internal/execute/arguments.rs` and `src/internal/execute.rs`. The reserved command can enter through `src/internal/probe.rs` and use the existing checked runner. These files are implementation-writable and the retained Rust and CLI entry points need no stub.
## Audit

No findings; checked CV-020
## Provenance

- evals 2026-12-06T02:01:41.550474Z agent=python3 fireweed=0.3.1 playbook=5e05bacdae954379b468564c11429c5532016e26a7afbcd418f9bdb9441e151c tests=121 failing=6 passing=115
- audit 2026-12-06T02:02:03.486516Z agent=python3 fireweed=0.3.1 playbook=af82dfbbb21a41a13c693f48de95ff7540e3b1a20f18c8f6a1a65e0106b7dc96 tests=0 failing=0 passing=0

