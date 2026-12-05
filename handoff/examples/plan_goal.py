# Atomic local plan after the agent has reasoned about these inputs.
# WORK_KEY_CONFLICT means inspect/revise existing work, not choose a random key.
import ctx
result = ctx.apply_batch(
    [
        {
            "op": "create_item",
            "as": "goal",
            "args": {
                "kind": "goal",
                "title": args["goal_title"],
                "body": args["goal_body"],
                "fields": {"concern_refs": [args["concern_ref"]], "basis": args["basis"]},
                "work_key": args["work_key"],
            },
        },
        {
            "op": "create_item",
            "as": "task",
            "args": {
                "kind": "task",
                "title": args["task_title"],
                "body": args["task_body"],
                "fields": {
                    "goal_id": {"$result": "goal", "path": ["item", "id"]},
                    "dependencies": [],
                    "basis": args["basis"],
                    "required_capabilities": args["capabilities"],
                    "priority": 10,
                },
                "work_key": "investigate:initial",
            },
        },
        {
            "op": "record_review",
            "args": {
                "review": {
                    "concern_ref": args["concern_ref"],
                    "input_refs": args["basis"],
                    "decision": "goals",
                    "goal_refs": [{"$result": "goal", "path": ["ref"]}],
                    "rationale": args["rationale"],
                    "supersedes_review_ids": [],
                }
            },
        },
    ],
    request_id=args["request_id"],
)
result
