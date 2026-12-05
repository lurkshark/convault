# Proposed builtin worker.next. New poll => new request_id.
import ctx
claim = ctx.claim_next_task(
    capabilities=args["capabilities"],
    request_id=args["request_id"],
    lease_seconds=600,
)
result = {"claim": claim, "executable": False}
if claim["ok"] and claim["value"] is not None:
    value = claim["value"]
    status = ctx.get_claim_status(value["task"]["id"], value["attempt_id"])
    result["status"] = status
    if status["ok"] and status["value"]["status"] == "current" and status["value"]["owned_by_caller"]:
        context = ctx.get_context(value["task"]["id"], max_bytes=65536)
        result["context"] = context
        result["executable"] = context["ok"]
        if not context["ok"]:
            result["recovery_required"] = True
    else:
        result["recovery_required"] = True
result
