"""Run M3 acceptance scenarios against the built cv CLI and a real Monty worker.

Run from the workspace root with MONTY_BINARY set to the absolute worker path.
Each operation runs in a fresh process. All provider content is synthetic.
"""
import json
import os
import sqlite3
import subprocess
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

CV = Path("target/debug/cv").resolve()
EXAMPLES = Path("handoff/examples")
RECORDS = {r["id"]: r for r in json.loads((EXAMPLES / "records.json").read_text())}
NOW = "2026-12-05T18:00:00Z"
DUE = "2026-12-05T19:00:00Z"


class Vault:
    def __init__(self, path):
        self.path = path
        self.now = NOW
        info = subprocess.check_output([CV, "init", "--vault", path], text=True)
        self.info = json.loads(info)

    def row_counts(self):
        tables = ("current_items", "item_history", "vault_events", "mutation_receipts")
        uri = (self.path / "vault.sqlite3").as_uri() + "?mode=rw"
        with closing(sqlite3.connect(uri, uri=True)) as db:
            db.execute("PRAGMA query_only = ON")
            db.execute("BEGIN")
            return {table: db.execute(f"SELECT count(*) FROM {table}").fetchone()[0]
                    for table in tables}

    def run(self, args, source=None, *, builtin=None, actor="planner", grants="read,work",
            expect_status="completed", worker=None):
        with TemporaryDirectory() as tmp:
            data = Path(tmp) / "args.json"
            data.write_text(json.dumps(args), encoding="utf-8")
            if builtin:
                program = ["run", builtin]
            else:
                guest = Path(tmp) / "guest.py"
                guest.write_text("import ctx\n" + source, encoding="utf-8")
                program = ["exec", "--file", guest]
            proc = subprocess.run(
                [CV, *program, "--args", data, "--vault", self.path, "--actor", actor,
                 "--allow", grants], capture_output=True, text=True, timeout=30,
                env={**os.environ, "CV_TEST_NOW": self.now,
                     "MONTY_BINARY": str(worker or os.environ["MONTY_BINARY"])},
            )
        report = json.loads(proc.stdout)
        assert (report["status"], proc.returncode == 0) == (expect_status, expect_status == "completed"), (
            source or builtin, report.get("error"), proc.stderr)
        return report

    def execute_call(self, op, params, **opts):
        # Argument names come from the scenario code. All values cross the CLI as JSON.
        bindings = ", ".join(f"{key}=args[{key!r}]" for key in params)
        return self.run(params, f"ctx.{op}({bindings})", **opts)

    def reply(self, op, params, **opts):
        return self.execute_call(op, params, **opts)["value"]

    def call(self, op, params, **opts):
        reply = self.reply(op, params, **opts)
        assert reply["ok"], (op, reply["error"])
        return reply["value"]

    def create(self, kind, title, body, fields, key, **extra):
        args = dict(kind=kind, title=title, body=body, fields=fields, request_id=key, **extra)
        grant = "policy" if kind in {"source", "concern"} else "work"
        return self.call("create_item", args, grants=grant)["ref"]

    def item(self, ref):
        return self.call("get_item", dict(item_id=ref["id"], revision=ref["revision"]))["item"]

    def page(self, consumer="audit", filters=None, **bounds):
        return self.call("changes", dict(subscription=consumer, filters=filters or {}, **bounds))

    def batch(self, operations, request_id, **opts):
        return self.reply("apply_batch", dict(operations=operations, request_id=request_id), **opts)


def race(vault, op, actors, params):
    """Release both Monty callback frames together, using the M2 race fixture."""
    gate = Path("packages/context-vault/tests/support/gate_first_worker_reply.py").resolve()
    with TemporaryDirectory(prefix="m3-race-") as directory, ThreadPoolExecutor(2) as pool:
        root = Path(directory)
        workers = []
        for actor in actors:
            worker = root / actor
            worker.with_suffix(".py").symlink_to(gate)
            worker.with_suffix(".real").symlink_to(os.environ["MONTY_BINARY"])
            os.mkfifo(worker.with_suffix(".pipe"))
            worker.write_text("""#!/bin/sh
if [ "$1" = --version ]; then exec "$0.real" "$@"; fi
python3 "$0.py" "$0" "race-callback" "${0%/*}/release" < "$0.pipe" &
exec "$0.real" "$@" > "$0.pipe"
""")
            worker.chmod(0o700)
            workers.append(worker)
        futures = []
        for actor, worker in zip(actors, workers):
            request = dict(params, request_id=f"{params['request_id']}-{actor}")
            futures.append(pool.submit(vault.execute_call, op, request, actor=actor, worker=worker))
        deadline = time.monotonic() + 5
        try:
            while not all(worker.with_suffix(".output").exists() for worker in workers):
                assert time.monotonic() < deadline, "Contenders failed to reach the callback barrier"
                time.sleep(0.005)
        finally:
            (root / "release").touch()
        return [future.result() for future in futures]


def source(vault, name):
    return vault.create("source", name, "Retrieve updated synthetic records.",
                    {"scope": {"stream": name}, "capability_hints": []}, name)


def concern(vault, source_ref, title):
    return vault.create("concern", title, title, {"source_ids": [source_ref["id"]], "scope": {}}, title)


def configure(vault, source_key, concern_key):
    source_record = RECORDS[source_key]
    source_ref = vault.create("source", source_record["title"], source_record["body"],
                   source_record["fields"], source_key)
    standing = RECORDS[concern_key]
    fields = dict(standing["fields"], source_ids=[source_ref["id"]])
    concern_ref = vault.create("concern", standing["title"], standing["body"], fields, concern_key)
    return source_ref, concern_ref


def review(concern_ref, inputs, decision, why, goals=(), **extra):
    return dict(concern_ref=concern_ref, input_refs=inputs, decision=decision, rationale=why,
                goal_refs=list(goals), supersedes_review_ids=[], **extra)


def command(op, args, alias=None):
    cmd = {"op": op, "args": args}
    if alias:
        cmd["as"] = alias
    return cmd


def marker(alias, *path):
    return {"$result": alias, "path": list(path)}


def goal_args(concern_ref, basis, work_key, body):
    return dict(kind="goal", title=body, body=body, fields={"basis": basis, "concern_refs": [concern_ref]},
                work_key=work_key)


def task_args(goal_id, basis, work_key, body, dependencies=()):
    return dict(kind="task", title=body, body=body, work_key=work_key,
                fields=dict(goal_id=goal_id, basis=basis, dependencies=list(dependencies),
                            priority=1, required_capabilities=[]))


def complete_args(claim, result, note):
    return dict(task_id=claim["task_ref"]["id"], token=claim["token"],
                attempt_id=claim["attempt_id"], expected_revision=claim["task_ref"]["revision"],
                result_refs=[result], result_note=note)


def finish(vault, goal, refs, note):
    guidance = vault.call("read_guidance", {})
    done = vault.call("finish_goal", dict(goal_id=goal["id"], expected_revision=goal["revision"],
                  expected_guidance_revision=guidance["revision"], result_refs=refs,
                  completion_note=note, request_id="evaluate"))
    assert done["item"]["state"] == "done" and done["item"]["fields"]["evaluated_ref"] == goal
    return done["ref"]


def sentry(vault):
    source_ref, concern_ref = configure(vault, "src_sentry", "con_errors")
    issue = RECORDS["obs_error"]
    origin = issue["fields"]["origin"]
    capture = dict(kind="observation", title=issue["title"], body=issue["body"],
                   fields=dict(source_ref=source_ref, origin=origin), request_id="capture-web-42")
    poller = vault.call("create_item", capture)
    scope = dict(stream="production-unresolved", purpose="routine",
                 parameters={"environment": "production"})
    progress_args = dict(source_id=source_ref["id"], **scope)
    before = vault.call("get_source_progress", progress_args)
    replay = vault.reply("create_item", capture)
    assert replay["receipt"]["replayed"] and replay["value"] == poller
    issue_ref = poller["ref"]
    report = json.loads((EXAMPLES / "intake_report.json").read_text())
    report.update(source_ref=source_ref, observation_refs=[issue_ref], **scope)
    scan_args = dict(report=report, request_id="page-eight")
    scan = vault.call("record_scan", scan_args)
    assert vault.reply("record_scan", scan_args)["receipt"]["replayed"]
    advanced = vault.call("get_source_progress", progress_args)
    assert before["progress_revision"] == 0 and before["cursor"] is None
    assert advanced["progress_revision"] == 1 and advanced["cursor"] == "example-cursor-8"

    excerpt = RECORDS["obs_code"]
    code = vault.create("observation", excerpt["title"], excerpt["body"],
                    {"origin": excerpt["fields"]["origin"]}, "code")
    basis = [issue_ref, code]
    diagnosis = vault.create("assessment", "Guest checkout hypothesis",
                         "The missing customer check explains the TypeError. Other callers remain untested.",
                         {"basis": basis}, "diagnosis")
    assert {r["id"] for r in vault.item(diagnosis)["fields"]["basis"]} == {r["id"] for r in basis}
    alternative = vault.create("assessment", "Rollout timing hypothesis",
                           "The deployment timing might explain the change in failure counts.",
                           {"basis": [issue_ref]}, "rollout")
    assert all(vault.item(ref)["state"] == "active" for ref in (diagnosis, alternative))
    basis.append(diagnosis)
    consumer = "incident-planner"
    filters = {"source_id": source_ref["id"], "kind": "observation"}
    page = vault.page(consumer, filters)
    assert any(e["subject_type"] == "source_observation" for e in page["items"])
    checkpoint = dict(consumer=consumer, expected_version=0, filters=filters,
                      processor_version="v1", cursor=page["checkpoint_cursor"])
    goal = goal_args(concern_ref, basis, "web-42:checkout:occurrence-1", "Prepare a synthetic checkout draft PR")
    workers = ["planner-a", "planner-b"]
    planner_runs = race(vault, "create_item", workers, dict(goal, request_id="race-callback-plan"))
    assert all(run["value"]["ok"] for run in planner_runs)
    creations = [run["value"]["value"] for run in planner_runs]
    goal_ref = creations[0]["ref"]
    assert creations[1]["ref"] == goal_ref and sorted(c["created"] for c in creations) == [False, True]
    plan = [
        command("create_item", goal, "incident"),
        command("create_item", task_args(marker("incident", "item", "id"), basis,
                                         "diagnose", "Reproduce the guest checkout failure"), "diagnose"),
        command("create_item", task_args(marker("incident", "item", "id"), basis, "draft",
                                         "Prepare the draft PR", [marker("diagnose", "item", "id")])),
        command("record_review", {"review": review(concern_ref, basis, "goals", "One incident spans both inputs.",
                                                   [marker("incident", "ref")])}),
        command("put_checkpoint", checkpoint),
    ]
    subscription = {k: checkpoint[k] for k in ("consumer", "filters", "processor_version")}
    stale_plan = plan[:-1] + [command("put_checkpoint", dict(checkpoint, expected_version=1))]
    rejected = vault.batch(stale_plan, "plan-and-ack")
    assert not rejected["ok"] and rejected["error"]["code"] == "CHECKPOINT_CONFLICT", rejected
    assert vault.call("list_items", {"filters": {"goal_id": goal_ref["id"]}})["items"] == []
    assert vault.call("list_reviews", {"concern_id": concern_ref["id"]})["items"] == []
    assert vault.call("get_checkpoint", subscription)["cursor"] is None
    assert vault.reply("get_receipt", {"request_id": "plan-and-ack"})["error"]["code"] == "NOT_FOUND"
    planned = vault.batch(plan, "plan-and-ack")
    assert planned["ok"], planned
    assert vault.batch(plan, "plan-and-ack")["receipt"]["replayed"]
    replacement = vault.call("set_state", dict(item_id=alternative["id"], expected_revision=1,
                         state="superseded", replacement_ref=diagnosis, request_id="replace-rollout"))
    assert replacement["item"]["fields"]["superseded_by"] == diagnosis
    assert vault.item(alternative)["state"] == "active"
    assert vault.call("get_item", {"item_id": diagnosis["id"]})["ref"] == diagnosis
    assert vault.call("get_checkpoint", subscription)["cursor"] == checkpoint["cursor"]

    claim_params = dict(capabilities=[], request_id="race-callback-first-poll", goal_id=goal_ref["id"])
    actors = ["worker-a", "worker-b"]
    worker_runs = race(vault, "claim_next_task", actors, claim_params)
    polls = [run["value"] for run in worker_runs]
    assert all(p["ok"] for p in polls) and sum(p["value"] is not None for p in polls) == 1
    owner, = [a for a, p in zip(actors, polls) if p["value"]]
    first = polls[actors.index(owner)]["value"]
    assert first["task"]["work_key"] == "diagnose"
    vault.call("complete_task", dict(complete_args(first, code, "Reproduced in the fixture."),
                                request_id="finish-investigation"), actor=owner)
    implementer = vault.call("claim_next_task", dict(capabilities=[], goal_id=goal_ref["id"],
                         request_id="implementation"), actor="draft-worker")
    assert implementer["task"]["work_key"] == "draft"
    artifact = dict(kind="observation", title="Synthetic draft PR receipt",
                    body="Draft fixture://web/PR-42 contains the checkout guard and a regression test.",
                    fields={"capture_key": "web/pr/42"})
    fixture = json.loads((EXAMPLES / "complete_with_evidence.json").read_text())
    settlement = fixture["operations"]
    settlement[0]["args"].update(artifact)
    # Keep the fixture's typed result marker. Bind the live claim in place of its sample token.
    result = settlement[1]["args"]["result_refs"][0]
    settlement[1]["args"].update(complete_args(implementer, result, "Verified synthetic draft."))
    before_failure = vault.page()["high_water"]
    rows_before_failure = vault.row_counts()
    bad = [settlement[0], command("complete_task", dict(settlement[1]["args"], expected_revision=1))]
    failure = vault.batch(bad, "deliver", actor="draft-worker")
    assert not failure["ok"] and failure["error"]["code"] == "REVISION_CONFLICT", failure
    assert failure["error"]["details"]["current_ref"] == implementer["task_ref"]
    assert vault.page()["high_water"] == before_failure
    assert vault.row_counts() == rows_before_failure
    status = vault.call("get_claim_status", {"task_id": implementer["task_ref"]["id"],
                    "attempt_id": implementer["attempt_id"]}, actor="draft-worker")
    assert status["status"] == "current" and status["owned_by_caller"]
    assert not any(i["title"] == artifact["title"] for i in
                   vault.call("list_items", {"filters": {"kind": "observation"}})["items"])
    assert vault.reply("get_receipt", {"request_id": "deliver"}, actor="draft-worker")["error"]["code"] == "NOT_FOUND"
    success = vault.batch(settlement, "deliver", actor="draft-worker")
    assert success["ok"], success
    replay = vault.batch(settlement, "deliver", actor="draft-worker")
    assert replay["receipt"]["replayed"] and replay["value"] == success["value"]
    for actor, poll in zip(actors, polls):
        request = dict(claim_params, request_id=f"{claim_params['request_id']}-{actor}")
        historical = vault.reply("claim_next_task", request, actor=actor)
        assert historical["receipt"]["replayed"] and historical["value"] == poll["value"]
    draft, = [e for e in vault.call("list_items", {"filters": {"kind": "observation"}})["items"]
              if e["title"] == artifact["title"]]
    draft_ref = {k: draft[k] for k in ("id", "vault_id", "revision")}
    terminal = finish(vault, goal_ref, [draft_ref, diagnosis], "Verified the fixture draft and diagnostic evidence.")
    updated = vault.call("create_item", dict(capture, request_id="provider-v8", body="WEB-42 count now 15.",
                     fields=dict(source_ref=source_ref, origin=dict(origin, provider_version="version-8"))))["ref"]
    assert updated != issue_ref and vault.item(issue_ref)["body"] == issue["body"]
    assert vault.item(diagnosis)["fields"]["basis"].count(issue_ref) == 1
    withdrawn = vault.call("set_state", dict(item_id=diagnosis["id"], expected_revision=1,
                       state="retracted", note="The later capture reopens the diagnosis.",
                       request_id="retract"))
    assert withdrawn["item"]["state"] == "retracted" and vault.item(diagnosis)["state"] == "active"
    assert vault.call("get_item", {"item_id": goal_ref["id"]})["ref"] == terminal
    again = vault.call("create_item", dict(goal, request_id="plan-after-update"))
    assert not again["created"] and again["ref"] == terminal
    tasks = vault.call("list_items", {"filters": {"goal_id": goal_ref["id"]}})["items"]
    assert len(tasks) == 2
    return dict(
        vault=vault.info, scan=scan["scan_id"], provider_cursor=report["progress"]["cursor_after"],
        before=before, after=advanced, issue=issue_ref, updated=updated, diagnosis=diagnosis,
        superseded=replacement["ref"], retracted=withdrawn["ref"],
        planner_created=[creation["created"] for creation in creations],
        planner_executions=[run["execution_id"] for run in planner_runs],
        worker_executions=[run["execution_id"] for run in worker_runs], winner=owner,
        rollback_code=failure["error"]["code"], rejected_plan=rejected["error"]["code"],
        rollback_watermark=before_failure, unchanged_rows=rows_before_failure,
        completion_receipt=success["receipt"], draft=draft_ref, goal=terminal, task_count=len(tasks),
    )


def support(vault):
    source_ref, respond = configure(vault, "src_support", "con_support")
    docs = concern(vault, source_ref, "Identify recurring documentation problems")
    guidance = vault.call("revise_guidance", dict(body="Prepare a draft for staff review. Posting requires staff.",
                      expected_revision=1, request_id="draft-only"), grants="policy")
    inputs = []
    for key, body in [("01", "Where can I find my exported data?"),
                      ("02", "Follow-up: the export status shows Ready.")]:
        inputs.append(vault.create("observation", f"Support D-12 message {key}", body, dict(
            source_ref=source_ref, origin=dict(service="slack", namespace="example/support", object_type="message",
                                        external_id=f"D-12/{key}", provider_version="1")), "ingest-" + key))
    no_action = vault.call("record_review", dict(review=review(docs, inputs, "no_action",
                       "This thread contains one request. No recurring documentation problem yet."),
                       request_id="docs-reviewed"))
    reminder = vault.call("record_review", dict(review=review(respond, inputs, "defer",
                      "Wait for the scheduled support review.", review_after=DUE), request_id="defer"))
    baseline = vault.page()["high_water"]

    def due():
        page = vault.call("list_reviews", dict(concern_id=respond["id"], due_before=vault.now))
        return [r["review_id"] for r in page["items"]]

    before_due = due()
    vault.now = DUE
    at_due = due()
    assert before_due == [] and at_due == [reminder["review_id"]]
    assert vault.page()["high_water"] == baseline
    inbox_args = dict(consumer="support", filters={"kind": "observation", "source_id": source_ref["id"]},
                      processor_version="responses-1", concern_id=respond["id"])
    inbox = vault.run(inbox_args, builtin="planner.inbox", grants="read")
    assert inbox["receipts"] == []
    assert inbox["value"]["checkpoint"]["value"]["cursor"] is None
    for key in ["changes", "context", "prior_reviews"]:
        assert inbox["value"][key]["ok"], inbox["value"][key]
    assert inbox["value"]["context"]["value"]["guidance"]["body"] == guidance["body"]
    assert vault.page()["high_water"] == baseline
    goal_ref = vault.call("create_item", dict(goal_args(respond, inputs, "thread-D12:propose-response",
                    "Deliver a response draft for staff review"), request_id="support-goal"))["ref"]
    plan_review = review(respond, inputs, "goals", "Both messages inform the proposed response.", [goal_ref])
    vault.call("record_review", dict(review=plan_review, request_id="plan-response"))
    assert due() == [reminder["review_id"]]
    plan_review["supersedes_review_ids"] = [reminder["review_id"]]
    replacement = vault.call("record_review", dict(review=plan_review, request_id="resolve-reminder"))
    after_supersession = due()
    assert after_supersession == []
    for ref in inputs:
        prior = vault.call("list_reviews", dict(concern_id=docs["id"], input_id=ref["id"]))["items"]
        assert [r["review_id"] for r in prior] == [no_action["review_id"]]
        scoped = vault.call("list_reviews", dict(concern_id=respond["id"], input_id=ref["id"]))["items"]
        assert {r["review_id"] for r in scoped} >= {reminder["review_id"], replacement["review_id"]}
    task_ref = vault.call("create_item", dict(task_args(goal_ref["id"], inputs, "draft", "Write the response draft"),
                                  request_id="draft-task"))["ref"]
    claim = vault.call("claim_next_task", dict(capabilities=[], request_id="claim", goal_id=goal_ref["id"]))
    assert claim["task_ref"]["id"] == task_ref["id"]
    body = "Your export is ready. Open Settings, choose Exports, then select Download."
    draft = vault.create("observation", "Proposed reply for D-12", body, {"capture_key": "D12/draft"}, "draft")
    vault.call("complete_task", dict(complete_args(claim, draft, "Response saved for staff review."),
                                 request_id="complete-draft"))
    terminal = finish(vault, goal_ref, [draft], "The draft answers the request using the follow-up status.")
    assert vault.item(draft)["body"] == body
    restarted = vault.run(inbox_args, builtin="planner.inbox", grants="read")
    assert restarted["receipts"] == []
    context = restarted["value"]
    assert context["checkpoint"]["value"] == inbox["value"]["checkpoint"]["value"]
    history = context["prior_reviews"]["value"]["items"]
    assert any(goal_ref in fact["review"]["goal_refs"] for fact in history)
    return dict(vault=vault.info, inputs=inputs, no_action=no_action["review_id"],
                deferred=reminder["review_id"], review_after=DUE, due_watermark=baseline,
                superseded_by=replacement["review_id"], due_before=before_due, due_at=at_due,
                due_after=after_supersession, response=draft,
                response_body=body, goal=terminal)


def recovery(vault):
    original = source(vault, "original")
    other = source(vault, "overlapping")
    shared = dict(kind="observation", title="One shared capture", body="Original evidence",
                  fields={"source_ref": original, "capture_key": "external-9"})
    evidence = vault.call("create_item", dict(shared, request_id="ingest"))["ref"]
    concern_ref = concern(vault, other, "Monitor overlapping acquisitions")
    params = dict(consumer="overlap", filters={"source_id": other["id"], "kind": "observation"},
                  processor_version="overlap-v1")
    subscription = (params["consumer"], params["filters"])
    initial = vault.page(*subscription, limit=1)
    assert initial["items"] == [] and not initial["complete"] and initial["scanned_through"] > 0
    invalid = vault.reply("put_checkpoint", dict(params, expected_version=0, cursor=initial["next_cursor"],
                                              request_id="continuation-is-not-an-ack"))
    assert not invalid["ok"]
    report = dict(source_ref=other, stream="overlap", purpose="investigation", parameters={},
                  outcome="complete", coverage="Confirmed the existing capture in the second query.",
                  observation_refs=[evidence])
    acquire = vault.reply("record_scan", dict(report=report, request_id="associate"))
    assert acquire["ok"], acquire["error"]
    repeat = vault.reply("record_scan", dict(report=report, request_id="associate-again"))
    assert repeat["ok"] and repeat["receipt"]["commit_seq"] is None
    page = initial
    scanned = [page["scanned_through"]]
    while not page["complete"]:
        page = vault.page(*subscription, cursor=page["next_cursor"], limit=1)
        assert page["high_water"] == initial["high_water"] and page["items"] == []
        assert page["scanned_through"] > scanned[-1]
        scanned.append(page["scanned_through"])
    assert vault.call("get_checkpoint", params)["cursor"] is None
    vault.call("put_checkpoint", dict(params, expected_version=0, cursor=page["checkpoint_cursor"],
                                  request_id="ack-empty-window"))
    saved = vault.call("get_checkpoint", params)
    assert saved["cursor"] == page["checkpoint_cursor"]
    inbox = vault.run(dict(params, concern_id=concern_ref["id"]), builtin="planner.inbox", grants="read")["value"]
    fresh = inbox["changes"]["value"]
    event, = fresh["items"]
    assert event["observation_ref"] == evidence and event["source_ref"] == other
    assert event["subject_type"] == "source_observation" and event["seq"] > initial["high_water"]
    assert vault.call("get_checkpoint", params) == saved
    vault.call("put_checkpoint", dict(params, expected_version=1, cursor=fresh["checkpoint_cursor"],
                                  request_id="ack-discovery"))
    exhausted = vault.page(*subscription, cursor=vault.call("get_checkpoint", params)["cursor"])
    assert exhausted["complete"] and exhausted["items"] == []
    # A Source ID read from a work-granted child retains its policy requirement.
    capture = command("create_item", dict(kind="observation", title="Another capture",
                      body="From the overlapping query.", fields={"source_ref": other}), "capture")
    edit = command("revise_item", dict(item_id=marker("capture", "item", "fields", "source_ref", "id"),
                   expected_revision=1, changes={"body": "Attempted policy edit"}))
    counts = vault.row_counts()
    denied = vault.batch([capture, edit], "work-only-policy", grants="work")
    assert not denied["ok"] and denied["error"]["code"] == "CAPABILITY_DENIED", denied
    assert vault.row_counts() == counts and vault.call("get_item", {"item_id": other["id"]})["ref"] == other
    # Ordinary callbacks commit separately. A second, invalid state change
    # cannot remove the receipt of the first, successful capture.
    ordinary = vault.run({}, """first = ctx.create_item(kind="observation", title="Independent capture",
        body="Preserve this even if a later operation fails.", fields={}, request_id="ordinary")
second = ctx.set_state(first["value"]["ref"]["id"], "archived", expected_revision=99,
                       request_id="stale-ordinary")
[first, second]""")
    first, second = ordinary["value"]
    assert first["ok"] and second["error"]["code"] == "REVISION_CONFLICT"
    assert [r["request_id"] for r in ordinary["receipts"]] == ["ordinary"]
    assert vault.call("get_receipt", {"request_id": "ordinary"})["value"] == first["value"]
    assert vault.item(first["value"]["ref"])["state"] == "active"
    paired = [command("create_item", dict(kind="observation", title=title, body="Fixture evidence.",
                                         fields={})) for title in ("First receipt", "Second receipt")]
    failed_guest = vault.run({"operations": paired}, """ctx.apply_batch(args["operations"], request_id="pair")
raise RuntimeError("stop after the confirmed batch")""", expect_status="failed")
    recovered = vault.call("get_receipt", {"request_id": "pair"})["receipt"]
    assert failed_guest["receipts"] == [recovered]
    assert recovered["seq_range"]["last"] == recovered["seq_range"]["first"] + 1
    return dict(
        vault=vault.info, fixed_high_water=initial["high_water"], empty_page_scans=scanned,
        refused_continuation=invalid["error"]["code"], fresh_high_water=fresh["high_water"],
        association=event, first_report_seq=acquire["receipt"]["commit_seq"],
        repeated_report_seq=repeat["receipt"]["commit_seq"], last_poll_count=len(exhausted["items"]),
        denied_policy=denied["error"]["code"], ordinary_receipt=ordinary["receipts"][0],
        confirmed_after_error=recovered,
    )


if __name__ == "__main__":
    for scenario in (sentry, support, recovery):
        with TemporaryDirectory(prefix="cv-m3-") as directory:
            outcome = scenario(Vault(Path(directory) / "vault"))
            print(json.dumps({"scenario": scenario.__name__, "result": outcome}), flush=True)
