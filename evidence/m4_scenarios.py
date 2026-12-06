"""Exercise a freshly installed cv from outside the checkout.

Usage: python3 -IB evidence/m4_scenarios.py INSTALLED_CV [M3_REFERENCE_CV]
The external result is synthetic. The script outputs JSON measurements/evidence.
"""
import hashlib
import json
import shutil
from pathlib import Path
import sqlite3
import statistics
import subprocess
import sys
from tempfile import TemporaryDirectory
import time


EXAMPLES = Path(__file__).resolve().parents[1] / "handoff" / "examples"
NOW = "2026-12-05T18:00:00Z"


def json_bytes(value):
    return len(json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode())


def sha256(path):
    with path.open("rb") as file:
        digest = hashlib.sha256()
        for chunk in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(chunk)
        return digest.hexdigest()


class Installed:
    def __init__(self, cv, root):
        self.cv = cv
        self.root = root
        self.cwd = root / "caller"
        self.cwd.mkdir(exist_ok=True)
        self.env = {"PATH": str(cv.parent), "CV_TEST_NOW": NOW}
        self.vault = root / "vault"

    def cli(self, *args, env=None, success=True):
        started = time.perf_counter_ns()
        result = subprocess.run(
            [self.cv, *args], cwd=self.cwd, env=self.env if env is None else env,
            capture_output=True, timeout=30,
        )
        duration_ms = (time.perf_counter_ns() - started) / 1_000_000
        assert (result.returncode == 0) == success, (
            args, result.returncode, result.stdout, result.stderr,
        )
        payload = json.loads(result.stdout or result.stderr)
        return payload, {"output_bytes": len(result.stdout), "latency_ms": duration_ms}

    def json_file(self, name, value):
        path = self.cwd / name
        path.write_text(json.dumps(value), encoding="utf-8")
        return path

    def guest(self, args, *, program=None, source=None, alias=None,
              actor="planner", grants="read,work", **options):
        data = self.json_file("args.json", args)
        if alias:
            command = ["run", alias]
        else:
            if source is not None:
                program = self.cwd / "guest.py"
                program.write_text(source, encoding="utf-8")
            command = ["exec", "--file", program]
        payload, metrics = self.cli(
            *command, "--vault", self.vault, "--actor", actor,
            "--allow", grants, "--args", data, **options,
        )
        if options.get("success", True):
            assert payload["status"] == "completed", payload
        return payload, metrics

    def reply(self, op, fields, **options):
        bindings = ", ".join(f"{name}=args[{name!r}]" for name in fields)
        result, _ = self.guest(fields, source=f"import ctx\nctx.{op}({bindings})\n", **options)
        return result["value"]

    def call(self, op, fields, **options):
        reply = self.reply(op, fields, **options)
        assert reply["ok"], (op, reply)
        return reply["value"]

    def example(self, name, data, **options):
        report, _ = self.guest(data, program=EXAMPLES / f"{name}.py", **options)
        return report["value"]

    def create(self, kind, title, body, fields, **extra):
        grant = "policy" if kind in ("source", "concern") else "work"
        return self.call(
            "create_item", dict(kind=kind, title=title, body=body, fields=fields,
                                request_id=title, **extra),
            grants=grant,
        )["ref"]

    def get(self, ref, *, exact=True):
        fields = {"item_id": ref["id"]}
        if exact:
            fields["revision"] = ref["revision"]
        return self.call("get_item", fields)["item"]


def example_workflows(cv):
    source = cv.create("source", "Synthetic Sentry intake", "Read synthetic issues.",
                       {"scope": {"stream": "sentry"}, "capability_hints": []})
    concern = cv.create("concern", "Upload availability", "Investigate upload failures.",
                        {"source_ids": [source["id"]], "scope": {}})
    body = "## Captured evidence\nUpload WEB-42 failed. 雪\n"
    capture = dict(title="Sentry WEB-42", captured_text=body, request_id="capture-web-42",
                   provenance={"source_ref": source,
                               "origin": {"service": "sentry", "namespace": "demo",
                                          "object_type": "issue", "external_id": "WEB-42",
                                          "provider_version": "7", "selector": "summary"}})
    reply = cv.example("capture", capture)
    assert reply["ok"], reply
    observation = reply["value"]["ref"]
    replay = cv.example("capture", capture)
    assert replay["value"]["ref"] == observation and replay["receipt"]["replayed"], replay

    judgment = cv.example("assessment", dict(title="Assess WEB-42",
                          interpretation="The capture supports investigating the uploader.",
                          basis=[observation], request_id="assess-web-42"))
    assert judgment["ok"], judgment
    plan = cv.example("plan_goal", dict(
        goal_title="Investigate WEB-42", goal_body="Identify the failure and retain evidence.",
        concern_ref=concern, basis=[observation, judgment["value"]["ref"]],
        work_key="web-42", task_title="Inspect uploader",
        task_body="Compare the uploader against the capture.", capabilities=["investigation"],
        rationale="Synthetic evidence warrants investigation.", request_id="plan-web-42",
    ))
    assert plan["ok"], plan
    goal, task = (entry["ref"] for entry in plan["value"]["results"][:2])

    inbox_args = dict(consumer="m4", processor_version="1", filters={}, concern_id=concern["id"])
    inbox = cv.example("planner_inbox", inbox_args, grants="read")
    assert inbox["changes"]["ok"] and inbox["context"]["ok"], inbox
    inbox_run, _ = cv.guest(inbox_args, alias="planner.inbox", grants="read")
    assert inbox_run["value"]["context"]["ok"], inbox_run

    worker_args = dict(capabilities=["investigation"], request_id="supplied-worker")
    worker = cv.example("worker_next", worker_args, actor="worker-m4")
    assert worker["executable"], worker
    worker_run, _ = cv.guest(worker_args, alias="worker.next", actor="worker-m4")
    assert worker_run["value"]["executable"], worker_run
    claim = worker_run["value"]["claim"]["value"]
    assert claim["task"]["id"] == task["id"]
    context_sizes = {
        "planner_context_json_bytes": json_bytes(inbox_run["value"]["context"]["value"]),
        "worker_context_json_bytes": json_bytes(worker_run["value"]["context"]["value"]),
    }
    return body, observation, goal, task, claim, context_sizes


def measures(cv, body, observation):
    path = f"/history/{observation['id']}/{observation['revision']}.md"
    reads = {
        "typed": ("ctx.get_item(args['item_id'], revision=args['revision'])",
                  dict(item_id=observation["id"], revision=observation["revision"])),
        "markdown": ("ctx.read_text(args['path'])", {"path": path}),
    }
    observations = {}
    for name, (call, args) in reads.items():
        source = "import ctx\n" + call + "\n"
        samples = [cv.guest(args, source=source, grants="read") for _ in range(15)]
        reply = samples[0][0]["value"]
        assert reply["ok"], reply
        value = reply["value"]
        if name == "typed":
            assert value["item"]["body"] == body and value["ref"] == observation
        else:
            assert value["text"].endswith(body) and value["text"].count(body) == 1, value
        latency = [metrics["latency_ms"] for _, metrics in samples]
        observations[name] = dict(
            samples=len(samples), guest_source_bytes=len(source.encode()),
            bound_args_bytes=json_bytes(args), reply_json_bytes=json_bytes(reply),
            output_bytes=samples[0][1]["output_bytes"],
            median_ms=round(statistics.median(latency), 2),
            max_ms=round(max(latency), 2),
        )
    return observations


def restore_vault(cv, goal, claimed_task, claim):
    reader = sqlite3.connect((cv.vault / "vault.sqlite3").as_uri() + "?mode=rw", uri=True)
    try:
        reader.execute("PRAGMA query_only = ON")
        reader.execute("BEGIN")
        reader.execute("SELECT count(*) FROM current_items").fetchone()
        ready_task = cv.create(
            "task", "Ready at backup", "Check the simulated provider before acting.",
            {"goal_id": goal["id"], "dependencies": [], "basis": [],
             "required_capabilities": ["draft"], "priority": 0},
            work_key="ready-at-backup",
        )
        subscription = "restore-example"
        start = cv.call("changes", dict(subscription=subscription, filters={}))
        definition = dict(consumer=subscription, filters={}, processor_version="1")
        cv.call("put_checkpoint", dict(definition, expected_version=0,
                                      cursor=start["checkpoint_cursor"], request_id="pre-backup"))
        old_info, _ = cv.cli("info", "--vault", cv.vault)
        backup = cv.root / "snapshot.sqlite3"
        wal_bytes = (cv.vault / "vault.sqlite3-wal").stat().st_size
        assert wal_bytes > 32, wal_bytes
        cv.cli("backup", "--vault", cv.vault, "--output", backup)
    finally:
        reader.close()

    original_hash = sha256(backup)
    cv.cli("backup", "--vault", cv.vault, "--output", backup, success=False)
    assert sha256(backup) == original_hash

    post_backup_claim = cv.call(
        "claim_next_task", {"capabilities": ["draft"], "request_id": "ready-at-cutoff"},
        actor="draft-worker",
    )
    assert post_backup_claim["task"]["id"] == ready_task["id"]
    provider = cv.root / "provider.json"
    effects = {
        claimed_task["id"]: {"marker": "draft-web-42", "url": "https://provider.invalid/drafts/42"},
        ready_task["id"]: {"marker": "draft-web-43", "url": "https://provider.invalid/drafts/43"},
    }
    provider.write_text(json.dumps(effects), encoding="utf-8")
    after_backup = cv.create("observation", "Provider results after backup",
                             provider.read_text(encoding="utf-8"), {})
    source_vault = cv.vault
    cv.vault = cv.root / "restored"
    cv.cli("restore", "--vault", cv.vault, "--from", backup)
    new_info, _ = cv.cli("info", "--vault", cv.vault)
    assert new_info["vault_id"] == old_info["vault_id"]
    assert new_info["instance_epoch"] != old_info["instance_epoch"]
    cv.cli("restore", "--vault", cv.vault, "--from", backup, success=False)
    assert cv.cli("info", "--vault", cv.vault)[0] == new_info

    held_goal = cv.get(goal, exact=False)
    held_claimed = cv.get(claimed_task, exact=False)
    held_ready = cv.get(ready_task, exact=False)
    assert [row["state"] for row in (held_goal, held_claimed, held_ready)] == [
        "paused", "blocked", "blocked",
    ]
    assert cv.get(claim["task_ref"])["state"] == "claimed"
    lost = cv.reply("get_item", {"item_id": after_backup["id"]})
    assert lost["error"]["code"] == "NOT_FOUND"
    old = cv.reply("changes", dict(subscription=subscription, filters={},
                                   cursor=start["checkpoint_cursor"]))
    assert not old["ok"], old
    checkpoint = cv.call("get_checkpoint", definition)
    assert checkpoint["cursor"] is None, checkpoint
    renewal = cv.reply(
        "renew_claim", dict(task_id=claimed_task["id"], attempt_id=claim["attempt_id"],
                            token=claim["token"], request_id="old-token"),
        actor="worker-m4",
    )
    assert not renewal["ok"], renewal
    replay, _ = cv.guest(dict(capabilities=["investigation"], request_id="supplied-worker"),
                         alias="worker.next", actor="worker-m4")
    assert not replay["value"]["executable"] and replay["value"]["recovery_required"], replay

    def poll(name, caps):
        return cv.call("claim_next_task", dict(capabilities=caps, request_id=name),
                       actor="successor")

    assert poll("before-reconcile", ["investigation", "draft"]) is None

    def transition(row, state, request_id, **options):
        args = dict(item_id=row["id"], expected_revision=row["revision"],
                    state=state, request_id=request_id, **options)
        return cv.reply("set_state", args)

    bypass = transition(held_goal, "active", "ordinary-resume")
    assert not bypass["ok"], bypass
    opened = transition(held_goal, "active", "resume-goal", reconcile=True,
                        note="Reviewed the synthetic provider. Reconcile each Task separately.")
    assert opened["ok"], opened
    assert poll("goal-only", ["investigation", "draft"]) is None

    verified = json.loads(provider.read_text(encoding="utf-8"))
    assert verified == effects
    existing_claimed = verified[claimed_task["id"]]
    existing_ready = verified[ready_task["id"]]
    cancelled = transition(held_claimed, "cancelled", "cancel-claimed", reconcile=True,
                           note=f"Provider already has draft {existing_claimed['url']}.")
    assert cancelled["ok"], cancelled
    resumed = transition(held_ready, "ready", "resume-ready", reconcile=True,
                         note=f"Reuse verified provider draft {existing_ready['url']} for review.")
    assert resumed["ok"], resumed
    selected = poll("after-reconcile", ["investigation", "draft"])
    assert selected["task"]["id"] == ready_task["id"], selected

    cv.vault = source_vault
    original = cv.call("get_claim_status", dict(task_id=claimed_task["id"],
                      attempt_id=claim["attempt_id"]), actor="worker-m4")
    assert original["status"] == "current"

    return dict(
        vault_id=new_info["vault_id"], original_epoch=old_info["instance_epoch"],
        restored_epoch=new_info["instance_epoch"], backup_sha256=sha256(backup),
        committed_wal_bytes_at_backup=wal_bytes,
        held_states={row["id"]: row["state"] for row in (held_goal, held_claimed, held_ready)},
        old_cursor_error=old["error"]["code"], old_token_error=renewal["error"]["code"],
        ordinary_resume_error=bypass["error"]["code"], old_owner_status=original["status"],
        cancelled_task=claimed_task["id"], resumed_task=ready_task["id"], provider=verified,
    )


def file_views(cv, observation, claim):
    query = cv.call("search_text", dict(query="WEB-42", filters={"kind": "observation"}))
    assert any(hit["ref"] == observation for hit in query["items"]), query
    paths = cv.call("list_paths", dict(pattern="/observations/*", limit=1))
    assert paths["paths"], paths
    denied = cv.reply("read_text", dict(path="/observations/../guidance.md"))
    assert not denied["ok"], denied
    text = cv.call("read_text", dict(path=f"/history/{claim['task_ref']['id']}/{claim['task_ref']['revision']}.md"))
    assert claim["token"] not in text["text"]
    assert "Inspect uploader" in text["text"]
    return dict(traversal_error=denied["error"]["code"],
                claimed_history_bytes=len(text["text"].encode()))


def worker_diagnostics(cv):
    doctor, _ = cv.cli("doctor")
    misplaced = cv.root / "no-worker"
    misplaced.mkdir()
    alternate_cv = misplaced / "cv"
    shutil.copy2(cv.cv, alternate_cv)
    alternate = Installed(alternate_cv, cv.root)
    missing, _ = alternate.cli("doctor", success=False)

    wrong = cv.root / "wrong-monty"
    wrong.write_text("#!/bin/sh\nprintf '%s\\n' 'monty-runtime 0.0.0'\n", encoding="utf-8")
    wrong.chmod(0o700)
    mismatch, _ = cv.cli("doctor", env={**cv.env, "MONTY_BINARY": str(wrong)}, success=False)
    assert "1.7.0" in json.dumps(mismatch) and "0.0.0" in json.dumps(mismatch), mismatch
    assert missing["error"]["code"] != mismatch["error"]["code"]
    explicit, _ = cv.cli("doctor", "--worker", cv.cv.with_name("monty"),
                         env={**cv.env, "MONTY_BINARY": str(wrong)})
    assert explicit == doctor
    return dict(doctor=doctor, missing=missing["error"]["code"], mismatch=mismatch["error"]["code"],
                cv_sha256=sha256(cv.cv), worker_sha256=sha256(cv.cv.with_name("monty")))


def saved_scripts(cv, observation):
    alias = "evidence.compare"
    code = ("import ctx\n"
            "ctx.get_item(args['item_id'], revision=args['revision'])\n")
    params = dict(alias=alias, description="Read synthetic evidence", code=code,
                  expected_revision=0, max_capabilities=["read"], request_id="save-script-1",
                  args_schema={"type": "object", "properties": {
                      "item_id": {"type": "string"}, "revision": {"type": "integer"}},
                      "required": ["item_id", "revision"]})
    saved = cv.call("save_script", params)
    assert saved["revision"] == 1, saved
    changed = dict(params, expected_revision=1, request_id="save-script-2", code="args['revision']\n")
    assert cv.call("save_script", changed)["revision"] == 2
    stale = cv.reply("save_script", dict(changed, request_id="stale-script"))
    assert not stale["ok"], stale
    args = {key: observation[key] for key in ("revision",)}
    args["item_id"] = observation["id"]
    current, _ = cv.guest(args, alias=alias)
    assert current["value"] == 1
    data = cv.json_file("original-script-args.json", args)
    older, _ = cv.cli("run", alias, "--revision", "1", "--args", data, "--vault",
                      cv.vault, "--actor", "planner", "--allow", "read")
    assert older["value"]["value"]["ref"] == observation, older
    invalid, _ = cv.guest({"item_id": observation["id"], "revision": "1"}, alias=alias, success=False)
    assert not invalid["receipts"] and invalid["status"] == "failed", invalid

    restrictive = dict(
        alias="evidence.denial", description="Attempt work with a read ceiling",
        code=(
            "import ctx\n"
            "ctx.create_item(kind='observation', title='Ceiling marker', body='denied', "
            "fields={}, request_id='read-script-write')\n"
        ),
        expected_revision=0, max_capabilities=["read"], request_id="save-read-ceiling",
    )
    cv.call("save_script", restrictive)
    denied, _ = cv.guest({}, alias=restrictive["alias"], grants="read,work,policy")
    assert denied["value"]["error"]["code"] == "CAPABILITY_DENIED", denied
    assert not denied["receipts"], denied
    assert older["alias"] == current["alias"] == alias
    assert older["revision"] == 1 and current["revision"] == 2
    return dict(alias=alias, pinned_revision=older["revision"], current_revision=current["revision"],
                schema_error=invalid["error"]["code"],
                stale_error=stale["error"]["code"],
                grant_error=denied["value"]["error"]["code"])


def transfer_knowledge(cv, observation, goal, claim):
    pack = cv.root / "knowledge"
    selection = dict(items=[goal, claim["task_ref"]], history_budget=0)
    args = cv.json_file("pack-args.json", selection)
    cv.cli("export", "--vault", cv.vault, "--actor", "reader",
           "--allow", "read", "--args", args, "--output", pack)
    manifest_path = pack / "manifest.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    files = {path.relative_to(pack).as_posix(): path for path in pack.rglob("*.md")}
    for path in [manifest_path, *files.values()]:
        assert claim["token"] not in path.read_text(encoding="utf-8")
    assert observation["id"] in json.dumps(manifest), manifest
    assert "omitted" in json.dumps(manifest), manifest
    task_path = next(name for name in files if claim["task_ref"]["id"] in name)
    for path in files.values():
        assert sha256(path) in json.dumps(manifest), path

    archived = cv.call("set_state", dict(item_id=observation["id"],
                       expected_revision=observation["revision"], state="archived",
                       request_id="archive-before-expansion"))
    assert archived["ref"]["revision"] == observation["revision"] + 1
    expanded = cv.root / "expanded-knowledge"
    expanded_args = dict(selection, history_budget=16, guidance_revision=1,
                         scripts=[{"alias": "evidence.compare", "revision": 1}])
    args = cv.json_file("expanded-pack-args.json", expanded_args)
    cv.cli("export", "--vault", cv.vault, "--actor", "reader",
           "--allow", "read", "--args", args, "--output", expanded)
    expanded_manifest = json.loads((expanded / "manifest.json").read_text(encoding="utf-8"))
    original_path = f"history/{observation['id']}/{observation['revision']}.md"
    exact_doc = (expanded / original_path).read_text(encoding="utf-8")
    exact_metadata = json.loads(exact_doc.splitlines()[1])
    assert exact_metadata["revision"] == observation["revision"]
    assert exact_metadata["state"] == "active"
    assert original_path in json.dumps(expanded_manifest)
    assert (expanded / "guidance.md").is_file()
    source = expanded / "scripts/evidence.compare/1.py"
    assert "ctx.get_item" in source.read_text(encoding="utf-8")
    assert sha256(source) in json.dumps(expanded_manifest)

    source_vault = cv.vault
    cv.vault = cv.root / "knowledge-destination"
    cv.cli("init", "--vault", cv.vault)
    capture = dict(title="Imported Task evidence", request_id="deliberate-capture",
                   fields={"origin": {"service": "context-vault",
                                      "namespace": goal["vault_id"],
                                      "object_type": "task",
                                      "external_id": claim["task_ref"]["id"],
                                      "provider_version": str(claim["task_ref"]["revision"])}})

    def ingest(operation, filename, params, grants, *, root=pack, success=True):
        arguments = cv.json_file("ingest-args.json", params)
        output, _ = cv.cli("ingest", "--vault", cv.vault, "--actor", "local-ingest",
                           "--allow", grants, "--args", arguments, "--root", root,
                           "--file", filename, "--operation", operation, success=success)
        return output

    imported = ingest("observation", task_path, capture, "work")["value"]
    assert imported["ref"]["id"] != claim["task_ref"]["id"]
    assert imported["ref"]["vault_id"] != claim["task_ref"]["vault_id"]
    item = imported["item"]
    assert item["kind"] == "observation" and item["state"] == "active"
    assert item["body"] == files[task_path].read_text(encoding="utf-8")
    assert item["revision"] == 1
    assert cv.call("peek_next_task", {"capabilities": ["investigation"]}) is None
    duplicate = ingest("observation", task_path, capture, "work")
    assert duplicate["receipt"]["replayed"]

    escaped = cv.root / "escape.md"
    escaped.write_text("Outside approved root", encoding="utf-8")
    (pack / "escape.md").symlink_to(escaped)
    traversal = ingest("observation", "../escape.md", capture, "work", success=False)
    symlink = ingest("observation", "escape.md", capture, "work", success=False)

    source_args = dict(title="Adopted Source", request_id="adopt-source",
                       fields={"scope": {"stream": "synthetic"}, "capability_hints": []})
    denied = ingest("source", task_path, source_args, "work", success=False)
    assert denied["error"]["code"] == "CAPABILITY_DENIED", denied
    adopted = ingest("source", task_path, source_args, "policy")["value"]
    assert adopted["item"]["kind"] == "source"
    assert cv.call("peek_next_task", {"capabilities": ["investigation"]}) is None

    analysis_args = dict(title="Imported interpretation", request_id="import-analysis",
                         fields={"basis": [observation]})
    foreign_basis = ingest("assessment", task_path, analysis_args, "work", success=False)
    local_analysis = dict(analysis_args, fields={"basis": [imported["ref"]]})
    assessment = ingest("assessment", task_path, local_analysis, "work")["value"]
    assert assessment["item"]["fields"]["basis"] == [imported["ref"]]

    script_alias = "ingested.capture"
    script_name = "capture.py"
    (pack / script_name).write_text(
        "import ctx\nctx.create_item(kind='observation', title='Script marker', "
        "body='Explicit invocation.', fields={}, request_id='script-marker')\n",
        encoding="utf-8",
    )
    script = dict(alias=script_alias, expected_revision=0, description="Capture a fixture marker",
                  max_capabilities=["work"], request_id="save-ingested-script")
    ingest("script", script_name, script, "work")
    receipt_args = dict(request_id="script-marker")
    assert cv.reply("get_receipt", receipt_args, actor="local-ingest")["error"]["code"] == "NOT_FOUND"
    executed, _ = cv.guest({}, alias=script_alias, actor="local-ingest", grants="work")
    assert executed["value"]["ok"] and executed["receipts"][0]["request_id"] == "script-marker"

    cv.vault = source_vault
    return dict(files=len(files), pack_bytes=sum(p.stat().st_size for p in files.values()),
                manifest_sha256=sha256(manifest_path), imported_ref=imported["ref"],
                resolved_ref=observation, expanded_watermark=expanded_manifest["watermark"],
                adopted_ref=adopted["ref"], assessment_ref=assessment["ref"],
                policy_error=denied["error"]["code"], ingested_script_revision=executed["revision"],
                foreign_basis_error=foreign_basis["error"]["code"],
                traversal_error=traversal["error"]["code"], symlink_error=symlink["error"]["code"])


def migrate_prior(cv, baseline_binary):
    prior = Installed(baseline_binary, cv.root)
    prior.env["MONTY_BINARY"] = str(cv.cv.with_name("monty"))
    prior.vault = cv.root / "m3-vault"
    before, _ = prior.cli("init", "--vault", prior.vault)
    capture = dict(title="Pre-migration evidence", captured_text="Retain exact bytes. 雪",
                   provenance={}, request_id="pre-migration")
    first = prior.example("capture", capture)
    assert first["ok"], first

    original = cv.vault
    cv.vault = prior.vault
    after, _ = cv.cli("info", "--vault", cv.vault)
    assert after["schema_version"] > before["schema_version"], (before, after)
    for key in ("vault_id", "instance_epoch"):
        assert before[key] == after[key]
    replay = cv.example("capture", capture)
    assert replay["receipt"]["replayed"] and replay["value"] == first["value"]
    backups = [
        path for path in cv.vault.rglob("*") if path.is_file()
        and "migration" in path.name and path.name != "vault.sqlite3"
        and path.read_bytes()[:16] == b"SQLite format 3\x00"
    ]
    assert len(backups) == 1, backups
    db = sqlite3.connect(backups[0].as_uri() + "?mode=ro&immutable=1", uri=True)
    try:
        assert db.execute("PRAGMA user_version").fetchone()[0] == before["schema_version"]
        assert db.execute("PRAGMA integrity_check").fetchone()[0] == "ok"
        assert db.execute("PRAGMA foreign_key_check").fetchall() == []
        assert db.execute("SELECT count(*) FROM mutation_receipts").fetchone()[0] == 1
    finally:
        db.close()
    cv.vault = original
    return dict(prior_schema=before["schema_version"], upgraded_schema=after["schema_version"],
                backup_sha256=sha256(backups[0]), recovered_ref=first["value"]["ref"])


def main():
    cv_binary = Path(sys.argv[1]).resolve(strict=True)
    with TemporaryDirectory(prefix="cv-m4-installed-") as directory:
        cv = Installed(cv_binary, Path(directory))
        diagnostics = worker_diagnostics(cv)
        cv.cli("init", "--vault", cv.vault)
        body, observation, goal, task, claim, context_sizes = example_workflows(cv)
        output = dict(
            install=diagnostics, guest_examples=5, files=file_views(cv, observation, claim),
            measurements={**measures(cv, body, observation), **context_sizes},
            scripts=saved_scripts(cv, observation),
            transfer=transfer_knowledge(cv, observation, goal, claim),
            restored=restore_vault(cv, goal, task, claim),
        )
        if len(sys.argv) == 3:
            output["migration"] = migrate_prior(cv, Path(sys.argv[2]).resolve(strict=True))
    print(json.dumps(output, ensure_ascii=False, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
