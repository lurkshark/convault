import ctx
from typing import Any

consumer = args["consumer"]
filters = args["filters"]
checkpoint = ctx.get_checkpoint(
    consumer,
    filters=filters,
    processor_version=args["processor_version"],
)
result: dict[str, Any] = {"checkpoint": checkpoint}
if checkpoint["ok"]:
    result["changes"] = ctx.changes(
        consumer,
        filters=filters,
        cursor=checkpoint["value"]["cursor"],
        limit=50,
    )
    concern_id = args["concern_id"]
    if not isinstance(concern_id, str) or not concern_id.startswith("con_"):
        # Keep the reads scoped to a Concern. Null would list every review,
        # and get_context also accepts Task IDs.
        concern_id = ""
    result["context"] = ctx.get_context(concern_id, max_bytes=65536)
    result["prior_reviews"] = ctx.list_reviews(concern_id=concern_id, limit=50)
result
