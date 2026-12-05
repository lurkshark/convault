#!/usr/bin/env python3
"""Executed integration spike for pydantic-monty 1.7.0.

This is a real Monty runtime test with a tiny in-memory host fixture. It is
independent of vault_core.py and does not claim to test persistent vault storage.
Install pydantic-monty==1.7.0, then run this script. A --target installation also
needs --binary-path pointing at that target's bin/monty executable.
"""

from __future__ import annotations

import argparse
from copy import deepcopy
from datetime import datetime, timezone
from importlib.metadata import version
import json
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import sysconfig

from pydantic_monty import ExternalModule, MemoryFile, Monty, MontyRuntimeError, OSAccess


PIN = "1.7.0"
LIMITS = {
    "max_memory": 20_000_000,
    "max_feed_duration_secs": 1.0,
    "max_turn_duration_secs": 0.5,
    "max_recursion_depth": 100,
    "max_suspensions": 100,
    "max_total_sleep_secs": 0,
}
STUBS = """\
def add_observation(data: dict) -> dict: ...
def read_item(item_id: str) -> dict: ...
"""
PROCEDURE = {
    "alias": "observation_brief",
    "description": "Read one observation and return its identity and title.",
    "revision": 1,
    "api_version": "smoke-v1",
    "source": """\
import ctx
item = ctx.read_item(item_id)
{"id": item["id"], "title": item["title"], "revision": item["revision"]}
""",
}


class HostFixture:
    """Synthetic host boundary; timestamps and access events belong to the host."""

    def __init__(self) -> None:
        self.items: dict[str, dict] = {}
        self.access_events: list[dict] = []
        self.os_events: list[dict] = []
        self.print_events: list[dict] = []
        self.virtual_fs: OSAccess | None = None

    def add_observation(self, data: dict) -> dict:
        if not isinstance(data, dict) or set(data) != {"title", "body", "source_ref"}:
            raise ValueError("Expected exactly title, body, and source_ref.")
        if not all(isinstance(value, str) for value in data.values()):
            raise ValueError("All observation input values must be strings.")
        item_id = f"obs_{len(self.items) + 1}"
        now = datetime.now(timezone.utc).isoformat()
        item = {
            "id": item_id,
            "kind": "observation",
            **deepcopy(data),
            "created_at": now,
            "updated_at": now,
            "created_by": "smoke-worker",
            "revision": 1,
        }
        self.items[item_id] = item
        return deepcopy(item)

    def read_item(self, item_id: str) -> dict:
        item = self.items[item_id]
        self.access_events.append({
            "item_id": item_id,
            "item_revision": item["revision"],
            "event": "served_to_sandbox",
            "served_at": datetime.now(timezone.utc).isoformat(),
            "caller": "smoke-worker",
        })
        return deepcopy(item)

    def capture_print(self, stream: str, content: str) -> None:
        self.print_events.append({"stream": stream, "content": content})

    def module(self) -> ExternalModule:
        return ExternalModule(
            {"add_observation": self.add_observation, "read_item": self.read_item},
            stubs=STUBS,
        )

    def readonly_os(self, *, name, args, kwargs, is_async, **_future_kwargs):
        # This test uses only MemoryFile; it cannot fall back to real files.
        reads = {
            "Path.read_text", "Path.read_bytes", "Path.exists", "Path.is_file",
            "Path.is_dir", "Path.is_symlink", "Path.iterdir", "Path.scan",
            "Path.stat", "Path.resolve", "Path.absolute",
        }
        if name == "open":
            mode = args[1]
            if mode not in {"r", "rt", "rb"}:
                raise PermissionError("The virtual context view is read-only.")
        elif name not in reads:
            raise PermissionError("The virtual context view is read-only.")
        if self.virtual_fs is None:
            raise RuntimeError("Virtual view has not been initialized.")
        answer = self.virtual_fs(name=name, args=args, kwargs=kwargs, is_async=is_async)
        self.os_events.append({"operation": name, "event": "handled_in_memory"})
        return answer


def expect_runtime_error(session, code: str, expected: str, **kwargs) -> str:
    try:
        session.feed_run(code, **kwargs)
    except MontyRuntimeError as exc:
        message = exc.display(format="type-msg")
        assert expected in message, (expected, message)
        return message
    raise AssertionError(f"Expected runtime rejection: {expected}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary-path", help="Explicit path to the Monty worker executable.")
    args = parser.parse_args()
    packages = {
        name: version(name)
        for name in ("pydantic-monty", "pydantic-monty-client", "pydantic-monty-runtime")
    }
    if any(value != PIN for value in packages.values()):
        raise RuntimeError(f"This spike is pinned to {PIN}; found {packages}.")

    fixture = HostFixture()
    checks: list[dict] = []
    with Monty(
        binary_path=args.binary_path,
        request_timeout=5.0,
        max_processes=2,
    ) as pool:
        def checkout():
            return pool.checkout(
                limits=LIMITS,
                type_check=True,
                type_check_stubs="item_id: str\n",
                external_modules={"ctx": fixture.module()},
            )

        with checkout() as session:
            result = session.feed_run(
                """\
import ctx
item = ctx.add_observation({
    "title": "Synthetic log observation",
    "body": "Synthetic timeout at checkout.",
    "source_ref": "fixture://log/1"
})
print(item["id"])
{"id": item["id"], "revision": item["revision"], "created_at": item["created_at"]}
""",
                print_callback=fixture.capture_print,
            )
            assert isinstance(result, dict)
            assert result["id"] == "obs_1" and result["revision"] == 1
            datetime.fromisoformat(result["created_at"])
            assert fixture.items["obs_1"]["created_by"] == "smoke-worker"
            assert fixture.print_events == [{"stream": "stdout", "content": "obs_1\n"}]
            checks.append({"name": "host_functions_dict_exchange_metadata_and_print", "passed": True})

            original_updated_at = fixture.items["obs_1"]["updated_at"]
            returned = session.feed_run(
                'item = ctx.read_item("obs_1")\nitem["body"] = "local change"\nitem'
            )
            assert returned["body"] == "local change"
            assert fixture.items["obs_1"]["body"] == "Synthetic timeout at checkout."
            assert fixture.items["obs_1"]["updated_at"] == original_updated_at
            assert len(fixture.access_events) == 1
            assert fixture.access_events[0]["item_revision"] == 1
            checks.append({"name": "copied_values_and_host_retrieval_telemetry", "passed": True})

            before_items = deepcopy(fixture.items)
            denial = expect_runtime_error(
                session, "ctx.delete_vault()", "AttributeError", skip_type_check=True
            )
            assert fixture.items == before_items
            checks.append({"name": "unknown_operation_denied", "passed": True, "error": denial})

            denial = expect_runtime_error(
                session,
                'ctx.add_observation({"title":"x","body":"x","source_ref":"fixture://x","created_at":"forged"})',
                "ValueError",
            )
            assert fixture.items == before_items
            checks.append({"name": "host_owned_metadata_cannot_be_supplied", "passed": True, "error": denial})
            session.feed_run("local_only = 123")

        # Same host data, fresh interpreter; the saved source is executed anew.
        with checkout() as session:
            brief = session.feed_run(PROCEDURE["source"], inputs={"item_id": "obs_1"})
            assert brief == {
                "id": "obs_1", "title": "Synthetic log observation", "revision": 1,
            }
            assert len(fixture.access_events) == 2
            denial = expect_runtime_error(
                session, "local_only", "NameError", skip_type_check=True
            )
            checks.append({
                "name": "stored_source_runs_in_fresh_session", "passed": True,
                "alias": PROCEDURE["alias"], "procedure_revision": PROCEDURE["revision"],
                "result": brief, "previous_global_error": denial,
            })

        view_body = "---\ntype: Observation\ntitle: Synthetic log observation\n---\nSynthetic timeout at checkout.\n"
        fixture.virtual_fs = OSAccess([
            MemoryFile("/observations/obs_1.md", view_body, permissions=0o444)
        ])
        with checkout() as session:
            content = session.feed_run(
                'from pathlib import Path\nPath("/observations/obs_1.md").read_text()',
                os=fixture.readonly_os,
            )
            assert content == view_body
            content = session.feed_run(
                'with open("/observations/obs_1.md") as handle:\n    content = handle.read()\ncontent',
                os=fixture.readonly_os,
            )
            assert content == view_body
            assert any(e["operation"] == "Path.read_text" for e in fixture.os_events)
            checks.append({"name": "virtual_pathlib_and_open_reads", "passed": True})
            for code in (
                'Path("/observations/obs_1.md").write_text("changed")',
                'open("/observations/obs_1.md", "w")',
                'Path("/observations/obs_1.md").unlink()',
            ):
                expect_runtime_error(session, code, "PermissionError", os=fixture.readonly_os)
            assert fixture.virtual_fs.files[0].content == view_body
            checks.append({"name": "virtual_write_open_and_delete_denied", "passed": True})
            expect_runtime_error(
                session, 'Path("/etc/passwd").read_text()', "FileNotFoundError",
                os=fixture.readonly_os,
            )
            checks.append({"name": "virtual_view_has_no_host_file_fallback", "passed": True})

        # Terminal resource errors are tested on disposable sessions.
        with checkout() as session:
            denial = expect_runtime_error(session, "[0] * 10**12", "MemoryError")
            checks.append({"name": "configured_memory_limit_enforced", "passed": True, "error": denial})

    candidate = args.binary_path or shutil.which("monty")
    if candidate is None:
        path = Path(sysconfig.get_path("scripts")) / ("monty.exe" if sys.platform == "win32" else "monty")
        candidate = str(path) if path.is_file() else None
    binary_version = None
    if candidate:
        binary_version = subprocess.check_output([candidate, "--version"], text=True, timeout=5).strip()
    print(json.dumps({
        "status": "passed",
        "python": platform.python_version(),
        "platform": platform.platform(),
        "packages": packages,
        "worker_version": binary_version,
        "checks": checks,
        "check_count": len(checks),
        "host_access_events": fixture.access_events,
        "virtual_os_events": fixture.os_events,
        "captured_print": fixture.print_events,
        "limitations": [
            "Host data and procedure registration are synthetic in-memory fixtures.",
            "No persistence, transaction, lease, MCP transport, or external-action integration is tested.",
            "Access telemetry means served to sandbox, not read or understood by an LLM.",
            "These bounded smoke checks are not a comprehensive sandbox security audit.",
        ],
    }, indent=2))


if __name__ == "__main__":
    main()
