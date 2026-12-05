#!/usr/bin/env python3
"""Check proposed example syntax/stubs in real Monty with synthetic callbacks.

This is NOT integration with vault_core.py or a complete domain implementation.
It runs four source files in six fresh sessions: the Sentry planner and assessment
example each run twice. Synthetic callbacks advance a trigger revision, serve an
exact observation revision, and check exact mutation replay. These fixtures do
not validate production assessment or vault semantics. Use the installation
described in MONTY_SPIKE.md.
"""

from __future__ import annotations

import argparse
from copy import deepcopy
from importlib.metadata import version
import json
from pathlib import Path

from pydantic_monty import ExternalModule, Monty


class SyntheticHost:
    def __init__(self) -> None:
        self.receipts: dict[str, dict] = {}
        self.trigger_revision = 1
        self.triage_writes = 0
        self.trigger_reads = 0
        self.replay_count = 0
        self.last_list_cursor = None
        self.observation_reads: list[dict] = []
        self.assessment_writes = 0
        self.assessment: dict | None = None

    def mutate(self, operation: str, payload: dict, execute):
        request_id = payload["request_id"]
        fingerprint = json.dumps(
            {"operation": operation, "payload": payload},
            sort_keys=True, separators=(",", ":"),
        )
        if request_id in self.receipts:
            receipt = self.receipts[request_id]
            if receipt["fingerprint"] != fingerprint:
                raise RuntimeError("IDEMPOTENCY_CONFLICT in synthetic callback")
            self.replay_count += 1
            return deepcopy(receipt["result"])
        result = execute()
        self.receipts[request_id] = {
            "request_id": request_id,
            "operation": operation,
            "fingerprint": fingerprint,
            "result": deepcopy(result),
        }
        return deepcopy(result)

    def ingest_trigger(self, **kwargs):
        return self.mutate("ingest_trigger", kwargs, lambda: {
            "trigger": {"id": "trg_1", "revision": self.trigger_revision},
            "observation": {"id": "obs_1"},
        })

    def ensure_goal(self, **kwargs):
        return self.mutate("ensure_goal", kwargs, lambda: {
            "item": {"id": "gol_1"}, "created": True, "definition_matches": True,
        })

    def ensure_task(self, **kwargs):
        return self.mutate("ensure_task", kwargs, lambda: {
            "item": {"id": "tsk_1"}, "created": True, "definition_matches": True,
        })

    def read_item(self, item_id, revision=None):
        if item_id == "obs_1":
            # This fixture deliberately requires the explicit exact revision.
            assert revision == 1
            self.observation_reads.append({"item_id": item_id, "revision": revision})
            return {
                "id": item_id, "kind": "observation", "revision": revision,
                "title": "Synthetic checkout event",
                "body": "Synthetic event: an empty response followed by repeated retries.",
            }
        assert item_id == "trg_1"
        assert revision is None or revision == self.trigger_revision
        self.trigger_reads += 1
        return {"id": item_id, "revision": self.trigger_revision}

    def create_assessment(self, *, title, conclusion, body, basis, scope="",
                          uncertainty="", basis_note="", tags=None, request_id):
        payload = {
            "title": title, "conclusion": conclusion, "body": body, "basis": basis,
            "scope": scope, "uncertainty": uncertainty, "basis_note": basis_note,
            "tags": tags, "request_id": request_id,
        }

        def execute():
            assert basis == [{"item_id": "obs_1", "revision": 1}]
            self.assessment_writes += 1
            self.assessment = {
                "id": "asm_1", "kind": "assessment", "revision": 1,
                "title": title, "body": body, "tags": deepcopy(tags or []),
                "payload": {
                    "conclusion": conclusion, "scope": scope,
                    "uncertainty": uncertainty, "basis_note": basis_note,
                },
                "links": [
                    {
                        "relation": "based_on",
                        "target_id": ref["item_id"],
                        "target_revision": ref["revision"],
                    }
                    for ref in basis
                ],
            }
            return {"item": deepcopy(self.assessment), "created": True}

        return self.mutate("create_assessment", payload, execute)

    def get_receipt(self, request_id):
        return deepcopy(self.receipts.get(request_id))

    def record_triage(self, trigger_id, **kwargs):
        def execute():
            assert trigger_id == "trg_1"
            assert kwargs["expected_revision"] == self.trigger_revision
            self.trigger_revision += 1
            self.triage_writes += 1
            return {"id": trigger_id, "revision": self.trigger_revision}
        return self.mutate("record_triage", {"trigger_id": trigger_id, **kwargs}, execute)

    def list_items(self, **kwargs):
        self.last_list_cursor = kwargs.get("cursor")
        return {
            "items": [{"id": "tsk_1", "title": "Blocked example", "summary": "Missing evidence"}],
            "next_cursor": "next-page-fixture",
            "has_more": True,
        }

    def claim_next_task(self, **kwargs):
        return {
            "task": {"id": "tsk_1"},
            "claim": {"attempt_id": "att_1", "attempt": 1,
                      "token": "synthetic-token", "expires_at": "2026-12-04T18:10:00Z"},
            "previous_attempts": [],
        }

    def get_task_context(self, task_id, **kwargs):
        return {"task_id": task_id, "guardrails": []}

    def module(self, stubs: str) -> ExternalModule:
        names = (
            "ingest_trigger", "ensure_goal", "ensure_task", "read_item",
            "get_receipt", "record_triage", "list_items", "claim_next_task",
            "get_task_context", "create_assessment",
        )
        return ExternalModule({name: getattr(self, name) for name in names}, stubs=stubs)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary-path", help="Explicit path for a pip --target installation.")
    args = parser.parse_args()
    packages = {
        name: version(name)
        for name in ("pydantic-monty", "pydantic-monty-client", "pydantic-monty-runtime")
    }
    assert set(packages.values()) == {"1.7.0"}, packages
    root = Path(__file__).resolve().parents[1]
    stubs = (root / "contracts" / "context_api.pyi").read_text()
    host = SyntheticHost()
    outcomes = []
    assessment_results = []
    runs = [
        ("blocked_work.py", {"goal_id": "gol_1", "cursor": "input-page-fixture"}),
        ("worker_next.py", {"request_id": "poll-1", "capabilities": []}),
        ("sentry_planner.py", {"concern_id": "con_1"}),
        ("sentry_planner.py", {"concern_id": "con_1"}),
        ("assessment.py", {"observation_id": "obs_1", "observation_revision": 1,
                           "request_id": "assessment-example-1"}),
        ("assessment.py", {"observation_id": "obs_1", "observation_revision": 1,
                           "request_id": "assessment-example-1"}),
    ]
    with Monty(binary_path=args.binary_path, request_timeout=5.0) as pool:
        for name, inputs in runs:
            prints = []
            with pool.checkout(
                type_check=True,
                type_check_stubs="from typing import Any\nargs: dict[str, Any]\n",
                external_modules={"context": host.module(stubs)},
                limits={
                    "max_memory": 64_000_000,
                    "max_feed_duration_secs": 2.0,
                    "max_suspensions": 100,
                },
            ) as session:
                result = session.feed_run(
                    (root / "examples" / name).read_text(),
                    inputs={"args": inputs},
                    print_callback=lambda stream, text: prints.append({"stream": stream, "text": text}),
                )
            if name == "blocked_work.py":
                assert host.last_list_cursor == "input-page-fixture"
                assert result["has_more"] and result["next_cursor"] == "next-page-fixture"
            elif name == "worker_next.py":
                assert result["status"] == "claimed"
                assert result["context"]["task_id"] == "tsk_1"
            elif name == "assessment.py":
                assert result["item"]["kind"] == "assessment"
                assert result["item"]["links"] == [
                    {"relation": "based_on", "target_id": "obs_1", "target_revision": 1},
                ]
                assert "basis" not in result["item"]
                assert result["item"]["payload"]["conclusion"] == (
                    "The captured event is consistent with a retry-path defect."
                )
                assert result["item"]["payload"]["uncertainty"]
                assert prints == []
                assessment_results.append(deepcopy(result))
            else:
                assert result is None
                assert prints == [{
                    "stream": "stdout", "text": "{'goal_id': 'gol_1', 'task_id': 'tsk_1'}\n",
                }]
            outcomes.append({"example": name, "status": "passed", "result": result, "stdout": prints})

    # The second planner call sees the triage receipt instead of rebuilding its
    # earlier decision with revision 2 under the same request ID.
    assert host.trigger_revision == 2
    assert host.triage_writes == 1
    assert host.trigger_reads == 0
    assert len(assessment_results) == 2
    assert assessment_results[0] == assessment_results[1]
    assert host.assessment_writes == 1
    assert host.observation_reads == [
        {"item_id": "obs_1", "revision": 1},
        {"item_id": "obs_1", "revision": 1},
    ]
    assert host.replay_count == 4
    print(json.dumps({
        "status": "passed",
        "example_count": len({name for name, _ in runs}),
        "invocation_count": len(outcomes),
        "packages": packages,
        "synthetic_trigger_revision": host.trigger_revision,
        "synthetic_triage_writes": host.triage_writes,
        "synthetic_assessment_writes": host.assessment_writes,
        "synthetic_observation_reads": host.observation_reads,
        "assessment_replay_preserved_conclusion_and_basis": True,
        "synthetic_mutation_replays": host.replay_count,
        "outcomes": outcomes,
        "scope": "Real Monty and packaged stubs; synthetic callbacks, not full domain integration.",
    }, indent=2))


if __name__ == "__main__":
    main()
