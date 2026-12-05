"""Drive independent context-vault processes using only their public JSON CLI."""

import ast
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from threading import Barrier


class VaultCli:
    def __init__(self, binary, directory):
        self.binary = binary
        self.directory = directory
        subprocess.run([binary, "init", directory], check=True, timeout=30)

    def execute(self, program, args, *, actor="planner", mode="work",
                expected_error=None, discard=False, error_envelope=False):
        with tempfile.NamedTemporaryFile(mode="w", suffix=".json") as arguments:
            json.dump(args, arguments)
            arguments.flush()
            from_file = isinstance(program, Path)
            cmd = [self.binary, "--vault", self.directory, "--actor", actor,
                   "--mode", mode, "exec", "--file", program if from_file else "-",
                   "--args-file", arguments.name]
            result = subprocess.run(cmd, input=None if from_file else program, text=True,
                                    stdout=subprocess.DEVNULL if discard else subprocess.PIPE,
                                    stderr=subprocess.PIPE, timeout=30)
        if expected_error is None:
            assert result.returncode == 0, (result.stdout, result.stderr)
            return None if discard else json.loads(result.stdout)
        assert result.returncode != 0, result.stdout
        envelope = json.loads(result.stdout)
        error = envelope["error"]
        assert error["code"] == expected_error, error
        return envelope if error_envelope else error

    def call(self, name, *positional, fields=None, **invocation):
        expression = f"import context\ncontext.{name}(*args['positional'], **args['fields'])"
        output = self.execute(expression, {"positional": positional, "fields": fields or {}},
                              **invocation)
        return output if "expected_error" in invocation else output["result"]

    def read(self, item_id, revision=None):
        fields = {} if revision is None else {"revision": revision}
        return self.call("read_item", item_id, fields=fields, actor="reader", mode="read")

    def list_ids(self, kind):
        page = self.call("list_items", fields={"kind": kind}, actor="reader", mode="read")
        return {item["id"] for item in page["items"]}


SOURCE = {"service": "sentry", "namespace": "example/payments",
          "object_type": "issue", "object_id": "123"}
EPISODE = "checkout-issue-123:reopen-2"


def policy(vault, kind, instruction):
    return vault.call("create_policy_item", mode="policy",
                      fields={"kind": kind, "title": kind, "instruction": instruction,
                              "request_id": kind})["item"]


def race(action, actors):
    start = Barrier(len(actors))

    def run(actor):
        start.wait(timeout=20)
        return action(actor)

    with ThreadPoolExecutor(max_workers=len(actors)) as executor:
        return list(executor.map(run, actors))


def has_link(record, relation, target):
    return {"relation": relation, "target_id": target["id"],
            "target_revision": target["revision"]} in record["links"]


def planners(vault, other, guest):
    assert vault.list_ids("goal") == vault.list_ids("task") == set()
    concern = policy(vault, "concern", "Investigate checkout failures.")
    args = {"concern_id": concern["id"]}
    vault.execute(guest, args, discard=True)
    receipt = vault.call("get_receipt", EPISODE + ":goal", mode="read")
    planned = ast.literal_eval(vault.execute(guest, args)["stdout"].strip())
    assert receipt["operation"] == "ensure_goal"
    assert planned["goal_id"] == receipt["result"]["item"]["id"]
    assert vault.call("get_receipt", EPISODE + ":goal", mode="read") == receipt
    assert vault.list_ids("goal") == {planned["goal_id"]}
    assert vault.list_ids("task") == {planned["task_id"]}
    capture = vault.call("get_receipt", EPISODE + ":ingest", mode="read")["result"]
    original = capture["trigger"]
    evidence = capture["observation"]
    trigger_before = vault.read(original["id"])

    goal = {"dedupe_key": "second-investigation", "title": "Trace response handling",
            "outcome": "Identify the faulty path.", "acceptance_criteria": ["Cite the trace."],
            "trigger_ids": [original["id"]], "observation_ids": [evidence["id"]]}
    task = {"dedupe_key": "inspect", "title": "Inspect trace", "action": "Read the trace.",
            "expected_result": "An explanation."}
    ensure_both = """import context
g = context.ensure_goal(**args['goal'])
t = context.ensure_task(goal_id=g['item']['id'], **args['task'])
[g, t]"""

    def ensure(actor):
        return vault.execute(ensure_both, {"goal": dict(goal, request_id=actor + "-goal"),
                             "task": dict(task, request_id=actor + "-task")}, actor=actor)["result"]

    left, right = race(ensure, ["planner-a", "planner-b"])
    for a, b in zip(left, right):
        assert a["item"] == b["item"] and a["definition_matches"] and b["definition_matches"]
        assert int(a["created"]) + int(b["created"]) == 1
    new_goal, new_task = (result["item"] for result in left)
    assert vault.list_ids("goal") == {planned["goal_id"], new_goal["id"]}
    assert vault.list_ids("task") == {planned["task_id"], new_task["id"]}
    changed = dict(goal, outcome="Draft a patch.", request_id="planner-a-goal")
    vault.call("ensure_goal", fields=changed, actor="planner-a", expected_error="IDEMPOTENCY_CONFLICT")
    mismatch = vault.call("ensure_goal", fields=dict(changed, request_id="compare"))
    assert mismatch["item"] == new_goal and not mismatch["definition_matches"]

    event = {"source": SOURCE, "episode_key": "reopen-3", "title": evidence["title"],
             "body": evidence["body"], "source_version": "event-456",
             "capture_selector": "event-summary", "is_partial": True, "request_id": "reopened"}
    reopened = vault.call("ingest_trigger", fields=event)
    assert reopened["observation"] == evidence and reopened["trigger"]["id"] != original["id"]
    assert vault.call("ingest_trigger", fields=event) == reopened
    assert vault.read(original["id"]) == trigger_before
    excerpt = vault.call("ingest_trigger", fields=dict(event, capture_selector="stack", request_id="stack"))
    assert excerpt["observation"]["id"] != evidence["id"]
    assert excerpt["trigger"]["id"] == reopened["trigger"]["id"]
    combined = vault.call("ensure_goal", fields=dict(goal, dedupe_key="combined",
                          trigger_ids=[original["id"], reopened["trigger"]["id"]], request_id="combine"))["item"]
    linked = {link["target_id"] for link in combined["links"] if link["relation"] == "triggered_by"}
    assert linked == {original["id"], reopened["trigger"]["id"]}
    assert any(link["target_id"] == original["id"] for link in new_goal["links"])
    assert other.list_ids("goal") == set()


def workers(vault, other, guest):
    assert vault.call("claim_next_task", actor="worker-a", fields={"request_id": "before-plan"}) is None
    concern = policy(vault, "concern", "Investigate synthetic reports.")
    guardrail = policy(vault, "guardrail", "Keep the proposed fix in draft.")
    planned = ast.literal_eval(vault.execute(guest, {"concern_id": concern["id"]})["stdout"].strip())
    goal_id, task_id = planned["goal_id"], planned["task_id"]
    actors = ["worker-a", "worker-b"]

    def claim(actor):
        return vault.call("claim_next_task", actor=actor,
                          fields={"capabilities": ["repository-read", "sentry-read"], "request_id": "claim"})

    claims = race(claim, actors)
    assert sum(claimed is not None for claimed in claims) == 1, claims
    owner, acquired = next((actor, result) for actor, result in zip(actors, claims) if result is not None)
    token = acquired["claim"]["token"]
    attempt_id = acquired["claim"]["attempt_id"]
    assert acquired["task"]["id"] == task_id
    brief = vault.call("get_task_context", task_id, actor="reviewer", mode="read")
    assert brief["task"]["id"] == task_id and brief["goal"]["id"] == goal_id
    assert brief["goal"]["payload"]["acceptance_criteria"] == vault.read(goal_id)["payload"]["acceptance_criteria"]
    assert [item["id"] for item in brief["guardrails"]] == [guardrail["id"]]
    assert brief["guardrails"][0]["payload"]["instruction"] == guardrail["payload"]["instruction"]
    incoming = vault.call("get_receipt", EPISODE + ":ingest", mode="read")["result"]
    assert incoming["observation"] in brief["evidence"]
    assert [(a["id"], a["actor"]) for a in brief["attempts"]] == [(attempt_id, owner)]
    assert token not in json.dumps(brief)

    observation = vault.call("add_observation", actor=owner, fields={
        "source": dict(SOURCE, service="test-runner", object_id="checkout-7"),
        "title": "Synthetic checkout regression", "body": "Regression passed on fixture checkout-7.",
        "request_id": "run-7"})["item"]
    result = {"summary": "Regression passed. The draft PR criterion is still open."}
    fields = {"result": result, "observation_ids": [observation["id"]], "request_id": "complete"}
    vault.call("complete_task", task_id, "wrong-token", fields=fields, actor=owner, expected_error="CLAIM_REPLACED")
    assert vault.read(task_id)["state"] == "claimed"
    assert vault.call("get_receipt", "complete", actor=owner, mode="read") is None
    closed = vault.call("complete_task", task_id, token, fields=fields, actor=owner)
    done = vault.read(task_id)
    assert closed["task"] == done and done["state"] == "done" and done["payload"]["result"] == result
    assert has_link(done, "evidenced_by", observation)
    assert vault.call("get_receipt", "claim", actor=owner, mode="read")["result"] == acquired
    goal = vault.read(goal_id)
    assert goal["state"] == "active" and goal["payload"].get("resolution") is None
    assert "A draft PR reference and its verification results are recorded." in goal["payload"]["acceptance_criteria"]
    brief = vault.call("get_goal_context", goal_id, actor="reviewer", mode="read")
    assert brief["resolution"] is None and len(brief["tasks"]) == 1
    assert brief["tasks"][0]["result"] == result and observation in brief["tasks"][0]["evidence"]
    evaluation = "Regression passed, but the requested draft PR was not produced."
    vault.call("finish_goal", goal_id, fields={"state": "abandoned", "expected_revision": goal["revision"],
               "evaluation": evaluation, "observation_ids": [observation["id"]], "request_id": "evaluate"})
    finished = vault.read(goal_id)
    assert finished["state"] == "abandoned" and finished["payload"]["resolution"]["evaluation"] == evaluation
    assert other.list_ids("task") == set()


def assessments(vault, other, _guest):
    unsupported = {"title": "Checkout hypothesis", "conclusion": "An upstream timeout is possible.",
                   "body": "No upstream trace yet.", "basis": [], "request_id": "alternative"}
    vault.call("create_assessment", fields=unsupported, expected_error="VALIDATION_ERROR")
    note = "Unsupported hypothesis pending an upstream trace."
    competing = vault.call("create_assessment", fields=dict(unsupported, basis_note=note))["item"]
    for kind in ["concern", "guardrail"]:
        fields = {"kind": kind, "title": kind, "instruction": "Explicit policy.", "request_id": kind}
        vault.call("create_policy_item", fields=fields, expected_error="CAPABILITY_DENIED")
    original = policy(vault, "concern", "Review empty checkout responses.")
    evidence = vault.call("add_observation", fields={"source": SOURCE, "title": "Sentry trace",
                          "body": "Retries followed an empty response.", "request_id": "trace"})["item"]
    basis = [{"item_id": record["id"], "revision": record["revision"]} for record in [original, evidence]]
    args = {"title": "Checkout hypothesis", "conclusion": "The retry branch is implicated.",
            "body": "The captured trace connects the empty response to retries.", "basis": basis,
            "uncertainty": "The responsible component still needs verification.", "request_id": "supported"}
    assert vault.list_ids("goal") == set()
    supported = vault.call("create_assessment", fields=args)["item"]
    assert competing["id"] != supported["id"]

    for key in ["diagnose", "instrument"]:
        goal = vault.call("ensure_goal", fields={"title": key, "dedupe_key": key, "outcome": key,
                          "acceptance_criteria": ["Record the trace."], "assessment_refs": [
                              {"item_id": supported["id"], "revision": supported["revision"]}],
                          "request_id": key})["item"]
        assert has_link(vault.read(goal["id"]), "informed_by", supported)

    previous = original
    for idx, instruction in enumerate(["Review checkout and shipping.", "Review checkout every Friday."]):
        assert vault.read(previous["id"]) == previous
        assert vault.read(previous["id"]) == previous
        patch = {"patch": {"instruction": instruction}, "expected_revision": previous["revision"],
                 "request_id": f"edit-{idx}"}
        updated = vault.call("update_policy_item", original["id"], fields=patch, mode="policy")["item"]
        assert updated["revision"] > previous["revision"] and updated["content_revision"] > previous["content_revision"]
        previous = updated
    assert vault.read(original["id"], original["revision"]) == original
    brief = vault.call("get_assessment_context", supported["id"], mode="read")
    resolved = {entry["record"]["id"]: entry["record"] for entry in brief["basis"]}
    assert resolved == {original["id"]: original, evidence["id"]: evidence}
    assert brief["assessment"] == supported and previous != resolved[original["id"]]
    alternative = vault.call("get_assessment_context", competing["id"], mode="read")
    assert alternative["assessment"]["payload"]["basis_note"] == note and alternative["basis"] == []
    assert vault.read(competing["id"])["state"] == vault.read(supported["id"])["state"] == "active"
    other.call("read_item", supported["id"], mode="read", expected_error="NOT_FOUND")
    assert other.list_ids("assessment") == set()


if __name__ == "__main__":
    binary, guest, scenario = sys.argv[1:]
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        {"planners": planners, "workers": workers, "assessments": assessments}[scenario](
            VaultCli(binary, root / "selected"), VaultCli(binary, root / "other"), Path(guest))
