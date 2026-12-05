"""Exercise portability and source installation using independent CLI processes."""

import json
import os
from pathlib import Path
import platform
import shutil
import sqlite3
import subprocess
import sys
import tempfile

SUPPORT = Path(__file__).resolve().parent
APP = SUPPORT.parents[1]
ROOT = APP.parents[1]
sys.path.insert(0, str(SUPPORT))
from retrieval import basis, capture, cli, run, save
from sentry import VaultCli, policy


OPERATOR = "migration-operator"
WORKER = "active-worker"


class ExistingVault(VaultCli):
    def __init__(self, binary, directory):
        self.binary = binary
        self.directory = directory


def operate(vault, *command, mode="work", code=None):
    return cli(vault, "--actor", OPERATOR, "--mode", mode, *command, code=code)


def export(vault, directory):
    return operate(vault, "export", directory, mode="read")


def plan(vault, bundle, output, *, mode="work", adopt=False):
    options = ("--adopt-policy",) if adopt else ()
    result = operate(vault, "import-plan", bundle, "--output", output, *options, mode=mode)
    assert json.loads(output.read_text(encoding="utf-8")), output
    return result


def apply(vault, plan_file, *, mode="work", code=None):
    return operate(vault, "import-apply", "--plan", plan_file, mode=mode, code=code)


def conflict(vault, plan_file, kind, subject, *, mode="work"):
    error = apply(vault, plan_file, mode=mode, code="IMPORT_REJECTED")["error"]
    expected = {"code": kind, "subject": subject}
    assert expected in error["details"]["conflicts"], error


def feed(vault, **fields):
    return vault.call("changes", fields=fields, mode="read")


def state(vault, task):
    return vault.call("read_live_claim", task["id"], mode="read")


def make_assessment(vault, key, body, evidence):
    return vault.call("create_assessment", fields={
        "title": key, "body": body, "conclusion": "A retry needs verification.",
        "basis": [basis(evidence)], "request_id": key,
    })["item"]


def edit(vault, record, **patch):
    return vault.call("update_item", record["id"], actor="concurrent-editor", fields={
        "expected_revision": record["revision"], "patch": patch,
        "request_id": f"edit:{record['id']}:{record['revision']}",
    })["item"]


def claim_task(vault, assessment=None):
    goal = vault.call("ensure_goal", fields={
        "title": "Explain the checkout retry", "dedupe_key": "checkout",
        "outcome": "Verify the retry", "acceptance_criteria": ["Record evidence"],
        "assessment_refs": [] if assessment is None else [basis(assessment)],
        "request_id": "goal",
    })["item"]
    task = vault.call("ensure_task", fields={
        "goal_id": goal["id"], "dedupe_key": "test", "title": "Test a retry",
        "action": "Run the fixture", "expected_result": "A trace", "request_id": "task",
    })["item"]
    claim = vault.call("claim_next_task", actor=WORKER, fields={
        "request_id": "claim", "lease_seconds": 3600,
    })
    assert claim["task"]["id"] == task["id"]
    return goal, claim["task"], claim["claim"]


def finish(vault, task, claim, *, code=None):
    options = {} if code is None else {"expected_error": code}
    return vault.call("complete_task", task["id"], claim["token"], actor=WORKER, fields={
        "request_id": "finish", "result": {"summary": "The retry passed."},
    }, **options)


def edit_bundle(bundle, record, body):
    document = bundle / "assessments" / f"{record['id']}.md"
    original = document.read_text(encoding="utf-8")
    assert original.count(record["body"]) == 1, document
    document.write_text(original.replace(record["body"], body), encoding="utf-8")
    return document


def review(vault, root):
    evidence = vault.call("add_observation", fields=capture("trace", "Captured a failed retry."))["item"]
    first = make_assessment(vault, "first", "First assessment body.", evidence)
    second = make_assessment(vault, "second", "Second assessment body.", evidence)
    _, task, claim = claim_task(vault)
    original_owner = state(vault, task)
    assert original_owner["attempt_id"] == claim["attempt_id"]
    old_cursor = feed(vault)["through"]

    bundle = root / "authored bundle"
    plan_file = root / "reviewed plan.json"
    selected = export(vault, bundle)["vault_id"]
    document = edit_bundle(bundle, first, "First reviewed edit.")
    edit_bundle(bundle, second, "Second reviewed edit.")
    assert plan(vault, bundle, plan_file)["vault_id"] == selected
    snapshot = feed(vault)
    # Both changes keep their files valid; even a whitespace-only manifest edit
    # changes the reviewed input bytes.
    for changed in (document, bundle / "manifest.json"):
        original = changed.read_bytes()
        changed.write_bytes(original + b"\n")
        try:
            error = apply(vault, plan_file, code="IMPORT_INPUT_CHANGED")["error"]
            assert Path(error["details"]["path"]).name == changed.name, error
        finally:
            changed.write_bytes(original)
        assert feed(vault) == snapshot
        assert state(vault, task) == original_owner

    concurrent = edit(vault, second, body="Second edit from an independent planner.")
    snapshot = feed(vault)
    conflict(vault, plan_file, "stale_revision", {"record": second["id"]})
    assert feed(vault) == snapshot
    assert vault.read(first["id"]) == first and vault.read(second["id"]) == concurrent
    assert state(vault, task) == original_owner

    rebased = root / "rebased bundle"
    accepted = root / "rebased.json"
    export(vault, rebased)
    edit_bundle(rebased, first, "First reviewed edit.")
    edit_bundle(rebased, concurrent, "Second edit, reviewed against the latest version.")
    plan(vault, rebased, accepted)
    denied = apply(vault, accepted, mode="read", code="CAPABILITY_DENIED")["error"]
    assert denied["details"]["operation"] == "apply_import"
    assert feed(vault) == snapshot
    assert apply(vault, accepted)["vault_id"] == selected
    for original, expected in ((first, "First reviewed edit."),
                               (concurrent, "Second edit, reviewed against the latest version.")):
        current = vault.read(original["id"])
        assert current["body"] == expected and current["revision"] > original["revision"]
        assert vault.read(original["id"], original["revision"]) == original
    assert vault.read(task["id"]) == task
    assert state(vault, task) == original_owner
    assert feed(vault, after=old_cursor)["changes"]
    assert finish(vault, task, claim)["task"]["state"] == "done"


def move(vault, root):
    evidence = vault.call("add_observation", fields=dict(
        capture("historical trace", "The café trace was incomplete.\n\nThe retry succeeded."),
        capture_selector="stderr:4-6", source_version="capture-12", is_partial=True,
    ))["item"]
    original = make_assessment(vault, "diagnosis", "Original diagnosis from the café trace.", evidence)
    goal, task, claim = claim_task(vault, original)
    current = edit(vault, original, body="Updated diagnosis after a longer test.")
    guardrail = policy(vault, "guardrail", "Do not submit the draft without review.")
    marker = capture("procedure-marker", "The imported procedure ran explicitly.")
    procedure = save(vault, "portable.verify", """import context
print('running imported procedure')
context.add_observation(**args['observation'])
""", mode="work")
    bundle = root / "portable bundle"
    source_id = export(vault, bundle)["vault_id"]

    staged = VaultCli(vault.binary, root / "staged")
    staged_plan = root / "staged.json"
    plan(staged, bundle, staged_plan, mode="policy")
    apply(staged, staged_plan, mode="policy")
    assert staged.list_ids("guardrail") == set()
    assert staged.read(task["id"])["state"] == "blocked"

    target = VaultCli(vault.binary, root / "target")
    adopted = root / "adopted.json"
    before = feed(target)
    denied = root / "work-plan.json"
    plan(target, bundle, denied, mode="work", adopt=True)
    conflict(target, denied, "capability_denied", {"record": guardrail["id"]}, mode="policy")
    assert feed(target) == before and target.list_ids("guardrail") == set()

    target_id = plan(target, bundle, adopted, mode="policy", adopt=True)["vault_id"]
    assert target_id != source_id and feed(target) == before
    # Apply rechecks authority even though the plan was reviewed under policy mode.
    conflict(target, adopted, "capability_denied", {"record": guardrail["id"]})
    assert feed(target) == before and target.list_ids("guardrail") == set()
    outcome = apply(target, adopted, mode="policy")
    assert outcome["vault_id"] == target_id and outcome["stdout"] == ""
    assert target.read(guardrail["id"])["payload"] == guardrail["payload"]

    imported_goal = target.read(goal["id"])
    historical_link = next(link for link in imported_goal["links"] if link["relation"] == "informed_by")
    assert historical_link["target_id"] == original["id"]
    historical = target.read(original["id"], historical_link["target_revision"])
    assert historical["body"] == original["body"] and historical["created_by"] == OPERATOR
    assert target.read(current["id"])["body"] == current["body"]
    evidence_link = next(link for link in historical["links"] if link["relation"] == "based_on")
    assert evidence_link["target_id"] == evidence["id"]
    imported = target.read(evidence["id"], evidence_link["target_revision"])
    assert imported["body"] == evidence["body"] and imported["payload"] == evidence["payload"]

    blocked = target.read(task["id"])
    assert blocked["state"] == "blocked" and state(target, blocked) is None
    reason = target.call("read_state_reason", blocked["id"], mode="read")
    assert isinstance(reason, str) and reason.strip()
    assert finish(target, task, claim, code="CLAIM_REPLACED")["details"]["task_id"] == task["id"]
    assert state(vault, task)["attempt_id"] == claim["attempt_id"]
    assert vault.read(task["id"])["state"] == "claimed"
    target.call("set_task_state", task["id"], actor=OPERATOR, fields={
        "expected_revision": blocked["revision"], "state": "ready",
        "reason": "Reviewed the imported task.", "request_id": "review-imported-work",
    })
    new_worker = "destination-worker"
    replacement = target.call("claim_next_task", actor=new_worker, fields={"request_id": "new-claim"})
    assert replacement["task"]["id"] == task["id"]
    live = state(target, task)
    assert live["owner"] == new_worker and live["attempt_id"] == replacement["claim"]["attempt_id"]
    assert live["attempt_id"] != claim["attempt_id"]

    catalog = cli(target, "procedures", "list")["result"]
    assert any(p["alias"] == procedure["alias"] and p["source_hash"] == procedure["source_hash"]
               for p in catalog)
    assert target.list_ids("observation") == {evidence["id"]}
    assert target.call("get_receipt", marker["request_id"], actor=OPERATOR, mode="read") is None
    executed = run(target, procedure["alias"], {"observation": marker}, actor=OPERATOR, mode="work")
    new = executed["result"]["item"]
    assert executed["stdout"] == "running imported procedure\n"
    assert executed["metadata"]["procedures"][0]["source_hash"] == procedure["source_hash"]
    assert target.read(new["id"])["body"] == marker["body"]
    assert target.call("get_receipt", marker["request_id"], actor=OPERATOR, mode="read")


def restore(vault, root):
    observation = vault.call("add_observation", fields=capture("backup trace", "Captured before backup."))["item"]
    assessment = make_assessment(vault, "backup diagnosis", "Diagnosis before editing.", observation)
    _, task, claim = claim_task(vault, assessment)
    updated = edit(vault, assessment, body="Diagnosis with more evidence.")
    old_cursor = feed(vault)["through"]
    vault.call("checkpoint_consumer", "planner", fields={
        "expected_cursor": None, "cursor": old_cursor, "request_id": "checkpoint",
    })

    backup = root / "snapshot with spaces.sqlite3"
    saved = operate(vault, "backup", backup, mode="read")
    assert backup.is_file()
    assert vault.call("get_consumer_checkpoint", "planner", mode="read") == old_cursor
    original_owner = state(vault, task)
    assert original_owner["owner"] == WORKER and original_owner["attempt_id"] == claim["attempt_id"]
    bundle = root / "backup bundle"
    plan_file = root / "old-epoch.json"
    export(vault, bundle)
    plan(vault, bundle, plan_file)
    later = vault.call("add_observation", fields=capture("later", "Committed after backup."))["item"]

    occupied = subprocess.run([vault.binary, "restore", backup, vault.directory],
                              capture_output=True, text=True, timeout=30)
    assert occupied.returncode != 0, occupied.stdout
    assert state(vault, task) == original_owner
    destination = root / "restored vault"
    reply = subprocess.run([vault.binary, "restore", backup, destination],
                           capture_output=True, text=True, timeout=30)
    assert reply.returncode == 0, (reply.stdout, reply.stderr)
    assert json.loads(reply.stdout)["vault_id"] == saved["vault_id"]
    reopened = ExistingVault(vault.binary, destination)
    read = reopened.execute("import context\ncontext.read_item(args['id'], revision=args['revision'])",
                            {"id": assessment["id"], "revision": assessment["revision"]}, mode="read")
    assert read["vault_id"] == saved["vault_id"] and read["result"] == assessment
    assert reopened.read(assessment["id"]) == updated
    assert reopened.list_ids("observation") == {observation["id"]}
    assert later["id"] in vault.list_ids("observation")
    assert reopened.call("get_consumer_checkpoint", "planner", mode="read") is None
    error = reopened.call("changes", fields={"after": old_cursor}, mode="read", expected_error="VALIDATION_ERROR")
    assert error["details"]["field"] == "after"
    assert feed(reopened)["through"] != old_cursor
    conflict(reopened, plan_file, "destination_mismatch", "batch")

    blocked = reopened.read(task["id"])
    assert blocked["state"] == "blocked" and state(reopened, blocked) is None
    attempt = reopened.call("get_task_context", task["id"], mode="read")["attempts"]
    assert [(a["id"], a["actor"], a["outcome"]) for a in attempt] == [
        (claim["attempt_id"], WORKER, "revoked"),
    ]
    assert finish(reopened, task, claim, code="CLAIM_REPLACED")["details"]["task_id"] == task["id"]
    assert state(vault, task) == original_owner
    assert finish(vault, task, claim)["task"]["state"] == "done"


def database_version(path):
    with sqlite3.connect(path.as_uri() + "?immutable=1", uri=True) as db:
        return db.execute("PRAGMA user_version").fetchone()[0]


def migrate(binary, root):
    # Use the existing released pre-discovery database solely as a legacy input.
    fixture = ROOT / "packages/vault/tests/fixtures/pre-discovery-vault.sqlite3"
    legacy = root / "legacy"
    legacy.mkdir()
    database = legacy / "vault.sqlite3"
    shutil.copyfile(fixture, database)
    assert database_version(database) == 0
    vault = ExistingVault(binary, legacy)
    key = "legacy-marigold-capture"
    reply = vault.execute("import context\ncontext.get_receipt(args['key'])", {"key": key},
                          actor="legacy-collector", mode="read")
    assert reply["vault_id"] == "6e1f8dcdccbd4eb5e64efa7bfef493c1"
    prior = legacy / "vault.pre-migration.sqlite3"
    assert database_version(prior) == 0 and database_version(database) > 0
    prior_bytes = prior.read_bytes()
    original = reply["result"]["result"]["item"]
    assert vault.read(original["id"], original["revision"]) == original
    assert original["body"] == "The gateway recorded a marigold response."
    assert not vault.list_ids("task")
    cursor = feed(vault)["through"]
    _, task, claim = claim_task(vault)
    live = state(vault, task)
    assert live["owner"] == WORKER and live["attempt_id"] == claim["attempt_id"]
    assert feed(vault, after=cursor)["changes"]
    assert finish(vault, task, claim)["task"]["state"] == "done"
    assert prior.read_bytes() == prior_bytes


def checked(command, *, cwd, env, timeout):
    output = subprocess.run(command, cwd=cwd, env=env, timeout=timeout,
                            capture_output=True, text=True)
    assert output.returncode == 0, (command, output.stdout, output.stderr)
    return output.stdout


def install(root):
    prefix = root / "install prefix"
    outside = root / "operator workspace"
    outside.mkdir()
    installer = APP / "src/internal/operations/install.sh"
    assert installer.is_file(), f"missing source install entry point {installer}"
    install_env = dict(os.environ)
    install_env.pop("MONTY_BINARY", None)
    checked(["sh", installer, prefix], cwd=outside, env=install_env, timeout=600)

    path = str(prefix / "bin")
    env = dict(install_env, PATH=path, TMPDIR=str(outside))
    binary = shutil.which("context-vault", path=path)
    worker = shutil.which("monty", path=path)
    assert binary and worker, (binary, worker, path)
    for executable in (binary, worker):
        assert Path(executable).resolve().is_relative_to(prefix), executable
    assert checked([worker, "--version"], cwd=outside, env=env, timeout=30).strip() == "monty-runtime 1.7.0"
    driver = shutil.copyfile(SUPPORT / "sentry.py", outside / "sentry.py")
    guest = shutil.copyfile(ROOT / "handoff/examples/sentry_planner.py", outside / "sentry_planner.py")
    for scenario in ("planners", "workers", "assessments"):
        checked([sys.executable, "-IB", driver, binary, guest, scenario],
                cwd=outside, env=env, timeout=90)
    print(f"Installed Sentry scenarios passed on {platform.system()} {platform.machine()} "
          "with Monty 1.7.0.")


if __name__ == "__main__":
    binary, name = sys.argv[1:]
    with tempfile.TemporaryDirectory(prefix="app-portability-") as directory:
        root = Path(directory).resolve()
        if name == "install":
            install(root)
        elif name == "migrate":
            migrate(binary, root)
        else:
            vault = VaultCli(binary, root / "source")
            {"review": review, "move": move, "restore": restore}[name](vault, root)
