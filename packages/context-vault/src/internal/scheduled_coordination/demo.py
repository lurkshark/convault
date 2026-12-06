"""Exercise the external coordination recipe with a real CLI and synthetic inputs."""
import argparse
from contextlib import contextmanager
from datetime import datetime, timedelta, timezone
import fcntl
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory


START = datetime(2030, 1, 1, tzinfo=timezone.utc)
PHASES = ("initial", "resume", "catch-up", "time-only")
SOURCE_CURSOR = "fixture-source-cursor-1"
PLAN = Path(__file__).resolve().parents[5] / "handoff/examples/plan_goal.py"
BLOCKER = (
    "Reason: No worker can inspect both service and client traces.\n"
    "Unblock when: A worker with both capabilities is allocated.\n"
    "Recheck: On a profile change or during periodic review."
)


def instant(seconds):
    return (START + timedelta(seconds=seconds)).isoformat().replace("+00:00", "Z")


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def save_json(path, value):
    staged = path.with_suffix(".tmp")
    with staged.open("w", encoding="utf-8") as output:
        json.dump(value, output)
        output.flush()
        os.fsync(output.fileno())
    staged.replace(path)


@contextmanager
def planning_lock(path):
    with path.open("a", encoding="utf-8") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            yield False
        else:
            yield True


class Vault:
    def __init__(self, cv, root):
        self.cv = cv
        self.path = root / "vault"
        self.seconds = 0

    def cli(self, command, drop_reply=False):
        environment = {**os.environ, "CV_TEST_NOW": instant(self.seconds)}
        if "MONTY_BINARY" not in environment and not self.cv.with_name("monty").is_file():
            worker = shutil.which("monty")
            if worker:
                environment["MONTY_BINARY"] = str(Path(worker).resolve())
        result = subprocess.run(
            [self.cv, *command, "--vault", self.path],
            capture_output=True, text=True, timeout=20,
            env=environment,
        )
        assert result.returncode == 0, (command[:2], result.stderr, result.stdout)
        # The fixture loses the whole response after cv exits successfully.
        if not drop_reply:
            return json.loads(result.stdout)

    def guest(self, args, *, alias=None, program=None, call=None,
              actor="coordinator", grants="read,work", drop_reply=False):
        with TemporaryDirectory() as directory:
            data = Path(directory) / "args.json"
            save_json(data, args)
            if alias:
                command = ["run", alias]
            else:
                if call:
                    program = Path(directory) / "call.py"
                    bindings = ", ".join(f"{key}=args[{key!r}]" for key in args)
                    program.write_text(f"import ctx\nctx.{call}({bindings})\n", encoding="utf-8")
                command = ["exec", "--file", program]
            report = self.cli(
                [*command, "--args", data, "--actor", actor, "--allow", grants], drop_reply,
            )
        if report is not None:
            assert report["status"] == "completed", report.get("error")
        return report

    def call(self, operation, args=None, **options):
        reply = self.guest(args or {}, call=operation, **options)["value"]
        assert reply["ok"], (operation, reply.get("error"))
        return reply["value"]

    def create(self, kind, name, body, fields, **extra):
        grant = "policy" if kind in {"source", "concern"} else "work"
        return self.call("create_item", dict(
            kind=kind, title=name, body=body, fields=fields, request_id=f"create-{name}", **extra,
        ), grants=grant)["ref"]

    def context(self, ref):
        return self.call("get_context", {"item_id": ref["id"]}, grants="read")

    def transition(self, ref, target, note, *, revoke=False):
        outcome = self.call("set_state", dict(
            item_id=ref["id"], expected_revision=ref["revision"], state=target, note=note,
            revoke_claim=revoke, request_id=f"{target}-{ref['id']}",
        ))
        assert outcome["item"]["state"] == target
        return outcome["ref"]


def task(vault, goal, name, intent, capabilities, *, priority=1, **fields):
    return vault.create("task", name, intent, dict(
        goal_id=goal["id"], basis=[], dependencies=[], required_capabilities=capabilities,
        priority=priority, **fields,
    ), work_key=name)


def review(concern, inputs, decision, rationale, **extra):
    return dict(concern_ref=concern, input_refs=inputs, decision=decision, rationale=rationale,
                goal_refs=[], supersedes_review_ids=[]) | extra


def scan(vault, source, outcome, description, evidence=(), *, purpose="routine", **extra):
    vault.call("record_scan", dict(report=dict(
        source_ref=source, stream="updates", purpose=purpose, parameters={},
        outcome=outcome, coverage=description, observation_refs=list(evidence), **extra,
    ), request_id=f"scan-{purpose}-{outcome}"))


def setup(vault, config):
    vault.cli(["init"])
    fields = {"scope": {}, "capability_hints": []}
    original = vault.create("source", "original", "Original synthetic intake.", fields)
    routine = vault.create("source", "routine", "Read the synthetic provider.", fields)
    concerns = {name: vault.create("concern", name, body, {"source_ids": [routine["id"]], "scope": {}})
                for name, body in [
                    ("incident-review", "Investigate failed validations."),
                    ("time-review", "Check for evidence at the next review boundary."),
                    ("background-review", "Look for standing maintenance needs."),
                ]}
    evidence = [vault.create("observation", name, body,
                             {"source_ref": original, "capture_key": name})
                for name, body in [
                    ("incident-input", "The validation has started failing."),
                    ("heartbeat", "The provider heartbeat is normal."),
                    ("later-heartbeat", "A direct check confirms the provider is still responding."),
                ]]
    goal_bodies = {
        "external": "Accept a direct provider receipt confirming delivery.",
        "follow-up": "Accept a diagnosis supported by both service and client traces.",
        "timed-goal": "Run the check at its explicitly scheduled time.",
    }
    goals = {name: vault.create("goal", name, body, {"basis": [], "concern_refs": []}, work_key=name)
             for name, body in goal_bodies.items()}
    due = instant((len(PHASES) - 1) * config["cadence_seconds"])
    tasks = {
        "external": task(vault, goals["external"], "external-delivery", "Deliver if pending.", ["deliver"]),
        "timed": task(vault, goals["timed-goal"], "timed", "Check after the delay.", ["verify"],
                      not_before=due),
    }
    prior = task(vault, goals["follow-up"], "prior", "Inspect the obsolete log.", ["verify"])
    vault.transition(prior, "cancelled", "The log was retired before inspection.")
    reminder = vault.call("record_review", dict(
        review=review(concerns["time-review"], [], "defer", "Wait for the scheduled boundary.",
                      review_after=due), request_id="defer-time-review",
    ))
    return {
        "source": routine,
        "stream": {"source_id": routine["id"], "stream": "updates", "parameters": {}},
        "subscription": {"consumer": "scheduled", "processor_version": "1",
                         "filters": {"kind": "observation", "source_id": routine["id"]}},
        "concerns": concerns, "evidence": evidence, "goals": goals, "tasks": tasks,
        "reminder": reminder["review_id"],
    }


class Cycle:
    def __init__(self, vault, root, fixture, config, tick):
        self.vault = vault
        self.root = root
        self.fixture = fixture
        self.config = config
        self.state_path = root / "runner.json"
        self.started = 0
        self.rounds = 0
        self.cycle_start = tick * config["cadence_seconds"]
        self.vault.seconds = self.cycle_start

    def save(self):
        save_json(self.state_path, self.state)

    def brief(self, sections, **args):
        run = self.vault.guest(dict(sections=sections, **args), alias="coordinator.brief", grants="read")
        value = run["value"]
        assert run["receipts"] == [] and value["ok"] and value["consistency"] == "independent_reads"
        assert '"token"' not in json.dumps(value)
        return value

    def sweep(self):
        cursors = self.state["sweep"]
        limit = self.config["sweep_batch_size"]
        page = self.brief(["goals", "concerns", "due_reviews"],
                          goal_cursor=cursors["goals"], concern_cursor=cursors["concerns"],
                          goal_limit=limit, concern_limit=limit,
                          profiles=self.config["profiles"], due_before=instant(self.vault.seconds))
        for section in ("goals", "concerns"):
            for item in page[section]["items"]:
                assert "error" not in item, item
                if section == "goals":
                    assert item["task_totals"]["total"] >= len(item["tasks"])
                self.state["seen"][section] = sorted(set(self.state["seen"][section]) | {item["title"]})
            cursors[section] = page[section]["next_cursor"]
        self.save()
        return page

    def source_report(self):
        source = self.brief(["sources"], streams=[self.fixture["stream"]])["sources"]["items"][0]
        latest, complete = source["latest_scan"], source["latest_complete"]
        assert source["cursor"] == SOURCE_CURSOR and complete["coverage"] == "baseline"
        assert complete["definition_compatible"]
        return {
            "stream": "updates", "latest": latest["outcome"], "checked_at": latest["recorded_at"],
            "last_complete": complete["coverage"], "last_complete_at": complete["recorded_at"],
            "limitation": latest["coverage"],
        }

    def consume(self):
        args = self.fixture["subscription"]
        if self.state["ack"]:
            self.acknowledge()
        checkpoint = self.vault.call("get_checkpoint", args, grants="read")
        page = self.vault.call("changes", dict(
            subscription=args["consumer"], filters=args["filters"], cursor=checkpoint["cursor"],
            limit=self.config["feed_page_size"],
        ), grants="read")
        pending = self.state["feed"]
        if pending:
            # Reopen from the unadvanced checkpoint and recover the original page.
            arrivals = [item for item in page["items"] if item["seq"] <= pending["scanned_through"]]
            assert arrivals == pending["items"]
        else:
            pending = page
            self.state["feed"] = pending
            self.save()

        fresh = 0
        plan = None
        replayed = False
        for event in pending["items"]:
            assert event["subject_type"] == "source_observation"
            assert event["source_ref"] == self.fixture["source"]
            handled = event["seq"] in self.state["disposed"]
            if not handled and fresh == self.config["max_feed_dispositions_per_cycle"]:
                break
            ref = event["observation_ref"]
            if ref == self.fixture["evidence"][0]:
                plan, replayed = self.plan_incident(ref)
                assert replayed or not handled
            elif not handled:
                assert ref in self.fixture["evidence"][1:]
                self.vault.call("record_review", dict(
                    review=review(self.fixture["concerns"]["incident-review"], [ref], "no_action",
                                  "A healthy heartbeat adds no work."),
                    request_id=f"disposition-heartbeat-{event['seq']}",
                ))
            if not handled:
                fresh += 1
                self.state["disposed"].append(event["seq"])
                self.save()
        retry_page = any(event["seq"] not in self.state["disposed"] for event in pending["items"])
        if not retry_page:
            # This feed issues the same checkpoint cursor for an unchanged position.
            if pending["scanned_through"] > 0 and pending["checkpoint_cursor"] != checkpoint["cursor"]:
                self.state["ack"] = dict(
                    args, expected_version=checkpoint["version"], cursor=pending["checkpoint_cursor"],
                    request_id=f"ack-intake-{checkpoint['version']}",
                )
                self.save()
                self.acknowledge()
            else:
                self.state["feed"] = None
                self.save()
        version = self.vault.call("get_checkpoint", args, grants="read")["version"]
        return plan, {"events": len(pending["items"]), "replayed_plan": replayed,
                      "checkpoint_version": version, "remaining_in_page": retry_page,
                      "more_feed_scope": retry_page or pending["scanned_through"] < page["high_water"],
                      "semantic_high_water": page["high_water"]}

    def acknowledge(self):
        self.vault.call("put_checkpoint", self.state["ack"])
        self.state["ack"] = self.state["feed"] = None
        self.state["disposed"] = []
        self.save()

    def plan_incident(self, evidence):
        concern = self.fixture["concerns"]["incident-review"]
        self.vault.context(concern)
        args = dict(goal_title="incident", goal_body="Accept evidence that validation passes.",
                    concern_ref=concern, basis=[evidence], work_key="incident:validate",
                    task_title="verify", task_body="Validate the reported failure.",
                    capabilities=["verify"], rationale="The new Source association warrants validation.",
                    request_id="plan-incident")
        if self.state["plan"]:
            assert args == self.state["plan"]
        else:
            self.state["plan"] = args
            self.save()
        run = self.vault.guest(args, program=PLAN)
        plan = run["value"]
        assert plan["ok"], plan.get("error")
        self.state["plan_receipt"] = plan["receipt"]
        refs = [entry["ref"] for entry in plan["value"]["results"][:2]]
        if plan["receipt"]["replayed"]:
            goal = self.vault.call("lookup_work", {"kind": "goal", "work_key": args["work_key"]})
            tasks = self.vault.call("list_items", {"filters": {"goal_id": refs[0]["id"]}})["items"]
            assert goal["ref"]["id"] == refs[0]["id"] and len(tasks) == 1
        return refs, plan["receipt"]["replayed"]

    def peek(self, goal, profile):
        return self.vault.call("peek_next_task", dict(
            goal_id=goal["id"], capabilities=profile["capabilities"], summary=True,
        ), grants="read")["candidate"]

    def plan_unmet(self):
        goal = self.fixture["goals"]["follow-up"]
        ctx = self.vault.context(goal)
        assert ctx["task_totals"]["unfinished"] == 0 and ctx["task_totals"]["cancelled"] == 1
        assert ctx["items"][0]["state"] == "active"
        next_task = task(self.vault, goal, "joint-investigation", "Compare the two current traces.",
                         ["backend", "frontend"])
        for profile in self.config["profiles"]:
            assert self.peek(goal, profile) is None
        self.vault.transition(next_task, "blocked", BLOCKER)
        latest, = [item for item in self.vault.context(goal)["tasks"] if item["state"] == "blocked"]
        assert latest["blocker"]["text"] == BLOCKER
        return latest["blocker"]["text"]

    def poll(self, actor, goal, expected, request_id, *, lose_reply=False):
        if self.vault.seconds >= self.cycle_start + self.config["max_cycle_seconds"]:
            return "deadline"
        if self.started >= self.config["max_tasks_started_per_cycle"]:
            return "start budget"
        if len(self.state["polls"]) >= self.config["max_concurrent_workers"]:
            return "capacity"
        profile, = [profile for profile in self.config["profiles"] if profile["name"] == actor]
        candidate = self.peek(goal, profile)
        assert candidate and candidate["task_ref"] == expected, candidate
        details, = [task for task in self.vault.context(goal)["tasks"] if task["task_ref"] == expected]
        if details["attempt_count"] >= self.config["max_automatic_attempts_per_task"]:
            return "attempt budget"
        args = {"capabilities": profile["capabilities"], "request_id": request_id,
                "task_ref": expected}
        self.state["polls"][actor] = {"operation": "worker.next", "args": args}
        self.save()
        self.started += 1
        result = self.vault.guest(args, alias="worker.next", actor=actor, drop_reply=lose_reply)
        if not lose_reply:
            return self.claim_result(actor, result, replay=False)

    def claim_result(self, actor, result, *, replay):
        value = result["value"]
        assert value["executable"], f"{actor} received no executable work"
        assert value["status"]["value"]["owned_by_caller"], f"{actor} has no live ownership"
        claim = value["claim"]["value"]
        assert claim["task_ref"]["id"] == self.state["polls"][actor]["args"]["task_ref"]["id"]
        receipt = value["claim"]["receipt"]
        assert receipt["replayed"] == replay
        self.state["polls"][actor]["receipt"] = receipt
        self.save()
        return claim

    def finish(self, goal, ref, fact):
        ctx = self.vault.context(goal)
        assert ctx["items"][0]["state"] == "active" and ctx["task_totals"]["unfinished"] == 0
        assert self.vault.call("get_item", {"item_id": ref["id"], "revision": ref["revision"]})[
            "item"]["body"] == fact
        done = self.vault.call("finish_goal", dict(
            goal_id=goal["id"], expected_revision=ctx["subject_ref"]["revision"],
            expected_guidance_revision=ctx["guidance"]["revision"], result_refs=[ref],
            completion_note=fact, request_id=f"finish-{ctx['items'][0]['title']}",
        ))
        assert done["item"]["state"] == "done" and done["item"]["fields"]["result_refs"] == [ref]

    def verify_and_review(self, goal, planned):
        claim = self.poll("verifier", goal, planned, "verify-poll")
        fact = "Synthetic validation passes against the recovered fixture."
        ref = self.vault.create("observation", "validation", fact, {"capture_key": "validation"})
        completed = self.vault.call("complete_task", dict(
            task_id=claim["task_ref"]["id"], attempt_id=claim["attempt_id"], token=claim["token"],
            expected_revision=claim["task_ref"]["revision"], result_refs=[ref], result_note=fact,
            request_id="verify-result",
        ), actor="verifier")
        assert completed["item"]["state"] == "done"
        self.close_allocation("verifier")
        assert self.rounds < self.config["max_followup_rounds"]
        self.rounds += 1
        context = self.vault.context(goal)
        assert context["task_totals"]["done"] == 1
        assert context["tasks"][0]["result_refs"] == [ref]
        self.finish(goal, ref, fact)

    def close_allocation(self, actor):
        poll = self.state["polls"].pop(actor)
        self.state["claim_receipts"].append({"actor": actor, **poll})
        self.save()

    def recover_external(self):
        poll = self.state["polls"]["delivery"]
        # Receipt inspection itself cannot create a new claim, even if the
        # original poll never committed.
        recorded = self.vault.call("get_receipt", {"request_id": poll["args"]["request_id"]},
                                   actor="delivery")
        result = self.vault.guest(poll["args"], alias=poll["operation"], actor="delivery")
        claim = self.claim_result("delivery", result, replay=True)
        assert recorded["value"]["attempt_id"] == claim["attempt_id"]
        status_args = dict(task_id=claim["task_ref"]["id"], attempt_id=claim["attempt_id"])
        live = self.vault.call("get_claim_status", status_args, actor="delivery", grants="read")
        assert live["status"] == "current" and live["owned_by_caller"]
        provider = read_json(self.root / "provider.json")
        assert provider["listing"] == []
        detail = provider["objects"]["external-delivery"]
        assert detail["status"] == "resolved" and detail["effect_ids"] == ["fixture-delivery-1"]
        fact = f"Direct lookup confirmed delivery receipt {detail['effect_ids'][0]}."
        ref = self.vault.create("observation", "direct-lookup", fact, {"capture_key": "external-resolution"})
        self.vault.transition(claim["task_ref"], "cancelled", "Direct receipt confirms delivery.", revoke=True)
        revoked = self.vault.call("get_claim_status", status_args, actor="delivery", grants="read")
        assert revoked["status"] == "revoked"
        self.finish(self.fixture["goals"]["external"], ref, fact)
        self.close_allocation("delivery")
        return {"replayed_current_claim": poll["args"]["request_id"],
                "provider_writes": len(detail["effect_ids"]), "claim_after": revoked["status"]}

    def run(self, phase):
        goals, tasks = self.fixture["goals"], self.fixture["tasks"]
        profiles = self.config["profiles"]
        with planning_lock(self.root / "planning.lock") as acquired:
            assert acquired
            self.state = read_json(self.state_path)
            occupied = len(self.state["polls"])
            sweep = self.sweep()
            due = sweep["due_reviews"]["items"]
            verifier, = [profile for profile in profiles if profile["name"] == "verifier"]
            timed = self.peek(goals["timed-goal"], verifier)
            report = {
                "tick_at": instant(self.cycle_start),
                "goals": {"created": [], "completed": [], "changed": [],
                          "waiting": ["timed-goal"], "needs_decision": ["follow-up"]},
                "tasks": {"occupied_at_start": occupied,
                          "slots_available_at_start": self.config["max_concurrent_workers"] - occupied,
                          "completed": [], "cancelled": [],
                          "blocked": ["joint-investigation"], "still_claimed": [],
                          "remaining_eligible": ["timed"] if timed else []},
                "concerns": {"due": []},
                "recovery": {},
            }
            overlap = None
            if phase == "initial":
                scan(self.vault, self.fixture["source"], "partial",
                     "One page returned before the provider stopped responding.",
                     self.fixture["evidence"][:2])
            plan, report["feed"] = self.consume()

            if phase == "initial":
                assert not timed and not due
                report["tasks"]["blocker"] = self.plan_unmet()
                goal, planned = plan
                unallocated = task(self.vault, goals["follow-up"], "unallocated",
                                   "Triage a separate trace.", ["verify"], priority=2)
                self.verify_and_review(goal, planned)
                unallocated_item = self.vault.call("get_item", {"item_id": unallocated["id"]}, grants="read")
                report["tasks"]["unallocated_task_state"] = unallocated_item["item"]["state"]
                report["goals"]["created"].append("incident")
                report["goals"]["completed"].append("incident")
                report["goals"]["changed"].append("follow-up")
                report["tasks"]["completed"].append("verify")
                assert self.poll("delivery", goals["external"], tasks["external"], "external-poll",
                                 lose_reply=True) is None
                assert self.vault.context(goals["external"])["task_totals"]["live_claims"] == 1
                self.vault.seconds += self.config["max_cycle_seconds"]
                report["tasks"]["stop"] = self.poll("delivery", goals["external"], tasks["external"],
                                                    "cutoff-poll")
                report["tasks"]["still_claimed"].append("external-delivery")
                report["goals"]["waiting"].append("external")
                report["recovery"] = {"pending_claim": "external-poll", "pending_effect": "external-delivery"}
                contender = run_child(self.vault.cv, self.root, "overlap")
                assert contender["pid"] != os.getpid()
                overlap = contender["result"]
            elif phase == "resume":
                assert occupied == 1 and not timed and not due
                assert self.vault.context(goals["external"])["task_totals"]["live_claims"] == occupied
                delivery, = [profile for profile in profiles if profile["name"] == "delivery"]
                assert self.peek(goals["external"], delivery) is None
                report["recovery"] = self.recover_external()
                report["tasks"]["cancelled"].append("external-delivery")
                report["goals"]["completed"].append("external")
            elif phase == "catch-up":
                assert occupied == 0 and not timed and not due
            elif phase == "time-only":
                assert occupied == 0 and timed["task_ref"] == tasks["timed"]
                reminder, = due
                assert reminder["review_id"] == self.fixture["reminder"]
                self.vault.call("record_review", dict(
                    review=review(self.fixture["concerns"]["time-review"], [], "no_action",
                                  "The scheduled recheck found no additional need.",
                                  supersedes_review_ids=[reminder["review_id"]]),
                    request_id="review-at-boundary",
                ))
                assert self.brief(["due_reviews"], due_before=instant(self.vault.seconds))[
                    "due_reviews"]["items"] == []
                report["concerns"]["due"] = ["time-review"]
                report["tasks"]["newly_eligible"] = "timed"
                report["goals"]["waiting"].remove("timed-goal")
                _, report["caught_up_feed"] = self.consume()

            report["sources"] = self.source_report()
            if phase == "catch-up":
                self.vault.create("observation", "unrelated", "This evidence is outside the feed filter.",
                                  {"capture_key": "unrelated"})
                end = self.vault.call("changes", {
                    "subscription": "evidence-watermark", "filters": {}, "limit": 1,
                }, grants="read")
                report["feed"]["semantic_high_water_at_end"] = end["high_water"]
            report["tasks"]["started"] = self.started
            report["followup_rounds"] = self.rounds
            report["continuations"] = {
                "feed": report["feed"]["more_feed_scope"],
                "goals": self.state["sweep"]["goals"] is not None,
                "concerns": self.state["sweep"]["concerns"] is not None,
            }
            return report, overlap


def coalesce_tick(root, scheduled_at):
    before = read_json(root / "runner.json")
    with planning_lock(root / "planning.lock") as acquired:
        assert not acquired
    assert read_json(root / "runner.json") == before
    return {"tick_at": instant(scheduled_at), "status": "coalesced", "new_claims": 0,
            "outstanding_allocations": len(before["polls"])}


def run_child(cv, root, phase):
    process = subprocess.run(
        [sys.executable, "-IB", Path(__file__).resolve(), cv, root / "config.json",
         "--fixture-child", root, phase],
        check=True, stdout=subprocess.PIPE, text=True, timeout=60,
    )
    return json.loads(process.stdout)


def demonstrate(cv, config, root):
    vault = Vault(cv, root)
    vault.seconds = -60
    fixture = setup(vault, config)
    path = root / "runner.json"
    save_json(root / "config.json", config)
    save_json(root / "fixture.json", fixture)
    save_json(path, {"sweep": {"goals": None, "concerns": None},
                     "seen": {"goals": [], "concerns": []}, "polls": {}, "claim_receipts": [],
                     "ack": None, "feed": None, "disposed": [], "plan": None})
    scan(vault, fixture["source"], "complete", "baseline", progress={
        "expected_progress_revision": 0, "cursor_after": SOURCE_CURSOR, "progress_mode": "boundary",
        "progress_note": "Complete within the baseline fixture boundary.",
    })
    first = run_child(cv, root, "initial")
    _, overlap = first["result"]

    # This association lands beyond the initial page's fixed high water.
    vault.seconds = config["cadence_seconds"] - 1
    scan(vault, fixture["source"], "complete", "Direct heartbeat check.", fixture["evidence"][2:],
         purpose="investigation")

    # A separate provider actor achieved the outcome during the gap. The
    # filtered list is empty, while an exact lookup returns the effect marker.
    save_json(root / "provider.json", {"listing": [], "objects": {
        "external-delivery": {"status": "resolved", "effect_ids": ["fixture-delivery-1"]},
    }})
    children = [first] + [run_child(cv, root, phase) for phase in PHASES[1:]]
    cycles = [child["result"][0] for child in children]
    coordinator_pids = {child["pid"] for child in children}
    catch_up, idle = cycles[-2:]
    assert catch_up["feed"]["semantic_high_water_at_end"] == idle["feed"]["semantic_high_water"]
    assert idle["feed"]["events"] == 0
    seen = read_json(path)["seen"]
    return {
        "mode": "deterministic fixture",
        "cycles": cycles,
        "overlap": overlap,
        "independent_coordinator_processes": (
            len(coordinator_pids) == len(children) and os.getpid() not in coordinator_pids
        ),
        "sweep": {
            "remaining_stable_goals": sorted({"follow-up", "timed-goal"} - set(seen["goals"])),
            "remaining_stable_concerns": sorted(set(fixture["concerns"]) - set(seen["concerns"])),
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cv", type=Path)
    parser.add_argument("config", type=Path)
    parser.add_argument("--fixture-child", nargs=2, help=argparse.SUPPRESS)
    args = parser.parse_args()
    cv, config = args.cv.resolve(), read_json(args.config)
    if args.fixture_child:
        directory, phase = args.fixture_child
        root = Path(directory)
        if phase == "overlap":
            result = coalesce_tick(root, config["cadence_seconds"])
        else:
            fixture = read_json(root / "fixture.json")
            result = Cycle(Vault(cv, root), root, fixture, config, PHASES.index(phase)).run(phase)
        print(json.dumps({"pid": os.getpid(), "result": result}))
        return
    with TemporaryDirectory(prefix="cv-scheduled-fixture-") as directory:
        print(json.dumps(demonstrate(cv, config, Path(directory)), indent=2))


if __name__ == "__main__":
    main()
