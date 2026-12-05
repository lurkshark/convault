# Read-only candidate retrieval. No progress is acknowledged here.
import ctx
filters = args["filters"]
checkpoint = ctx.get_checkpoint(
    args["consumer"],
    filters=filters,
    processor_version=args["processor_version"],
)
result = {"checkpoint": checkpoint}
if checkpoint["ok"]:
    page = ctx.changes(
        args["consumer"],
        filters=filters,
        cursor=checkpoint["value"]["cursor"],
        limit=50,
    )
    result["changes"] = page
    result["context"] = ctx.get_context(args["concern_id"], max_bytes=65536)
    result["prior_reviews"] = ctx.list_reviews(concern_id=args["concern_id"], limit=50)
result
