#!/usr/bin/env python3
"""Validate handoff artifacts; optionally run examples in real Monty with synthetic callbacks.

This utility is Python because it validates the handoff. It is not a Python host
implementation of the Rust product. It neither compiles Rust nor tests SQLite.
Requires jsonschema; --guest additionally requires pydantic-monty 1.7.0.
"""
from __future__ import annotations

import argparse
import ast
from copy import deepcopy
import hashlib
import inspect
import json
from pathlib import Path
import re
import shutil
import sys
import tomllib


ROOT = Path(__file__).resolve().parents[1]


def load_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def function_signatures():
    tree = ast.parse((ROOT / "contracts/context_api.pyi").read_text())
    out = {}
    for fn in tree.body:
        if not isinstance(fn, ast.FunctionDef):
            continue
        params = []
        pos = fn.args.posonlyargs + fn.args.args
        n_required = len(pos) - len(fn.args.defaults)
        for i, p in enumerate(pos):
            kind = inspect.Parameter.POSITIONAL_ONLY if i < len(fn.args.posonlyargs) else inspect.Parameter.POSITIONAL_OR_KEYWORD
            params.append(inspect.Parameter(p.arg, kind, default=inspect.Parameter.empty if i < n_required else None))
        for p, default in zip(fn.args.kwonlyargs, fn.args.kw_defaults):
            params.append(inspect.Parameter(p.arg, inspect.Parameter.KEYWORD_ONLY, default=inspect.Parameter.empty if default is None else None))
        assert fn.args.vararg is None and fn.args.kwarg is None, "Declare bounded signatures"
        out[fn.name] = inspect.Signature(params)
    return out


def bind(sig, args, kwargs, label):
    try:
        sig.bind(*args, **kwargs)
    except TypeError as exc:
        raise AssertionError(f"{label}: {exc}") from exc


def check_batch(operations, signatures):
    aliases = set()
    for op in operations:
        assert op["op"] in signatures
        assert "request_id" not in op["args"]
        bind(signatures[op["op"]], [], {**op["args"], "request_id": "outer-receipt-only"}, op["op"])
        def marker_walk(value):
            if isinstance(value, dict):
                if "$result" in value:
                    assert set(value) == {"$result", "path"}
                    assert value["$result"] in aliases, "Only earlier aliases are valid"
                else:
                    for v in value.values():
                        marker_walk(v)
            elif isinstance(value, list):
                for v in value:
                    marker_walk(v)
        marker_walk(op["args"])
        if "as" in op:
            assert op["as"] not in aliases
            aliases.add(op["as"])


def static_checks():
    from jsonschema import Draft202012Validator, FormatChecker
    entries = load_json(ROOT / "PACKAGE_MANIFEST.json")["files"]
    assert len({entry["path"] for entry in entries}) == len(entries), "Duplicate manifest path"
    for entry in entries:
        data = (ROOT / entry["path"]).read_bytes()
        assert entry["bytes"] == len(data), entry["path"]
        assert entry["sha256"] == hashlib.sha256(data).hexdigest(), entry["path"]
    json_paths = sorted(ROOT.rglob("*.json"))
    for path in json_paths:
        load_json(path)
    record_schema = load_json(ROOT / "contracts/record.schema.json")
    batch_schema = load_json(ROOT / "contracts/batch.schema.json")
    Draft202012Validator.check_schema(record_schema)
    Draft202012Validator.check_schema(batch_schema)
    record_validator = Draft202012Validator(record_schema, format_checker=FormatChecker())
    records = load_json(ROOT / "examples/records.json")
    for record in records:
        record_validator.validate(record)
    assert {x["kind"] for x in records} == {"source", "observation", "concern", "assessment", "goal", "task"}
    refs = {(x["vault_id"], x["id"], x["revision"]) for x in records}
    ref_count = 0
    def walk(value):
        nonlocal ref_count
        if isinstance(value, dict):
            if set(value) == {"vault_id", "id", "revision"}:
                assert (value["vault_id"], value["id"], value["revision"]) in refs, value
                ref_count += 1
            for v in value.values():
                walk(v)
        elif isinstance(value, list):
            for v in value:
                walk(v)
    for path in (ROOT / "examples").glob("*.json"):
        walk(load_json(path))
    observations = [x for x in records if x["kind"] == "observation"]
    for record in observations:
        assert hashlib.sha256(record["body"].encode()).hexdigest() == record["fields"]["body_sha256"]
    # Negative schema probes concern contract errors, not implementation behavior.
    malformed = deepcopy(records[0]); malformed["kind"] = "trigger"
    assert not record_validator.is_valid(malformed)
    malformed = deepcopy(records[0]); malformed["content_revision"] = 1
    assert not record_validator.is_valid(malformed)
    malformed = deepcopy(next(x for x in records if x["kind"] == "goal")); del malformed["work_key"]
    assert not record_validator.is_valid(malformed)
    batch = load_json(ROOT / "examples/complete_with_evidence.json")
    Draft202012Validator(batch_schema).validate(batch)
    signatures = function_signatures()
    check_batch(batch["operations"], signatures)
    example_paths = sorted((ROOT / "examples").glob("*.py"))
    assert len(example_paths) == 5, example_paths
    direct_calls = 0
    child_calls = 0
    for path in example_paths:
        tree = ast.parse(path.read_text(), filename=str(path))
        for node in ast.walk(tree):
            if isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute) and isinstance(node.func.value, ast.Name) and node.func.value.id == "ctx":
                assert node.func.attr in signatures, node.func.attr
                assert all(k.arg is not None for k in node.keywords)
                bind(signatures[node.func.attr], [None] * len(node.args), {k.arg: None for k in node.keywords}, path.name)
                direct_calls += 1
            if isinstance(node, ast.Dict):
                keys = [k.value if isinstance(k, ast.Constant) else None for k in node.keys]
                if "op" in keys and "args" in keys:
                    op = node.values[keys.index("op")]
                    args = node.values[keys.index("args")]
                    assert isinstance(op, ast.Constant) and isinstance(args, ast.Dict)
                    arg_keys = [k.value for k in args.keys if isinstance(k, ast.Constant)]
                    assert len(arg_keys) == len(args.keys)
                    assert "request_id" not in arg_keys
                    bind(signatures[op.value], [], {**{k: None for k in arg_keys}, "request_id": "outer"}, path.name)
                    child_calls += 1
    for path in (ROOT / "runtime/scripts").glob("*.py*"):
        ast.parse(path.read_text(), filename=str(path))
    cargo = tomllib.loads((ROOT / "runtime/Cargo.toml").read_text())
    pins = load_json(ROOT / "runtime/SOURCE_PINS.json")
    assert pins["status"] == "source_reviewed_uncompiled"
    assert not pins["verification"]["rust_compiled"] and not pins["verification"]["rust_executed"]
    for name in ("monty-pool", "monty-types"):
        assert cargo["dependencies"][name] == pins["dependencies"][name] == "=1.7.0"
    assert cargo["package"]["rust-version"] == pins["upstream"]["declared_rust_version"]
    main_path = ROOT / "runtime/src/main.rs"
    includes = re.findall(r'include_str!\("([^"]+)"\)', main_path.read_text())
    assert includes
    for inc in includes:
        assert (main_path.parent / inc).is_file(), inc
    return {
        "json_files_parsed": len(json_paths), "schemas_checked": 2, "manifest_entries_verified": len(entries),
        "records_validated": len(records), "record_kinds": 6,
        "exact_references_resolved": ref_count, "observation_hashes_checked": len(observations),
        "negative_schema_probes": 3, "batch_fixture_operations": len(batch["operations"]),
        "guest_examples_parsed": len(example_paths), "guest_direct_calls_bound": direct_calls,
        "guest_batch_child_calls_bound": child_calls, "declared_host_functions": len(signatures),
        "runtime_include_paths_checked": len(includes), "rust_compiled": False,
        "cargo_available": shutil.which("cargo") is not None, "rustc_available": shutil.which("rustc") is not None,
    }


class SyntheticHost:
    """Response fixtures only: no SQLite, production domain checks, or external actions."""
    def __init__(self, signatures):
        self.signatures = signatures
        self.receipts = {}
        self.replays = 0
        self.claim_mode = "present"
        self.status = "current"
        self.context_error = False
        self.expire_during_context = False
        self.context_reads = 0
        self.calls = []

    def ok(self, value, receipt=None):
        return {"ok": True, "value": deepcopy(value), "receipt": receipt}

    def error(self, code):
        return {"ok": False, "error": {"code": code, "message": "Synthetic failure", "retryable": False, "details": {}}, "receipt": None}

    def mutate(self, name, arguments, value):
        key = arguments["request_id"]
        fingerprint = json.dumps([name, arguments], sort_keys=True, separators=(",", ":"))
        if key in self.receipts:
            old_hash, old_result = self.receipts[key]
            assert old_hash == fingerprint, "Synthetic key mismatch"
            self.replays += 1
            result = deepcopy(old_result)
            result["receipt"]["replayed"] = True
            return result
        result = self.ok(value, {"request_id": key, "operation": name, "replayed": False, "changed": True, "commit_seq": len(self.receipts) + 1})
        self.receipts[key] = (fingerprint, deepcopy(result))
        return result

    def create_item(self, **kwargs):
        bind(self.signatures["create_item"], [], kwargs, "synthetic create")
        kind = kwargs["kind"]
        ident = "obs_synthetic" if kind == "observation" else "asm_synthetic"
        item = {"id": ident, "vault_id": "vault_example", "revision": 1, "kind": kind, "body": kwargs["body"], "fields": kwargs["fields"]}
        return self.mutate("create_item", kwargs, {"item": item, "ref": {"vault_id": "vault_example", "id": ident, "revision": 1}, "created": True, "matched_by": "new"})

    def claim_next_task(self, **kwargs):
        bind(self.signatures["claim_next_task"], [], kwargs, "synthetic claim")
        if self.expire_during_context:
            assert kwargs["task_ref"] == {"vault_id": "vault_example", "id": "tsk_investigate", "revision": 1}
        if self.claim_mode == "error":
            return self.error("BUSY")
        value = None if self.claim_mode == "empty" else {"task": {"id": "tsk_investigate"}, "task_ref": {"vault_id": "vault_example", "id": "tsk_investigate", "revision": 2}, "goal_ref": {"vault_id": "vault_example", "id": "gol_error", "revision": 1}, "attempt_id": "attempt_synthetic", "token": "synthetic-not-live", "expires_at": "2026-12-05T18:10:00Z", "guidance_revision": 1}
        return self.mutate("claim_next_task", kwargs, value)

    def get_claim_status(self, task_id, attempt_id):
        assert task_id == "tsk_investigate" and attempt_id == "attempt_synthetic"
        if self.status == "error":
            return self.error("NOT_FOUND")
        return self.ok({"status": self.status, "owned_by_caller": True, "expires_at": "2026-12-05T18:10:00Z", "checked_at": "2026-12-05T18:01:00Z", "goal_state": "active"})

    def get_context(self, item_id, **kwargs):
        self.context_reads += 1
        if self.context_error:
            return self.error("BUDGET_EXCEEDED")
        if self.expire_during_context:
            self.status = "expired"
        return self.ok({"subject_ref": {"vault_id": "vault_example", "id": item_id, "revision": 1}, "guidance": {"body": "Synthetic guidance", "revision": 1}, "items": [], "snapshot_seq": 10, "included_refs": [], "omissions": [], "next_due": None, "budget_bytes": 128})

    def get_checkpoint(self, consumer, **kwargs):
        assert consumer == "fixture-inbox"
        return self.ok({"version": 1, "cursor": "synthetic-cursor"})

    def changes(self, subscription, **kwargs):
        assert subscription == "fixture-inbox" and kwargs["cursor"] == "synthetic-cursor"
        return self.ok({"items": [], "next_cursor": None, "checkpoint_cursor": "synthetic-next", "truncated": False, "high_water": 12, "scanned_through": 12, "complete": True, "subscription": subscription})

    def list_reviews(self, **kwargs):
        assert kwargs["concern_id"] == "con_errors"
        return self.ok({"items": [], "next_cursor": None, "truncated": False})

    def apply_batch(self, operations, **kwargs):
        check_batch(operations, self.signatures)
        assert [x["op"] for x in operations] == ["create_item", "create_item", "record_review"]
        assert operations[1]["args"]["fields"]["goal_id"] == {"$result": "goal", "path": ["item", "id"]}
        assert operations[2]["args"]["review"]["goal_refs"] == [{"$result": "goal", "path": ["ref"]}]
        return self.mutate("apply_batch", {"operations": operations, **kwargs}, {"synthetic_operation_count": len(operations)})


def guest_checks(binary_path):
    from importlib.metadata import version
    from pydantic_monty import ExternalModule, Monty
    versions = {name: version(name) for name in ("pydantic-monty", "pydantic-monty-client", "pydantic-monty-runtime")}
    assert set(versions.values()) == {"1.7.0"}, versions
    host = SyntheticHost(function_signatures())
    module = ExternalModule({name: getattr(host, name) for name in ("create_item", "claim_next_task", "get_claim_status", "get_context", "get_checkpoint", "changes", "list_reviews", "apply_batch")}, stubs=(ROOT / "contracts/context_api.pyi").read_text())
    results = []
    with Monty(binary_path=binary_path, request_timeout=5.0) as pool:
        def run(name, args):
            with pool.checkout(type_check=True, type_check_stubs="from typing import Any\nargs: dict[str, Any]\n", external_modules={"ctx": module}, limits={"max_memory": 64000000, "max_feed_duration_secs": 2.0, "max_suspensions": 100}) as session:
                result = session.feed_run((ROOT / "examples" / name).read_text(), inputs={"args": args})
            results.append(name)
            return result
        worker_args = {"capabilities": ["repo.read"], "request_id": "fixture-poll-1"}
        first = run("worker_next.py", worker_args)
        assert first["executable"] and first["status"]["value"]["status"] == "current"
        host.status = "replaced"
        replay = run("worker_next.py", worker_args)
        assert not replay["executable"] and replay["recovery_required"] and "context" not in replay
        assert replay["claim"]["receipt"]["replayed"] and replay["claim"]["value"] == first["claim"]["value"]
        host.status = "current"; host.claim_mode = "empty"
        empty = run("worker_next.py", {**worker_args, "request_id": "fixture-empty"})
        assert not empty["executable"] and empty["claim"]["value"] is None
        host.claim_mode = "present"; host.context_error = True
        failed_context = run("worker_next.py", {**worker_args, "request_id": "fixture-context-error"})
        assert not failed_context["executable"] and failed_context["recovery_required"] and failed_context["claim"]["ok"]
        host.context_error = False; host.status = "error"
        failed_status = run("worker_next.py", {**worker_args, "request_id": "fixture-status-error"})
        assert not failed_status["executable"] and failed_status["recovery_required"]
        host.status = "current"
        host.expire_during_context = True
        expired = run("worker_next.py", {**worker_args, "request_id": "fixture-expired-after-read",
                                       "task_ref": {"vault_id": "vault_example", "id": "tsk_investigate", "revision": 1}})
        assert not expired["executable"] and expired["recovery_required"] and expired["claim"]["ok"]
        assert expired["status"]["value"]["status"] == "expired" and "context" not in expired
        host.expire_during_context = False
        host.status = "current"; host.claim_mode = "error"
        failed_claim = run("worker_next.py", {**worker_args, "request_id": "fixture-claim-error"})
        assert not failed_claim["executable"] and not failed_claim["claim"]["ok"]
        host.claim_mode = "present"
        capture_args = {"title": "Synthetic evidence", "captured_text": "Captured fixture text", "provenance": {"capture_key": "fixture-input"}, "request_id": "fixture-capture"}
        captured = run("capture.py", capture_args)
        captured_retry = run("capture.py", capture_args)
        assert captured["value"]["ref"] == captured_retry["value"]["ref"] and captured_retry["receipt"]["replayed"]
        basis = [{"vault_id": "vault_example", "id": "obs_error", "revision": 1}]
        assessment_args = {"title": "Synthetic interpretation", "interpretation": "Hypothesis only.", "basis": basis, "request_id": "fixture-assessment"}
        assessment = run("assessment.py", assessment_args)
        assessment_retry = run("assessment.py", assessment_args)
        assert assessment["value"]["item"]["fields"]["basis"] == basis and assessment_retry["receipt"]["replayed"]
        inbox = run("planner_inbox.py", {"consumer": "fixture-inbox", "filters": {"kind": "observation"}, "processor_version": "fixture-v1", "concern_id": "con_errors"})
        assert inbox["changes"]["value"]["checkpoint_cursor"] == "synthetic-next"
        assert inbox["changes"]["value"]["next_cursor"] is None
        assert "prior_reviews" in inbox and "context" in inbox
        plan_args = {"goal_title": "Synthetic goal", "goal_body": "Outcome and acceptance.", "task_title": "Synthetic task", "task_body": "Action and result.", "concern_ref": {"vault_id": "vault_example", "id": "con_errors", "revision": 1}, "basis": basis, "work_key": "fixture-work-key", "capabilities": ["repo.read"], "rationale": "Fixture reasoning.", "request_id": "fixture-plan"}
        planned = run("plan_goal.py", plan_args)
        planned_retry = run("plan_goal.py", plan_args)
        assert planned["value"]["synthetic_operation_count"] == 3 and planned_retry["receipt"]["replayed"]
    return {"versions": versions, "fresh_sessions": len(results), "distinct_scripts": len(set(results)), "worker_branches": 7, "synthetic_mutation_replays": host.replays, "scope": "Actual Monty interpreter; synthetic host responses only. Not Rust/SQLite/domain integration."}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--guest", action="store_true")
    parser.add_argument("--binary-path")
    parser.add_argument("--monty-deps", help="Optional directory containing separately installed Monty Python client packages.")
    args = parser.parse_args()
    if args.monty_deps:
        sys.path.insert(0, str(Path(args.monty_deps).resolve()))
    result = {"static": static_checks()}
    if args.guest:
        result["guest"] = guest_checks(args.binary_path)
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
