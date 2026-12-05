"""Proposed read-mode saved procedure. No domain mutations.

args: {goal_id: optional str, cursor: optional str}; one bounded page.
"""
import context

page = context.list_items(
    kind="task", state="blocked", goal_id=args.get("goal_id"),
    cursor=args.get("cursor"), limit=50
)
result = {
    "items": [{"id": item["id"], "title": item["title"], "summary": item["summary"]}
              for item in page["items"]],
    "next_cursor": page["next_cursor"],
    "has_more": page["has_more"],
}
result
