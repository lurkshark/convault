"""Proposed builtin.worker.next procedure source.

args: {request_id: str, capabilities: list[str]}
The caller uses a new request_id for a new poll, and the same ID to recover an
uncertain poll. A replayed claim must be checked for current ownership before
external work. A context retrieval error does not roll back the claim.
"""
import context

claim = context.claim_next_task(
    capabilities=args.get("capabilities", []),
    lease_seconds=600,
    request_id=args["request_id"],
)
if claim is None:
    result = {"status": "idle"}
else:
    brief = context.get_task_context(claim["task"]["id"])
    result = {"status": "claimed", "claim": claim, "context": brief}
result
