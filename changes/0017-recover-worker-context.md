---
module: context-vault
---

## Motivation

After an external draft PR was created but its acknowledgement lost, the replacement worker needs the prior marker, exact evidence and current instructions before deciding whether to act.

## Interface

Implement Task get_context and reserved cv run --vault DIR --actor ACTOR --allow read,work worker.next --args FILE through the same checked Monty runner and service as cv exec. Follow handoff/examples/worker_next.py and its claim/status/context result shapes. Accept optional context byte budget for the builtin. Return an explicit failure/recovery outcome if acquisition fails; preserve the original claim and its receipt on later failures. Enforce the ceiling of read/work. In one read snapshot gather full current Task, Goal and guidance, claim pins, prior attempts with count and attributed evidence, dependency results and selected exact linked records. Return watermark, exact included refs, actual serialized usage and visible bounded omissions. Handle impossible mandatory content with BUDGET_EXCEEDED. Use a runner-side simulated provider outside the vault and demonstrate through independent CLI processes: persist intent and stable marker, create the draft then lose the acknowledgement, expire and replace at a controlled instant, append late URL observation as the old owner, reject its completion, and make successor read evidence and find/reuse one artifact by marker. Demonstrate finite runner retries via not_before backoff and a blocked Task after exhaustion. Make this scenario runnable as an integration eval; keep provider artifacts local.

## Added

### new:recover-worker-context
A Task context pack MUST report one snapshot watermark, complete current guidance and the Task and Goal, claim-time refs, prior attempts and evidence, dependency results, exact selected references, budget usage and visible omissions. An impossible mandatory budget fails. worker.next MUST return executable work only after confirming live ownership and successfully reading context, preserving recovery information after failure. A replacement can find and reuse a simulated provider artifact from the prior marker and late evidence. The runner bounds attempts, backs off and blocks exhausted work.

## Modified

## Removed

## Decisions
