import ctx
from typing import Any


def live(status: dict[str, Any]) -> bool:
    return (
        status["ok"]
        and status["value"]["status"] == "current"
        and status["value"]["owned_by_caller"]
    )


claim = ctx.claim_next_task(
    capabilities=args.get("capabilities"),
    request_id=args.get("request_id"),
    lease_seconds=600,
    task_ref=args.get("task_ref"),
)
result: dict[str, Any] = {"claim": claim, "executable": False}
if claim["ok"] and claim["value"] is not None:
    value = claim["value"]
    task_id = value["task"]["id"]
    attempt_id = value["attempt_id"]
    status = ctx.get_claim_status(task_id, attempt_id)
    result["status"] = status
    if live(status):
        context = ctx.get_context(task_id, max_bytes=args.get("max_bytes", 65536))
        if context["ok"]:
            # Context retrieval can race with lease expiry or revocation.
            status = ctx.get_claim_status(task_id, attempt_id)
            result["status"] = status
        if live(status):
            result["context"] = context
            result["executable"] = context["ok"]
    if not result["executable"]:
        result["recovery_required"] = True
result
