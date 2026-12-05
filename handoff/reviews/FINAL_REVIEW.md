# Final independent design consistency review

**December 5, 2026 · Verdict: ready to hand off for implementation.**

An independent reviewing agent found no remaining blocking inconsistency after the corrections below. This verdict concerns the specification and illustrative artifacts. It does not certify a working Rust implementation or passing product acceptance tests.

## Scope

Reviewed README, implementation prompt, AGENTS instructions, design chapters 01–07, guest API declarations, returned-record and batch schemas, relationship contract, synthetic JSON fixtures, five guest Python examples, body templates, and Rust runtime scaffold. Mechanical validation and actual Monty guest checks are reported separately in VALIDATION.md.

## Material issues resolved

| Issue | Verified resolution |
| --- | --- |
| Completed change-feed windows could strand later events | Fixed-window next_cursor is distinct from always-present checkpoint_cursor. A new poll captures a fresh high water; continuation tokens cannot acknowledge progress. |
| A new Source could discover an existing Observation invisibly | A previously absent Source–Observation association emits one discovery event. Repeated acquisitions stay bookkeeping and do not revise the Observation. |
| Later mutations could change earlier feed-page membership | Filters use immutable event data and referenced revision/association snapshots. Ordinary list/search pagination remains explicitly best effort. |
| Terminal Goals could acquire unfinished new Tasks | New Task creation checks the owning Goal inside the transaction. Terminal Goals reject new Tasks; existing successful replay/reuse retains its normal semantics. |
| Batches needed exact references to newly created records | Item-returning operations provide a host-produced ref; aliases select that complete reference. |
| Capability semantics differed across chapters | Read, work, and policy are independent grants bound outside guest code. |
| Exact-reference shapes differed | The canonical shape is vault_id, id, revision throughout. |
| Ad hoc rechecks unnecessarily required Source configuration | Reports permit a null Source ref with explicit scope and no progress advancement. |
| Assessment supersession could point to itself | Replacement must be a distinct active Assessment; only the predecessor is mutated. |
| Completion and recovery needed sharper boundaries | Goal completion accepts active/paused only. Explicit reconciliation can clear a hold while keeping blocked/paused state and creates a real revision. |

Minor inconsistencies in builtin names, list_paths, ingestion scope, deferral timing, script-feed exclusion, and record_scan naming were also corrected.

## Model and examples

The package retains six kinds: Source, Observation, Concern, Assessment, Goal, Task. It does not reintroduce a Trigger kind, Guardrail kind, verification subsystem, or scheduler.

Examples use the declared names and parameter shapes. Fixtures and tokens are synthetic. The planner treats work-key conflicts as an instruction to inspect existing work. Completion selects exact evidence references. The worker preserves recoverable claim information and checks current ownership before returning executable context. Guidance does not claim to enforce the caller's independent external tools.

## Runtime evidence boundary

The Rust scaffold is explicitly uncompiled and unexecuted. Its fixture-only callbacks are distinct from the product API. The package distinguishes the Rust host from the separate Monty worker and distinguishes source-verified pins/observed worker version from successful Rust compilation.

The first real Rust build and runtime-boundary exercise remain the first implementation gate. Real domain/SQLite integration, races, retries, recovery, and acceptance scenarios remain required implementation work.

No further domain kind or infrastructure subsystem is needed to address the issues found in this review.
