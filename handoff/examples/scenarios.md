# Synthetic workflow examples

These describe expected product behavior. They are not evidence of executed external actions.

## Sentry issue to draft PR

The caller retrieves a Sentry event. `ingest_trigger` captures its summary with source identity, event revision, and selector. A standing concern says to investigate and provide a fix as a draft PR. A guardrail says to keep PRs in draft.

The planner ensures one goal for the actionable episode and creates an investigation task. The first worker claims it and receives the event, concern, acceptance criteria, and guardrails. It captures relevant code at a commit and test output. Its reusable interpretation is stored as an Assessment with explicit based_on links to those captured versions; the task result retains a short summary and an informed_by link.

The investigation can result in a fix task, a missing-information blocker, or a reasoned decision that no fix is appropriate. The concern does not require inventing a code change when investigation disproves the report.

A later worker produces the fix using its own tools, records the PR/provider identifier and test evidence, and completes its task. The planner explicitly evaluates the goal criteria, optionally citing the Assessment. Marking the goal achieved neither merges the PR nor marks it ready for review. Any later external action is a separate task governed by then-current guidance.

## Customer support message to proposed response

The caller captures a message from a support channel and creates its trigger. A concern asks for investigated proposed responses; a guardrail says not to post to Slack.

The goal is: “Provide a response draft that addresses the request, cites internal evidence, and states remaining uncertainty.” Tasks investigate, capture evidence, and compose the draft. The draft is a goal/task deliverable stored in the vault. A successful outcome does not require a posted message. The built-in context includes the no-post guidance for every worker.

If a later user authorizes sending that specific response, their agent can update the work plan or create a send task with the approval's provenance. The local tool records guidance and outcomes; an unrelated Slack tool must enforce its own authorization boundary.

## Two captures of one file revision

At repository commit `abc123`, an agent captures `checkout.py` lines 20–45 and another captures lines 100–125. Both use the same repository/file/commit source identity, with different capture selectors. They are distinct observations. Reading either repeatedly changes only access telemetry.

Reingesting the same selector and exact body reuses that observation. A different body claiming the same source version and selector is reported as a conflict to inspect. A later commit creates a new version. The tool never treats a new retrieval from its own database as proof that the repository file has stayed unchanged.

## A worker returns after its lease expired

Worker A's claim expires after it opened a draft PR. Worker B acquires a new claim. A's completion call fails. A separately reports its PR receipt as late attempt evidence. B sees that receipt and reconciles against the provider before repeating the external action. A cannot regain task ownership through the late report.

## Repeated planning and a reopened issue

Planner runs P1 and P2 see the same trigger episode. They use different request IDs but the same goal business key. Both receive the same goal. The trigger records which evidence was triaged and the goal link.

If the source issue reopens, the agent supplies a new episode key or explicitly reopens the existing trigger. A new episode can generate a new goal business key while retaining links to the earlier diagnosis and PR. A provider's new `updated_at` value alone is not an instruction to generate a new goal.

## Coupled completion

Use `apply_batch` to add a new result observation and complete a task atomically, with a local reference from the completion command to the inserted observation. If the claim is invalid, neither command commits. If the worker only needs to preserve a late external receipt, call `report_attempt_evidence` instead; that operation never completes current work.

The first implementation should publish and test the exact batch command schema. Do not execute arbitrary Python or external tools while a batch transaction is open.

## Assessment before a goal, and reuse afterward

The agent captures a Sentry event as an Observation and writes a tentative Assessment that cites that exact capture revision. The conclusion may be useful before any goal is chosen: an upstream outage could justify monitoring, while a local retry defect could justify code investigation. An unsupported initial hypothesis is also permitted when its basis_note explicitly says evidence has not yet been captured.

When a planner chooses a goal, its informed_by link records the exact Assessment revision used. A later support-response goal can reference the same Assessment. The first goal's completion does not delete or retire it. If new code evidence changes the diagnosis, the agent revises the Assessment or creates a competing Assessment; earlier work keeps its historical references. Retrieval reports changed content or explicit retraction/supersession as reasons to review those references, without deciding that a conclusion is false or changing task states.

The standalone Assessment is appropriate here because it is reusable and may evolve independently. A small task result such as “The reproduction passed on build X” can remain inline and link its test-output Observation.
