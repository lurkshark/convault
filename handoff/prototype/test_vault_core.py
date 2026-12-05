import multiprocessing
import sqlite3
import tempfile
import unittest
from pathlib import Path

from vault_core import Conflict, DedupeConflict, LeaseConflict, RequestConflict, RevisionConflict, Vault


class Clock:
    def __init__(self, now=1000):
        self.now = now

    def __call__(self):
        return self.now


def racing_worker(path, barrier, results, worker):
    vault = Vault(path, clock=Clock())
    try:
        barrier.wait(timeout=10)
        task = vault.claim_next_task(worker, request_id="claim-" + worker)["task"]
        results.put({"id": task["id"] if task else None})
    except BaseException as exc:
        results.put({"error": repr(exc)})
    finally:
        vault.close()


class VaultTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.path = str(Path(self.directory.name) / "vault.db")
        self.clock = Clock()
        self.vault = Vault(self.path, clock=self.clock)
        self.goal = self.vault.create_goal("Investigate error", request_id="goal")["item"]

    def tearDown(self):
        self.vault.close()
        self.directory.cleanup()

    def task(self, state="ready"):
        return self.vault.create_task(self.goal["id"], "Inspect logs", state=state,
                                      request_id="task")["item"]

    def count(self, table):
        # Fixed internal table names supplied only by this test module.
        return self.vault.db.execute("SELECT COUNT(*) FROM " + table).fetchone()[0]

    def test_request_retry_and_conflicting_reuse(self):
        one = self.vault.create_goal("Fix issue", dedupe_key="concern:issue:episode-1", request_id="g1")
        self.clock.now += 10
        self.assertEqual(one, self.vault.create_goal(
            "Fix issue", dedupe_key="concern:issue:episode-1", request_id="g1"))
        two = self.vault.create_goal("Fix issue", dedupe_key="concern:issue:episode-1", request_id="g2")
        self.assertEqual(one, two)
        with self.assertRaises(RequestConflict):
            self.vault.create_goal("Different goal", request_id="g1")
        with self.assertRaises(DedupeConflict):
            self.vault.create_goal("Different goal", dedupe_key="concern:issue:episode-1", request_id="g3")
        self.assertEqual(self.count("items"), 2)

    def test_source_snapshot_deduplication(self):
        args = dict(title="Log", body="failure", source_key="logs:service:entry-7", source_revision="v1")
        one = self.vault.add_observation(**args, request_id="o1")
        two = self.vault.add_observation(**args, request_id="o2")
        self.assertEqual(one, two)
        decorated = self.vault.add_observation(**dict(args, title="Other title", goal_id=self.goal["id"]),
                                               request_id="decorated")
        self.assertEqual(one, decorated)
        with self.assertRaises(DedupeConflict):
            self.vault.add_observation(**dict(args, body="different"), request_id="o3")
        newer = self.vault.add_observation(**dict(args, body="updated", source_revision="v2"), request_id="o4")
        self.assertNotEqual(one["item"]["id"], newer["item"]["id"])
        self.assertEqual(self.count("items"), 3)
        first = self.vault.add_observation(**dict(args, body="First excerpt", capture_selector="lines:1-10"),
                                           request_id="excerpt1")
        second = self.vault.add_observation(**dict(args, body="Other excerpt", capture_selector="lines:11-20"),
                                            request_id="excerpt2")
        self.assertNotEqual(first["item"]["id"], second["item"]["id"])
        with self.assertRaises(DedupeConflict):
            self.vault.add_observation(**dict(args, body="Changed excerpt", capture_selector="lines:1-10"),
                                       request_id="excerpt-conflict")
        self.assertEqual(self.count("items"), 5)

    def test_revision_conflict_between_independent_connections(self):
        other = Vault(self.path, clock=self.clock)
        try:
            changed = other.update_body(self.goal["id"], "New outcome", expected_revision=1,
                                        request_id="edit")["item"]
            self.assertEqual(changed["revision"], 2)
            with self.assertRaises(RevisionConflict):
                self.vault.update_body(self.goal["id"], "Stale edit", expected_revision=1,
                                       request_id="stale")
        finally:
            other.close()

    def test_retrieval_does_not_change_domain_revision_or_feed(self):
        before = self.vault.changes_since()["next_cursor"]
        self.clock.now += 20
        for _ in range(3):
            self.assertEqual(self.goal, self.vault.read_item(self.goal["id"]))
        self.assertEqual(self.vault.changes_since(before)["changes"], [])
        metrics = self.vault.db.execute("SELECT * FROM retrievals").fetchone()
        self.assertEqual(metrics["read_count"], 3)
        self.assertEqual(metrics["last_retrieved_at"], 1020)
        self.assertEqual(self.vault.read_item(self.goal["id"])["content_updated_at"], 1000)

    def test_two_processes_race_for_one_task(self):
        task = self.task()
        context = multiprocessing.get_context("spawn")
        barrier, queue = context.Barrier(3), context.Queue()
        processes = [context.Process(target=racing_worker, args=(self.path, barrier, queue, str(i)))
                     for i in range(2)]
        try:
            for process in processes:
                process.start()
            barrier.wait(timeout=10)
            results = [queue.get(timeout=10) for _ in processes]
            for process in processes:
                process.join(timeout=10)
                self.assertEqual(process.exitcode, 0)
            self.assertFalse(any("error" in result for result in results), results)
            self.assertCountEqual([r["id"] for r in results], [task["id"], None])
            claims = [c for c in self.vault.changes_since()["changes"] if c["event"] == "task.claimed"]
            self.assertEqual(len(claims), 1)
        finally:
            for process in processes:
                if process.is_alive():
                    process.terminate()
                    process.join(timeout=10)
            queue.close()

    def test_expired_and_replaced_claims_reject_completion_but_allow_late_evidence(self):
        task = self.task()
        old = self.vault.claim_next_task("old", lease_seconds=10, request_id="claim-old")["task"]
        self.clock.now += 10
        with self.assertRaises(LeaseConflict):
            self.vault.renew_claim(task["id"], old["lease_token"], request_id="expired-renew")
        with self.assertRaises(LeaseConflict):
            self.vault.complete(task["id"], old["lease_token"], result_title="Receipt",
                                result_body="Done externally", request_id="expired-complete")
        new = self.vault.claim_next_task("new", request_id="claim-new")["task"]
        self.assertNotEqual(old["lease_token"], new["lease_token"])
        counts = (self.count("items"), self.count("changes"), self.count("requests"))
        with self.assertRaises(LeaseConflict):
            self.vault.complete(task["id"], old["lease_token"], result_title="Receipt",
                                result_body="Done externally", request_id="stale-complete")
        with self.assertRaises(LeaseConflict):
            self.vault.renew_claim(task["id"], old["lease_token"], request_id="stale-renew")
        self.assertEqual(counts, (self.count("items"), self.count("changes"), self.count("requests")))
        late = self.vault.add_observation("Late external receipt", "PR URL", task_id=task["id"],
                                         attempt_token=old["lease_token"], request_id="late")["item"]
        self.assertEqual(late["attempt_token"], old["lease_token"])
        self.assertEqual(self.vault.read_item(task["id"]), new)

    def test_successful_renewal_and_lost_completion_response(self):
        task = self.task()
        claim = self.vault.claim_next_task("worker", lease_seconds=10, request_id="claim")["task"]
        cursor = self.vault.changes_since()["next_cursor"]
        self.clock.now += 5
        renewed = self.vault.renew_claim(task["id"], claim["lease_token"], lease_seconds=20,
                                   request_id="renew")["task"]
        self.assertEqual(renewed["lease_until"], 1025)
        self.assertEqual({key for key in claim if claim[key] != renewed[key]}, {"lease_until"})
        self.assertEqual(self.vault.changes_since(cursor)["changes"], [])
        args = dict(result_title="Result", result_body="Draft PR URL", request_id="complete")
        done = self.vault.complete(task["id"], claim["lease_token"], **args)
        self.clock.now += 100
        self.assertEqual(done, self.vault.complete(task["id"], claim["lease_token"], **args))
        self.assertEqual(done["task"]["state"], "done")
        self.assertEqual(self.count("items"), 3)
        self.assertIsNone(self.vault.claim_next_task("other", request_id="empty")["task"])

    def test_active_goal_and_blocked_task_eligibility(self):
        task = self.task(state="blocked")
        self.assertIsNone(self.vault.claim_next_task("worker", request_id="blocked")["task"])
        self.vault.set_state(task["id"], "ready", expected_revision=1, request_id="unblock")
        self.vault.set_state(self.goal["id"], "paused", expected_revision=1, request_id="pause")
        self.assertIsNone(self.vault.claim_next_task("worker", request_id="paused")["task"])
        self.vault.set_state(self.goal["id"], "active", expected_revision=2, request_id="resume")
        self.assertIsNone(self.vault.claim_next_task("worker", request_id="paused")["task"])
        claim = self.vault.claim_next_task("worker", request_id="fresh-poll")["task"]
        self.assertEqual(claim["id"], task["id"])
        self.vault.set_state(task["id"], "cancelled", expected_revision=claim["revision"], request_id="cancel")
        with self.assertRaises(LeaseConflict):
            self.vault.renew_claim(task["id"], claim["lease_token"], request_id="cancelled-renew")

    def test_paused_goal_allows_owned_completion_and_terminal_goal_rejects_it(self):
        task = self.task()
        claim = self.vault.claim_next_task("worker", request_id="claim")["task"]
        self.assertEqual(claim["lease_until"], 1600)
        self.vault.set_state(self.goal["id"], "paused", expected_revision=1, request_id="pause")
        with self.assertRaises(Conflict):
            self.vault.set_state(self.goal["id"], "achieved", expected_revision=2, request_id="premature")
        self.clock.now += 5
        self.vault.renew_claim(task["id"], claim["lease_token"], request_id="renew-paused")
        done = self.vault.complete(task["id"], claim["lease_token"], result_title="Result",
                                   result_body="Completed before pause", request_id="complete-paused")
        self.assertTrue(done["goal_paused"])
        self.vault.set_state(self.goal["id"], "achieved", expected_revision=2, request_id="achieved")
        with self.assertRaises(LeaseConflict):
            self.vault.complete(task["id"], claim["lease_token"], result_title="Result",
                                result_body="Duplicate completion", request_id="complete-terminal")

    def test_change_feed_pages_equal_timestamps_and_checks_vault(self):
        self.task()
        self.vault.add_observation("Observation", "Facts", request_id="observation")
        first = self.vault.changes_since(limit=1)
        self.assertTrue(first["has_more"])
        rest = self.vault.changes_since(first["next_cursor"])
        self.assertEqual(len(first["changes"] + rest["changes"]), 3)
        self.assertEqual({c["at"] for c in first["changes"] + rest["changes"]}, {1000})
        self.assertFalse(rest["has_more"])
        with self.assertRaises(ValueError):
            self.vault.changes_since({"vault_id": "different-vault", "after": 0})


if __name__ == "__main__":
    print("SQLite version:", sqlite3.sqlite_version)
    unittest.main(verbosity=2)
