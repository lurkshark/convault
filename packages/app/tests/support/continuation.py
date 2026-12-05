"""Recover from interrupted invocations through the public JSON CLI."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from sentry import SOURCE, VaultCli


def receipt(envelope, status, op, key, *, replayed=False):
    assert envelope["commit_status"] == status, envelope
    assert envelope["receipts"] == [{"operation": op, "request_id": key,
                                     "committed": True, "replayed": replayed}], envelope


def partial(v):
    capture = """import context
context.add_observation(title='Trace', body='Retry failed', source=args['source'], request_id=args['key'])
print('trace committed')
"""
    cases = [
        ("second-call", "context.read_item('missing')", "NOT_FOUND", "failed"),
        ("conversion", "{1: 'non-string key'}", "RESULT_NOT_SERIALIZABLE", "failed"),
        ("timeout", "while True:\n    pass", "LIMIT_EXCEEDED", "timed_out"),
    ]
    for key, program, code, execution_status in cases:
        out = v.execute(capture + program, {"source": dict(SOURCE, object_id=key), "key": key},
                        expected_error=code, error_envelope=True)
        receipt(out, "partial", "add_observation", key)
        assert out["execution_status"] == execution_status and out["stdout"] == "trace committed\n"
        saved = v.call("get_receipt", key, mode="read")
        assert saved["result"]["item"]["id"] in v.list_ids("observation")
    # A failure before session creation must still provide the control envelope.
    invalid = subprocess.run([v.binary, "exec"], text=True, capture_output=True, timeout=10)
    envelope = json.loads(invalid.stdout)
    assert invalid.returncode == 2 and envelope["commit_status"] == "none" and envelope["receipts"] == []
    read = v.execute("import context\ncontext.changes()", {}, mode="read")
    assert read["commit_status"] == "none" and read["receipts"] == []


def worker(v):
    event = v.call("ingest_trigger", fields=dict(source=SOURCE, episode_key="checkout", title="Retry",
                   body="Checkout failed", request_id="event"))
    goal = v.call("ensure_goal", fields=dict(title="Check retry", dedupe_key="retry",
                  outcome="Verify fix", acceptance_criteria=["Check output and external issue"],
                  trigger_ids=[event["trigger"]["id"]], request_id="goal"))["item"]
    def claim(key):
        task = v.call("ensure_task", fields=dict(goal_id=goal["id"], dedupe_key=key, title=key,
                      action="Run regression", expected_result="Output", request_id=key))["item"]
        c = v.call("claim_next_task", fields={"request_id": "claim-" + key})
        assert c["task"]["id"] == task["id"]
        return task["id"], c["claim"]["token"]

    first, old_token = claim("initial")
    complete = "import context\ncontext.complete_task(args['task'], args['token'], result=args['result'], request_id='complete')"
    args = {"task": first, "token": old_token, "result": {"summary": "Reproduced the retry"}}
    v.execute(complete, args, discard=True)
    saved = v.call("get_receipt", "complete", mode="read")
    replay = v.execute(complete, args)
    receipt(replay, "committed", "complete_task", "complete", replayed=True)
    assert saved["result"] == replay["result"] and replay["result"]["task"]["state"] == "done"
    v.execute(complete, dict(args, result={"summary": "Changed"}), expected_error="IDEMPOTENCY_CONFLICT")

    task, token = claim("regression")
    envelope = json.loads(Path("../../handoff/examples/complete_with_evidence.json").read_text())
    finish = envelope["commands"][1]["args"]
    finish.update(task_id=task, claim_token=old_token)
    batch = "import context\ncontext.apply_batch(**args)"
    def snapshot():
        return v.list_ids("observation"), v.call("changes"), v.read(task), v.call("read_live_claim", task)
    before = snapshot()
    failed = v.execute(batch, envelope, expected_error="CLAIM_REPLACED", error_envelope=True)
    assert failed["commit_status"] == "none" and failed["receipts"] == []
    assert snapshot() == before and v.call("get_receipt", envelope["request_id"]) is None
    finish["claim_token"] = token
    success = v.execute(batch, envelope)
    receipt(success, "committed", "apply_batch", envelope["request_id"])
    evidence = success["result"]["aliases"]["evidence"]["item"]["id"]
    assert v.list_ids("observation") == before[0] | {evidence}
    assert v.read(task)["state"] == "done" and v.read(goal["id"])["state"] == "active"
    evaluation = "Regression passed. The external issue remains open."
    v.call("finish_goal", goal["id"], fields=dict(expected_revision=goal["revision"], state="abandoned",
           evaluation=evaluation, observation_ids=[evidence], request_id="evaluate"))
    assert v.read(goal["id"])["payload"]["resolution"]["evaluation"] == evaluation
    assert v.read(event["trigger"]["id"])["state"] == "open"


def planner(v):
    def capture(key):
        return dict(title=key, body="Recorded", source=dict(SOURCE, object_id=key))
    cmds = [dict(op="ensure_goal", args=dict(title="Review", outcome="Triage", dedupe_key="triage",
                                             acceptance_criteria=["explain"]))]
    cmds.extend(dict(op="add_observation", args=capture(k)) for k in ["one", "two"])
    out = v.execute("import context\ncontext.apply_batch(args['commands'], request_id='window')",
                    {"commands": cmds})
    receipt(out, "committed", "apply_batch", "window")
    opts = dict(kinds=["observation"], limit=1)
    first = v.call("changes", fields=opts)
    assert first["changes"] == [] and first["has_more"]
    assert v.call("get_consumer_checkpoint", "planner") is None
    later = v.call("add_observation", fields=dict(capture("later"), request_id="later"))["item"]
    # Couple a planning effect to the first scanned position and lose the reply.
    consume = [dict(op="ensure_goal", args=dict(title="Inspect", outcome="Investigate",
                    dedupe_key="inspect", acceptance_criteria=["explain"])),
               dict(op="checkpoint_consumer", args=dict(consumer_id="planner", expected_cursor=None,
                                                       cursor=first["next_cursor"]))]
    v.execute("import context\ncontext.apply_batch(args['commands'], request_id='consume')",
              {"commands": consume}, discard=True)
    cursor = v.call("get_consumer_checkpoint", "planner")
    assert cursor == first["next_cursor"] and len(v.list_ids("goal")) == 2
    items = []
    while cursor != first["through"]:
        page = v.call("changes", fields=dict(opts, after=cursor, through=first["through"]))
        items.extend(v.read(change["item_id"], change["revision"]) for change in page["changes"])
        cursor = page["next_cursor"]
    assert [i["title"] for i in items] == ["one", "two"] and items[0]["created_at"] == items[1]["created_at"]
    assert v.call("get_consumer_checkpoint", "planner") == first["next_cursor"]
    v.call("checkpoint_consumer", "planner", fields=dict(expected_cursor=first["next_cursor"],
           cursor=cursor, request_id="ack"))
    next_window = v.call("changes", fields=dict(opts, after=v.call("get_consumer_checkpoint", "planner")))
    assert [c["item_id"] for c in next_window["changes"]] == [later["id"]]
    before = v.call("changes")["through"]
    assert v.call("changes", fields={"after": before})["next_cursor"] == before


if __name__ == "__main__":
    binary, name = sys.argv[1:]
    with tempfile.TemporaryDirectory() as directory:
        {"partial": partial, "worker": worker, "planner": planner}[name](VaultCli(binary, directory))
