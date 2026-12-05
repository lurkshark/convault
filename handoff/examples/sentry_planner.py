"""Illustrative proposed guest API; not runnable against the smaller spike.

Assumes a work-mode caller injected args containing actual IDs for an existing
user-authored concern and supplied synthetic source payload below.
The external Sentry/GitHub retrieval/actions remain outside this program.
"""
import context

episode = "checkout-issue-123:reopen-2"
incoming = context.ingest_trigger(
    source={"service": "sentry", "namespace": "example/payments",
            "object_type": "issue", "object_id": "123"},
    episode_key="reopen-2",
    title="Checkout timeout on empty response",
    body="Synthetic captured Sentry event: checkout retries an empty response.",
    source_version="event-456",
    capture_selector="event-summary",
    is_partial=True,
    request_id=episode + ":ingest",
)

goal = context.ensure_goal(
    dedupe_key=args["concern_id"] + ":" + episode,
    title="Diagnose and fix the checkout timeout",
    outcome="A supported diagnosis and a tested fix available as a draft PR.",
    acceptance_criteria=[
        "Diagnosis cites the captured failure and relevant code revision.",
        "Regression coverage demonstrates the intended behavior.",
        "A draft PR reference and its verification results are recorded.",
    ],
    trigger_ids=[incoming["trigger"]["id"]],
    concern_ids=[args["concern_id"]],
    observation_ids=[incoming["observation"]["id"]],
    request_id=episode + ":goal",
)
goal_id = goal["item"]["id"]
if not goal["definition_matches"]:
    raise RuntimeError("Existing goal differs; inspect it before changing its plan.")

task = context.ensure_task(
    goal_id=goal_id,
    dedupe_key="investigate",
    title="Investigate the reported timeout",
    action="Inspect the event and repository, then record evidence and a diagnosis.",
    expected_result="Supported diagnosis or a precise explanation of missing information.",
    required_capabilities=["repository-read", "sentry-read"],
    request_id=episode + ":investigate-task",
)
if not task["definition_matches"]:
    raise RuntimeError("Existing task differs; inspect it before changing its action.")

triage_request = episode + ":triage"
# A receipt recovers the exact earlier decision. Rebuilding it with a newer
# expected_revision under its successful request ID would be a conflicting reuse.
if context.get_receipt(triage_request) is None:
    # The ingest receipt is stable across retries. Re-reading here can race
    # another retry and change this request's expected_revision. If this original
    # revision is stale, inspect the changed context and create a new decision/ID.
    trigger = incoming["trigger"]
    context.record_triage(
        trigger["id"], expected_revision=trigger["revision"], disposition="linked",
        reviewed_observation_ids=[incoming["observation"]["id"]],
        goal_ids=[goal_id], rationale="Investigate under the standing Sentry concern.",
        request_id=triage_request,
    )
print({"goal_id": goal_id, "task_id": task["item"]["id"]})
