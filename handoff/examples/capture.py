# The caller has already used its external tool. This program stores that data.
import ctx
result = ctx.create_item(
    kind="observation",
    title=args["title"],
    body=args["captured_text"],
    fields=args["provenance"],
    request_id=args["request_id"],
)
result
