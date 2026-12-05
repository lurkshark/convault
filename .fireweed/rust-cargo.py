"""Fireweed hooks for the rust-cargo recipe."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


ROOT = Path.cwd().resolve()
CARGO_METADATA = ("cargo", "metadata", "--offline", "--format-version", "1", "--no-deps")


def command_output(*args):
    result = subprocess.run(args, stdout=subprocess.PIPE, text=True)
    if result.returncode:
        for line in result.stdout.splitlines():
            try:
                message = json.loads(line)
            except json.JSONDecodeError:
                print(line, file=sys.stderr)
                continue
            if isinstance(message, dict) and message.get("reason") == "compiler-message":
                print(message["message"].get("rendered") or line, file=sys.stderr, end="")
        result.check_returncode()
    return result.stdout


def workspace_packages():
    metadata = json.loads(command_output(*CARGO_METADATA))
    return {Path(package["manifest_path"]).resolve().parent: package
            for package in metadata["packages"]}


def run_evals(module_dir, report):
    package = workspace_packages()[module_dir.resolve()]
    # An absolute JUnit path gives concurrent hooks independent reports.
    # Keep nextest's other run data in the same per-invocation directory.
    with tempfile.TemporaryDirectory(prefix="fireweed-nextest-", dir=report.parent) as temporary:
        config = Path(temporary) / "nextest.toml"
        config.write_text(
            "nextest-version = \"0.9.150\"\n"
            f"store.dir = {json.dumps(temporary, ensure_ascii=False)}\n"
            "[profile.fireweed]\n"
            "retries = 0\n"
            "fail-fast = false\n"
            "[profile.fireweed.junit]\n"
            f"path = {json.dumps(str(report), ensure_ascii=False)}\n"
            'report-skipped = "ignored"\n',
            encoding="utf-8",
        )
        return subprocess.run([
            "cargo", "nextest", "run", "--config-file", str(config),
            "--profile", "fireweed", "--offline", "--package", package["name"],
            "--no-tests=pass", "-E", "kind(test)",
        ]).returncode


def test_sources(executable):
    # Cargo emits a sibling Make-style dep-info file for each test executable.
    # Its first rule lists the files compiled into that particular test crate.
    with executable.with_suffix(".d").open(encoding="utf-8") as dep_info:
        _, separator, prerequisites = dep_info.readline().partition(": ")
        if not separator:
            raise ValueError(f"cannot read dependencies for {executable}")
    return {
        (ROOT / filename.replace(r"\ ", " ")).resolve()
        for filename in re.findall(r"(?:\\ |[^ \n])+", prerequisites)
    }


def check_boundaries():
    fireweed = os.environ.get("FIREWEED_BIN") or "fireweed"
    graph = json.loads(command_output(fireweed, "modules", "--json"))["data"]
    modules = {(ROOT / module["dir"]).resolve(): module for module in graph}
    packages = workspace_packages()
    by_package_id = {}
    violations = set()
    for directory, module in modules.items():
        package = packages.get(directory)
        if package is None:
            raise ValueError(f"no Cargo workspace package in {module['dir']}")
        by_package_id[package["id"]] = directory
        for dependency in package["dependencies"]:
            if dependency.get("path") is None:
                continue
            target = modules.get(Path(dependency["path"]).resolve())
            if target and target["name"] not in module["depends_on"]:
                violations.add(f"{module['name']}: undeclared dependency on {target['name']} in Cargo.toml")

    messages = command_output(
        "cargo", "test", "--offline", "--workspace", "--tests", "--no-run",
        "--message-format=json",
    )
    for line in messages.splitlines():
        artifact = json.loads(line)
        if artifact["reason"] != "compiler-artifact" or artifact["target"]["kind"] != ["test"]:
            continue
        directory = by_package_id.get(artifact["package_id"])
        if directory is None:
            continue
        module = modules[directory]
        eval_dir = directory / "tests"
        for source in test_sources(Path(artifact["executable"])):
            if source.is_relative_to(eval_dir):
                continue
            if source.is_relative_to(ROOT):
                owner = next((other for path, other in modules.items()
                              if source.is_relative_to(path)), None)
                if owner and owner != module and owner["name"] not in module["depends_on"]:
                    violations.add(
                        f"{module['name']}: undeclared dependency on {owner['name']} "
                        f"through eval source {source.relative_to(ROOT)}"
                    )
                else:
                    violations.add(
                        f"{module['name']}: eval loads {source.relative_to(ROOT)} "
                        "outside tests/ and bypasses the retained interface"
                    )
            else:
                violations.add(
                    f"{module['name']}: eval loads source outside the workspace "
                    "and bypasses the retained interface"
                )
    for violation in sorted(violations):
        print(violation)
    return int(bool(violations))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    subcommands = parser.add_subparsers(dest="hook", required=True)
    eval_parser = subcommands.add_parser("eval")
    eval_parser.add_argument("module_dir", type=Path)
    eval_parser.add_argument("report", type=Path)
    subcommands.add_parser("boundaries")
    subcommands.add_parser("setup")
    args = parser.parse_args()
    try:
        if args.hook == "eval":
            return run_evals(args.module_dir, args.report.resolve())
        if args.hook == "boundaries":
            return check_boundaries()
        subprocess.run(["cargo", "nextest", "--version"], check=True)
        subprocess.run(["cargo", "fetch", "--offline"], check=True)
        return 0
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        print(f"rust-cargo {args.hook}: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
