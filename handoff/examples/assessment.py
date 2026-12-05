import ctx
result = ctx.create_item(
    kind="assessment",
    title=args["title"],
    body=args["interpretation"],
    fields={"basis": args["basis"]},
    request_id=args["request_id"],
)
result
