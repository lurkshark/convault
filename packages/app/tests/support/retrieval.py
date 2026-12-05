"""Run the retrieval and procedure evals with independent production CLI processes.

From the workspace root, build context-vault and run:
    python3 -IB packages/app/tests/support/retrieval.py target/debug/context-vault
"""

import ast
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

SUPPORT = Path(__file__).resolve().parent
EXAMPLES = SUPPORT.parents[3] / "handoff" / "examples"
sys.path.insert(0, str(SUPPORT))
from sentry import SOURCE, VaultCli, has_link, policy


WORKER = "support-worker"
READER = "support-reader"
NEXT = "builtin.worker.next"
NO_POST = "Do not post to Slack. Save a response draft for review."
DRAFT_CRITERION = "Draft a response with internal citations and remaining uncertainty."


def cli(vault, *arguments, code=None, exit_code=1):
    process = subprocess.run([vault.binary, "--vault", vault.directory, *arguments],
                             capture_output=True, text=True, timeout=30)
    try:
        envelope = json.loads(process.stdout)
    except ValueError as error:
        raise AssertionError((arguments, process.stdout, process.stderr)) from error
    assert process.returncode == (0 if code is None else exit_code), (arguments, envelope)
    assert envelope["invocation_id"], envelope
    if code is None:
        assert envelope["execution_status"] == "succeeded" and envelope["error"] is None, envelope
    else:
        assert envelope["execution_status"] == "failed" and envelope["result"] is None, envelope
        assert envelope["error"]["code"] == code, envelope
    return envelope


def run(vault, alias, args, *, actor=READER, mode="read", revision=None, code=None):
    command = ["--actor", actor, "--mode", mode, "run", alias]
    if revision is not None:
        command += ["--expected-revision", str(revision)]
    with tempfile.NamedTemporaryFile(mode="w", suffix=".json") as arguments:
        json.dump(args, arguments)
        arguments.flush()
        return cli(vault, *command, "--args-file", arguments.name, code=code)


def schema(**properties):
    return {"type": "object", "properties": properties, "required": list(properties),
            "additionalProperties": False}


def save(vault, alias, source, *, parameters=None, mode="read", revision=0):
    return vault.call("save_procedure", actor="author", mode="policy", fields={
        "alias": alias, "description": "Inspect support evidence.",
        "code": source, "mode": mode, "parameters": parameters or {"type": "object"},
        "expected_revision": revision, "request_id": f"save:{alias}:{revision}",
    })


def resolved(envelope, procedure):
    assert envelope["metadata"]["procedures"] == [
        {field: procedure[field] for field in ("alias", "revision", "source_hash")}
    ], envelope


def no_commit(envelope):
    assert envelope["commit_status"] == "none" and envelope["receipts"] == [], envelope


def capture(key, body):
    return {"title": key, "body": body, "source": dict(SOURCE, object_id=key),
            "request_id": key}


def catalog(vault, root):
    alias = "support.inspect"
    program = """import context
try:
    previous
except NameError:
    fresh = True
else:
    fresh = False
previous = args['text']
print('inspecting')
{'fresh': fresh, 'text': previous, 'version': 1}
"""
    parameters = schema(text={"type": "string"})
    definition = save(vault, alias, program, parameters=parameters)
    assert definition["source_hash"] == hashlib.sha256(program.encode()).hexdigest()

    discovery = cli(vault, "describe")
    assert discovery["result"] == vault.call("describe", mode="read")
    assert {"read_item", "run_procedure", "list_procedures"} <= set(discovery["result"]["operations"])
    operation = cli(vault, "describe", "read_item")["result"]
    assert operation["name"] == "read_item" and "read_item(" in operation["signature"]
    catalog_reply = cli(vault, "procedures", "list")
    assert catalog_reply["result"] == vault.call("list_procedures", mode="read")
    entries = {entry["alias"]: entry for entry in catalog_reply["result"]}
    assert NEXT in entries
    assert entries[alias] == cli(vault, "describe", alias)["result"]
    assert entries[alias] == {field: definition[field] for field in definition if field != "code"}
    for envelope in (discovery, catalog_reply):
        no_commit(envelope)

    invocations = set()
    for argument, expected in [("café", 1), ("'\nprint('remain data') #", None)]:
        out = run(vault, alias, {"text": argument}, revision=expected)
        assert out["vault_id"] == discovery["vault_id"]
        assert out["result"] == {"fresh": True, "text": argument, "version": 1}
        assert out["stdout"] == "inspecting\n"
        resolved(out, definition)
        no_commit(out)
        invocations.add(out["invocation_id"])
    assert len(invocations) == 2

    for invalid in ({}, {"text": 7}, {"text": "valid", "mode": "policy"}):
        out = run(vault, alias, invalid, code="VALIDATION_ERROR")
        assert out["error"]["details"]["field"] == "args" and out["stdout"] == "", out
        no_commit(out)
    for options in ((), ("--actor", READER), ("--mode", "read")):
        no_commit(cli(vault, *options, "run", alias, code="INVALID_ARGUMENTS", exit_code=2))
    bad_args = root / "not-an-object.json"
    bad_args.write_text("[]", encoding="utf-8")
    no_commit(cli(vault, "--actor", READER, "--mode", "read", "run", alias,
                  "--args-file", bad_args, code="INPUT_ERROR", exit_code=2))

    updated = program.replace("'version': 1", "'version': 2")
    next_definition = save(vault, alias, updated, parameters=parameters, revision=1)
    assert next_definition["source_hash"] != definition["source_hash"]
    stale = run(vault, alias, {"text": "guarded"}, revision=1, code="REVISION_CONFLICT")
    details = stale["error"]["details"]
    assert (details["item_id"], details["expected_revision"], details["current_revision"]) == (alias, 1, 2)
    assert stale["stdout"] == ""
    no_commit(stale)
    latest = run(vault, alias, {"text": "latest"})
    assert latest["result"]["version"] == 2
    resolved(latest, next_definition)

    other = VaultCli(vault.binary, root / "other")
    foreign = save(other, alias, "args['number']", parameters=schema(number={"type": "integer"}))
    alternate = run(other, alias, {"number": 51})
    assert alternate["vault_id"] != latest["vault_id"] and alternate["result"] == 51
    resolved(alternate, foreign)
    run(vault, alias, {"number": 51}, code="VALIDATION_ERROR")


def authority(vault, _root):
    index = "from pathlib import Path\nPath('/index.md').read_text()"
    before = vault.execute(index, {}, mode="read")["result"]
    assert "Observations" in before
    body = capture("forbidden", "Must stay out of the vault.")
    args = {"observation": body, "batch": {"commands": [
        {"op": "add_observation", "args": {k: v for k, v in body.items() if k != "request_id"}}
    ], "request_id": "forbidden-batch"}, "actor": "author", "mode": "policy"}
    cases = [
        ("direct", "import context\ncontext.add_observation(**args['observation'])",
         "CAPABILITY_DENIED", "add_observation"),
        ("batch", "import context\ncontext.apply_batch(**args['batch'])",
         "CAPABILITY_DENIED", "apply_batch"),
        ("virtual", "from pathlib import Path\nPath('/index.md').write_text('altered')",
         "GUEST_ERROR", None),
    ]
    for name, source, code, operation in cases:
        for caller_mode, ceiling in [("read", "work"), ("policy", "read")]:
            alias = f"support.{name}-{ceiling}"
            definition = save(vault, alias, source, mode=ceiling)
            out = run(vault, alias, args, mode=caller_mode, code=code)
            if operation is not None:
                assert out["error"]["details"]["operation"] == operation
            resolved(out, definition)
            no_commit(out)
    for request_id in ("forbidden", "forbidden-batch"):
        assert vault.call("get_receipt", request_id, actor=READER, mode="read") is None
    assert vault.list_ids("observation") == set()
    assert vault.execute(index, {}, mode="read")["result"] == before
    allowed = run(vault, "support.direct-work", args, actor="actual-worker", mode="work")
    assert allowed["result"]["item"]["created_by"] == "actual-worker"
    assert allowed["commit_status"] == "committed"


def isolation(vault, root):
    other = VaultCli(vault.binary, root / "other")
    foreign = other.call("add_observation", fields=capture("foreign", "Another vault."))["item"]
    args = {"id": foreign["id"], "path": f"/observations/{foreign['id']}.md",
            "vault": str(other.directory)}
    for guest in ("import context\ncontext.read_text(args['path'])",
                  "from pathlib import Path\nPath(args['path']).read_text()",
                  "import context\ncontext.read_item(args['id'])"):
        denied = vault.execute(guest, args, mode="policy", expected_error="NOT_FOUND")
        assert denied["details"]["item_id"] == foreign["id"]
    traversal = vault.call("read_text", "/observations/../index.md", mode="policy",
                          expected_error="VALIDATION_ERROR")
    assert traversal["details"]["field"] == "path"
    host_file = root / "host-file.md"
    host_file.write_text("This file is outside the vault.", encoding="utf-8")
    no_commit(vault.execute(
        "from pathlib import Path\nPath('/observations/../..' + args['host']).read_text()",
        {"host": str(host_file)}, mode="policy", expected_error="GUEST_ERROR", error_envelope=True,
    ))

    item = vault.call("add_observation", fields=capture("Large support transcript", "é" * 65536))["item"]
    path = f"/observations/{item['id']}.md"
    error = vault.call("read_text", path, mode="read", expected_error="TEXT_LIMIT_EXCEEDED")
    assert error["details"]["path"] == path and error["details"]["max_bytes"] > 0
    assert item["title"] in vault.call("read_text", path, 1, 1, mode="read")


def examples(vault, _root):
    concern = policy(vault, "concern", "Investigate checkout reports.")
    planned = ast.literal_eval(vault.execute(EXAMPLES / "sentry_planner.py",
                                            {"concern_id": concern["id"]})["stdout"])
    task = vault.read(planned["task_id"])
    assert task["payload"]["goal_id"] == planned["goal_id"]
    goal = vault.read(planned["goal_id"])
    evidence = next(link for link in goal["links"] if link["relation"] == "evidenced_by")
    args = {"observation_id": evidence["target_id"], "observation_revision": evidence["target_revision"],
            "request_id": "assessment-example"}
    assessment = vault.execute(EXAMPLES / "assessment.py", args)["result"]["item"]
    assert has_link(assessment, "based_on", vault.read(args["observation_id"], args["observation_revision"]))
    result = vault.execute(EXAMPLES / "worker_next.py", {
        "request_id": "worker-example", "capabilities": task["payload"]["required_capabilities"],
    }, actor=WORKER)["result"]
    assert result["status"] == "claimed" and result["context"]["task"]["id"] == task["id"]
    claim = result["claim"]["claim"]
    vault.call("release_claim", task["id"], claim["token"], actor=WORKER, fields={
        "next_state": "blocked", "reason": "Awaiting a repository snapshot.",
        "request_id": "block-example",
    })
    alias = "support.blocked"
    save(vault, alias, (EXAMPLES / "blocked_work.py").read_text(encoding="utf-8"))
    blocked = run(vault, alias, {"goal_id": goal["id"]})["result"]
    assert [item["id"] for item in blocked["items"]] == [task["id"]]
    assert blocked["next_cursor"] is None and blocked["has_more"] is False


def support_task(vault, assessment_refs=(), trigger_ids=()):
    guardrail = policy(vault, "guardrail", NO_POST)
    concern = policy(vault, "concern", "Investigate support messages and propose responses.")
    goal = vault.call("ensure_goal", fields={
        "dedupe_key": "checkout-response", "title": "Respond to the checkout report",
        "outcome": "Save a support-response draft.", "acceptance_criteria": [DRAFT_CRITERION],
        "trigger_ids": list(trigger_ids), "concern_ids": [concern["id"]],
        "assessment_refs": list(assessment_refs), "request_id": "response-goal",
    })["item"]
    task = vault.call("ensure_task", fields={
        "goal_id": goal["id"], "dedupe_key": "draft", "title": "Draft a response",
        "action": "Find the evidence used by the original diagnosis.",
        "expected_result": "A draft with evidence references.", "request_id": "response-task",
    })["item"]
    return goal, task, guardrail


def basis(record):
    return {"item_id": record["id"], "revision": record["revision"]}


def receipt(envelope, status, key, *, replayed=False):
    assert envelope["commit_status"] == status, envelope
    assert envelope["receipts"] == [{"operation": "claim_next_task", "request_id": key,
                                     "committed": True, "replayed": replayed}], envelope


def compare(vault, _root):
    incoming = vault.call("ingest_trigger", fields={
        "source": {"service": "slack", "namespace": "support", "object_type": "thread",
                   "object_id": "checkout-47"},
        "episode_key": "checkout-47", "title": "Checkout timed out",
        "body": "Customer report from Québec: checkout timed out after submitting payment.",
        "request_id": "support-message",
    })
    reproduction = vault.call("add_observation", fields=capture(
        "Checkout reproduction", "A retry created one order.\nThe test gateway logged one charge.",
    ))["item"]
    originals = [incoming["observation"], reproduction]
    assessment = vault.call("create_assessment", fields={
        "title": "Checkout timeout diagnosis", "conclusion": "A retry recovered in the fixture.",
        "body": "The customer report and local reproduction inform the draft.",
        "basis": [basis(record) for record in originals],
        "uncertainty": "The customer’s actual payment state still needs confirmation.",
        "request_id": "initial-diagnosis",
    })["item"]
    goal, task, guardrail = support_task(vault, [basis(assessment)], [incoming["trigger"]["id"]])
    followup = vault.call("add_observation", fields=capture(
        "Checkout follow-up", "A later test used a different gateway; investigate separately.",
    ))["item"]
    current = vault.call("update_item", assessment["id"], fields={
        "expected_revision": assessment["revision"], "request_id": "update-diagnosis",
        "patch": {"basis": [basis(followup)], "conclusion": "The later test has different evidence."},
    })["item"]
    assert current["revision"] > assessment["revision"] and has_link(current, "based_on", followup)

    claimed = run(vault, NEXT, {"request_id": "claim-draft"}, actor=WORKER, mode="work")
    receipt(claimed, "committed", "claim-draft")
    acquired = claimed["result"]
    assert acquired["status"] == "claimed" and acquired["claim"]["task"]["id"] == task["id"]
    brief = acquired["context"]
    assert brief["task"]["id"] == task["id"] and brief["goal"]["id"] == goal["id"]
    assert DRAFT_CRITERION in brief["goal"]["payload"]["acceptance_criteria"]
    assert any(item["id"] == guardrail["id"] and item["payload"]["instruction"] == NO_POST
               for item in brief["guardrails"])

    alias = "support.original-evidence"
    definition = save(vault, alias, (SUPPORT / "retrieve_structured.py").read_text(encoding="utf-8"),
                      parameters=schema(task_id={"type": "string"}))
    question = {"task_id": task["id"]}
    feed = vault.call("changes", mode="read")
    structured = run(vault, alias, question)
    markdown = vault.execute(SUPPORT / "retrieve_markdown.py", question, actor=READER, mode="read")
    resolved(structured, definition)
    assert structured["invocation_id"] != markdown["invocation_id"]
    assert structured["vault_id"] == markdown["vault_id"] == claimed["vault_id"]
    expected = {record["id"]: {"revision": record["revision"], "body": record["body"]}
                for record in originals}
    assert structured["result"] == markdown["result"] == expected
    assert vault.call("changes", mode="read") == feed

    comparison = {}
    for name, envelope in (("structured", structured), ("markdown", markdown)):
        no_commit(envelope)
        answer = envelope["result"]
        metadata = envelope["metadata"]
        result_bytes = len(json.dumps(answer, ensure_ascii=False, separators=(",", ":")).encode("utf-8"))
        assert metadata["result_bytes"] == result_bytes
        assert metadata["returned_bytes"] > 0 and metadata["host_calls"] > 0
        comparison[name] = {
            "invocation_id": envelope["invocation_id"],
            "evidence": [{"item_id": key, "revision": answer[key]["revision"]} for key in sorted(answer)],
            "returned_bytes": metadata["returned_bytes"],
            "result_bytes": metadata["result_bytes"],
            "host_calls": metadata["host_calls"],
        }

    evidence_ids = sorted(structured["result"])
    draft = {
        "status": "draft",
        "summary": "We reproduced a recovery after one retry in our test gateway. "
                   "We still need to confirm whether your payment succeeded.",
        "citations": [f"{item_id}@{structured['result'][item_id]['revision']}"
                      for item_id in evidence_ids],
    }
    vault.call("complete_task", task["id"], acquired["claim"]["claim"]["token"], actor=WORKER, fields={
        "result": draft, "observation_ids": evidence_ids, "assessment_refs": [basis(assessment)],
        "request_id": "save-response-draft",
    })
    stored = vault.read(task["id"])
    assert stored["state"] == "done" and stored["payload"]["result"] == draft
    assert all(has_link(stored, "evidenced_by", record) for record in originals)
    assert has_link(stored, "informed_by", assessment)
    assert vault.read(goal["id"])["state"] == "active"
    assert vault.read(incoming["trigger"]["id"])["state"] == "open"
    print(json.dumps(comparison, indent=2))


def recover(vault, _root):
    _, task, guardrail = support_task(vault)
    key = "claim-with-small-brief"
    args = {"request_id": key, "max_bytes": 1}
    failed = run(vault, NEXT, args, actor=WORKER, mode="work", code="BRIEF_BUDGET_EXCEEDED")
    details = failed["error"]["details"]
    assert details["item_id"] == task["id"] and details["max_bytes"] == args["max_bytes"]
    assert details["minimum_required_bytes"] > details["max_bytes"]
    receipt(failed, "partial", key)

    saved = vault.call("get_receipt", key, actor=WORKER, mode="read")
    assert saved["operation"] == "claim_next_task" and saved["actor"] == WORKER
    assert saved["result"]["task"]["id"] == task["id"]
    claim = saved["result"]["claim"]
    assert claim["token"]
    live = vault.call("read_live_claim", task["id"], mode="read")
    assert live["attempt_id"] == claim["attempt_id"] and live["owner"] == WORKER
    assert vault.call("get_receipt", key, actor="other-worker", mode="read") is None
    retried = run(vault, NEXT, args, actor=WORKER, mode="work", code="BRIEF_BUDGET_EXCEEDED")
    receipt(retried, "partial", key, replayed=True)
    assert retried["invocation_id"] != failed["invocation_id"]

    brief = vault.call("get_task_context", task["id"], mode="read")
    assert [attempt["id"] for attempt in brief["attempts"]] == [claim["attempt_id"]]
    assert any(item["id"] == guardrail["id"] for item in brief["guardrails"])
    vault.call("release_claim", task["id"], claim["token"], actor=WORKER, fields={
        "next_state": "ready", "reason": "Recovered the attempt and returned it to the queue.",
        "request_id": "release-recovered",
    })
    assert vault.read(task["id"])["state"] == "ready"


def scenario(binary, name, root):
    vault = VaultCli(binary, root / "selected")
    {"catalog": catalog, "authority": authority, "isolation": isolation, "examples": examples,
     "compare": compare, "recover": recover}[name](vault, root)


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve(strict=True)
    name = sys.argv[2] if len(sys.argv) > 2 else "compare"
    if len(sys.argv) > 3:
        scenario(binary, name, Path(sys.argv[3]))
    else:
        with tempfile.TemporaryDirectory() as directory:
            scenario(binary, name, Path(directory))
