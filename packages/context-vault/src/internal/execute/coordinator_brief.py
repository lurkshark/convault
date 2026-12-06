import ctx
from typing import Any


def ref(item: dict[str, Any]) -> dict[str, Any]:
    return {"vault_id": item["vault_id"], "id": item["id"], "revision": item["revision"]}


def error_section(reply: dict[str, Any], cursor: Any) -> dict[str, Any]:
    return {
        "checked_at": None, "items": [], "next_cursor": cursor,
        "truncated": True, "unexamined": True, "error": reply["error"],
    }


def page_section(page: dict[str, Any], items: list[Any], detail_omitted: bool) -> dict[str, Any]:
    return {
        "checked_at": page["checked_at"], "items": items,
        "next_cursor": page["next_cursor"], "truncated": page["truncated"],
        "unexamined": page["truncated"], "detail_omitted": detail_omitted,
    }


def source_section(started_at: str) -> dict[str, Any]:
    streams = args.get("streams", [])
    offset = args.get("source_offset", 0)
    end = min(offset + args.get("source_limit", 2), len(streams))
    items: list[Any] = []
    incomplete = end < len(streams)
    checked_at = started_at
    for scope in streams[offset:end]:
        reply = ctx.get_source_progress(
            scope["source_id"], stream=scope["stream"], purpose=scope.get("purpose", "routine"),
            parameters=scope["parameters"], include_scans=True,
        )
        if reply["ok"]:
            checked_at = reply["value"]["checked_at"]
            items.append(reply["value"])
        else:
            incomplete = True
            items.append({"scope": scope, "checked_at": None, "error": reply["error"]})
    return {
        "checked_at": checked_at, "items": items, "next_offset": end if end < len(streams) else None,
        "selected_scope_count": len(streams), "source_offset": offset,
        "truncated": end < len(streams), "unexamined": incomplete,
    }


def goal_details(item: dict[str, Any]) -> dict[str, Any]:
    reference = ref(item)
    reply = ctx.get_context(reference["id"], max_bytes=65536)
    if not reply["ok"]:
        return {
            "listed_ref": reference, "ref": reference, "state": item["state"], "checked_at": None,
            "title": item["title"], "task_totals": None, "tasks": [], "planning_signals": [], "error": reply["error"],
        }
    pack = reply["value"]
    totals = pack["task_totals"]
    signals = []
    if totals["unfinished"] == 0:
        signals.append("no_unfinished_tasks")
    elif totals["unfinished"] == totals["blocked"]:
        signals.append("all_unfinished_tasks_blocked")
    return {
        "listed_ref": reference, "ref": pack["subject_ref"], "state": pack["items"][0]["state"],
        "title": pack["items"][0]["title"],
        "snapshot_seq": pack["snapshot_seq"], "checked_at": pack["checked_at"],
        "task_totals": totals, "tasks": pack["tasks"], "omissions": pack["omissions"],
        "planning_signals": signals,
    }


def work_for_goal(goal: dict[str, Any], profiles: list[Any]) -> dict[str, Any]:
    reference = goal["ref"]
    peeks: list[Any] = []
    incomplete = False
    for profile in profiles:
        reply = ctx.peek_next_task(
            goal_id=reference["id"], capabilities=profile["capabilities"], summary=True,
        )
        if reply["ok"]:
            peek = reply["value"]
            peek["profile"] = profile["name"]
            peeks.append(peek)
        else:
            incomplete = True
            peeks.append({"profile": profile["name"], "checked_at": None, "error": reply["error"]})

    waiting: list[Any] = []
    capability_gaps: list[Any] = []
    for task in goal["tasks"]:
        if task["state"] in ["ready", "claimed", "blocked"]:
            if (task["state"] == "blocked" or task["time_delayed"] or task["unmet_dependencies"] > 0
                    or task["recovery_required"] or (task["claim"] is not None
                                                    and task["claim"]["status"] == "current")):
                waiting.append(task["task_ref"])
            for profile in profiles:
                missing = [capability for capability in task["required_capabilities"]
                           if capability not in profile["capabilities"]]
                if missing:
                    capability_gaps.append({
                        "task_ref": task["task_ref"], "profile": profile["name"], "missing": missing,
                    })
    return {
        "goal_ref": reference, "context_checked_at": goal["checked_at"],
        "peeks": peeks, "waiting": waiting, "capability_gaps": capability_gaps,
        "detail_omitted": incomplete or "error" in goal or len(goal.get("omissions", [])) > 0,
    }


def goal_sections() -> dict[str, Any]:
    cursor = args.get("goal_cursor")
    reply = ctx.list_items(
        filters={"kind": "goal", "state": "active"}, limit=args.get("goal_limit", 2),
        cursor=cursor, with_check_time=True,
    )
    profiles = args.get("profiles", [])
    offset = args.get("profile_offset", 0)
    end = min(offset + args.get("profile_limit", 3), len(profiles))
    selected = profiles[offset:end]
    work: dict[str, Any] = {
        "checked_at": None, "profiles": selected, "items": [],
        "next_profile_offset": end if end < len(profiles) else None,
        "profile_count": len(profiles), "profile_offset": offset,
        "truncated": True, "unexamined": True, "next_goal_cursor": cursor,
    }
    if not reply["ok"]:
        return {"goals": error_section(reply, cursor), "work": work}
    page = reply["value"]
    goals = [goal_details(item) for item in page["items"]]
    items = [work_for_goal(goal, selected) for goal in goals]
    detail_omitted = any(["error" in goal or len(goal.get("omissions", [])) > 0 for goal in goals])
    work["items"] = items
    work["next_goal_cursor"] = page["next_cursor"]
    work["checked_at"] = page["checked_at"]
    work["truncated"] = page["truncated"] or end < len(profiles)
    work["unexamined"] = work["truncated"]
    work["detail_omitted"] = any([item["detail_omitted"] for item in items])
    return {"goals": page_section(page, goals, detail_omitted), "work": work}


def concern_section() -> dict[str, Any]:
    cursor = args.get("concern_cursor")
    reply = ctx.list_items(
        filters={"kind": "concern", "state": "active"}, limit=args.get("concern_limit", 2),
        cursor=cursor, with_check_time=True,
    )
    if not reply["ok"]:
        return error_section(reply, cursor)
    page = reply["value"]
    items: list[Any] = []
    detail_omitted = False
    for item in page["items"]:
        listed_ref = ref(item)
        context = ctx.get_context(listed_ref["id"], max_bytes=65536)
        if context["ok"]:
            pack = context["value"]
            items.append({
                "listed_ref": listed_ref, "ref": pack["subject_ref"], "state": pack["items"][0]["state"],
                "title": pack["items"][0]["title"], "summary": pack["items"][0].get("summary"),
                "snapshot_seq": pack["snapshot_seq"],
                "linked_goals": [{"ref": ref(link), "state": link["state"]}
                                 for link in pack["items"] if link["kind"] == "goal"],
                "omissions": pack["omissions"],
            })
            detail_omitted = detail_omitted or len(pack["omissions"]) > 0
        else:
            detail_omitted = True
            items.append({
                "listed_ref": listed_ref, "ref": listed_ref, "state": item["state"],
                "title": item["title"], "checked_at": None, "error": context["error"],
            })
    return page_section(page, items, detail_omitted)


def due_review_section() -> dict[str, Any]:
    cursor = args.get("due_cursor")
    cutoff = args["due_before"]
    reply = ctx.list_reviews(
        due_before=cutoff, limit=args.get("due_limit", 2), cursor=cursor, with_check_time=True,
    )
    if not reply["ok"]:
        return error_section(reply, cursor)
    page = reply["value"]
    section = page_section(page, page["items"], False)
    section["due_before"] = cutoff
    return section


guidance = ctx.read_guidance(with_check_time=True)
if not guidance["ok"]:
    result: dict[str, Any] = guidance
else:
    sections = ["sources", "goals", "concerns", "due_reviews"]
    selected = args.get("sections", sections)
    omitted = [section for section in sections if section not in selected]
    if "goals" in omitted:
        omitted.append("work")
    result = {
        "ok": True, "guidance": guidance["value"], "consistency": "independent_reads",
        "omitted_sections": omitted,
    }
    if "sources" in selected:
        result["sources"] = source_section(guidance["value"]["checked_at"])
    if "goals" in selected:
        result.update(goal_sections())
    if "concerns" in selected:
        result["concerns"] = concern_section()
    if "due_reviews" in selected:
        result["due_reviews"] = due_review_section()
result
