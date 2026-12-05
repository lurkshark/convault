"""Executable SQLite semantics reference; no Monty, MCP, or external actions."""
import hashlib
import json
import math
import sqlite3
import time
import uuid


class Conflict(Exception):
    pass


class RevisionConflict(Conflict):
    pass


class RequestConflict(Conflict):
    pass


class DedupeConflict(Conflict):
    pass


class LeaseConflict(Conflict):
    pass


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False)


def digest(value):
    return hashlib.sha256(canonical(value).encode()).hexdigest()


SCHEMA = """
CREATE TABLE IF NOT EXISTS metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS items (
    id TEXT PRIMARY KEY, kind TEXT NOT NULL, title TEXT NOT NULL, body TEXT NOT NULL,
    state TEXT NOT NULL, goal_id TEXT REFERENCES items(id),
    revision INTEGER NOT NULL, created_at REAL NOT NULL,
    content_updated_at REAL NOT NULL, state_updated_at REAL NOT NULL,
    source_key TEXT, source_revision TEXT, capture_selector TEXT, capture_hash TEXT,
    task_id TEXT REFERENCES items(id),
    attempt_token TEXT, dedupe_key TEXT UNIQUE, dedupe_hash TEXT,
    worker_id TEXT, lease_token TEXT, lease_until REAL
);
CREATE TABLE IF NOT EXISTS changes (
    seq INTEGER PRIMARY KEY AUTOINCREMENT, item_id TEXT NOT NULL REFERENCES items(id),
    event TEXT NOT NULL, revision INTEGER NOT NULL, at REAL NOT NULL
);
CREATE TABLE IF NOT EXISTS requests (
    request_id TEXT PRIMARY KEY, payload_hash TEXT NOT NULL, response TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS retrievals (
    item_id TEXT PRIMARY KEY REFERENCES items(id), read_count INTEGER NOT NULL,
    last_retrieved_at REAL NOT NULL
);
CREATE INDEX IF NOT EXISTS task_selection ON items(kind, state, created_at, id);
"""


class Vault:
    def __init__(self, path, clock=time.time):
        self.clock = clock
        self.db = sqlite3.connect(path, isolation_level=None, timeout=5)
        self.db.row_factory = sqlite3.Row
        self.db.execute("PRAGMA foreign_keys=ON")
        self.db.execute("PRAGMA journal_mode=WAL")
        self.db.executescript(SCHEMA)
        self.db.execute("INSERT OR IGNORE INTO metadata VALUES ('vault_id', ?)",
                        (uuid.uuid4().hex,))
        self.vault_id = self.db.execute(
            "SELECT value FROM metadata WHERE key='vault_id'").fetchone()[0]

    def close(self):
        self.db.close()

    def _item(self, item_id, kind=None):
        row = self.db.execute("SELECT * FROM items WHERE id=?", (item_id,)).fetchone()
        if row is None or (kind is not None and row["kind"] != kind):
            raise ValueError("Item not found or has the wrong kind")
        return dict(row)

    def _event(self, item_id, event, now):
        item = self._item(item_id)
        self.db.execute("INSERT INTO changes(item_id,event,revision,at) VALUES (?,?,?,?)",
                        (item_id, event, item["revision"], now))
        return item

    def _write(self, operation, payload, request_id, action):
        if not isinstance(request_id, str) or not request_id:
            raise ValueError("A nonempty request_id is required")
        fingerprint = digest({"operation": operation, "payload": payload})
        self.db.execute("BEGIN IMMEDIATE")
        try:
            prior = self.db.execute("SELECT * FROM requests WHERE request_id=?",
                                    (request_id,)).fetchone()
            if prior:
                if prior["payload_hash"] != fingerprint:
                    raise RequestConflict("request_id was used for a different request")
                result = json.loads(prior["response"])
            else:
                result = action(float(self.clock()))
                self.db.execute("INSERT INTO requests VALUES (?,?,?)",
                                (request_id, fingerprint, canonical(result)))
            self.db.execute("COMMIT")
            return result
        except BaseException:
            self.db.execute("ROLLBACK")
            raise

    def _insert(self, kind, title, body, state, now, *, identity_hash=None, **extra):
        payload = dict(kind=kind, title=title, body=body, state=state, **extra)
        fingerprint = identity_hash if identity_hash is not None else digest(payload)
        key = extra.get("dedupe_key")
        if key:
            old = self.db.execute("SELECT * FROM items WHERE dedupe_key=?", (key,)).fetchone()
            if old:
                if old["dedupe_hash"] != fingerprint:
                    raise DedupeConflict("Dedupe key already identifies different content")
                return dict(old)
        item_id = kind + "_" + uuid.uuid4().hex
        values = dict(id=item_id, **payload, revision=1, created_at=now,
                      content_updated_at=now, state_updated_at=now,
                      dedupe_hash=fingerprint)
        columns = ",".join(values)
        placeholders = ",".join("?" for _ in values)
        self.db.execute(f"INSERT INTO items({columns}) VALUES ({placeholders})",
                        tuple(values.values()))
        return self._event(item_id, kind + ".created", now)

    def create_goal(self, title, body="", *, dedupe_key=None, request_id):
        payload = dict(title=title, body=body, dedupe_key=dedupe_key)
        return self._write("create_goal", payload, request_id, lambda now: {
            "item": self._insert("goal", title, body, "active", now,
                                 dedupe_key="goal:" + dedupe_key if dedupe_key else None)})

    def create_task(self, goal_id, title, body="", *, state="ready", request_id):
        if state not in {"ready", "blocked"}:
            raise ValueError("New task must be ready or blocked")
        payload = dict(goal_id=goal_id, title=title, body=body, state=state)

        def action(now):
            self._item(goal_id, "goal")
            return {"item": self._insert("task", title, body, state, now, goal_id=goal_id)}
        return self._write("create_task", payload, request_id, action)

    def _observation(self, now, title, body, source_key=None, source_revision=None,
                     capture_selector="full", goal_id=None, task_id=None, attempt_token=None):
        if (source_key is None) != (source_revision is None):
            raise ValueError("Source key and source revision must be supplied together")
        if not isinstance(capture_selector, str) or not capture_selector:
            raise ValueError("Capture selector must be a nonempty string")
        if task_id:
            task = self._item(task_id, "task")
            if goal_id is not None and goal_id != task["goal_id"]:
                raise ValueError("Observation goal differs from task goal")
            goal_id = task["goal_id"]
        elif attempt_token:
            raise ValueError("Attempt evidence requires task_id")
        if goal_id:
            self._item(goal_id, "goal")
        key = "source:" + canonical([source_key, source_revision, capture_selector]) if source_key else None
        body_hash = hashlib.sha256(body.encode()).hexdigest()
        return self._insert("observation", title, body, "recorded", now,
                            source_key=source_key, source_revision=source_revision,
                            capture_selector=capture_selector, capture_hash=body_hash,
                            goal_id=goal_id, task_id=task_id, attempt_token=attempt_token,
                            dedupe_key=key, identity_hash=body_hash)

    def add_observation(self, title, body, *, request_id, source_key=None,
                        source_revision=None, capture_selector="full", goal_id=None,
                        task_id=None, attempt_token=None):
        payload = dict(title=title, body=body, source_key=source_key,
                       source_revision=source_revision, capture_selector=capture_selector, goal_id=goal_id,
                       task_id=task_id, attempt_token=attempt_token)
        return self._write("add_observation", payload, request_id,
                           lambda now: {"item": self._observation(now, **payload)})

    def update_body(self, item_id, body, *, expected_revision, request_id):
        payload = dict(item_id=item_id, body=body, expected_revision=expected_revision)

        def action(now):
            item = self._item(item_id)
            if item["revision"] != expected_revision:
                raise RevisionConflict("Item revision changed")
            if item["kind"] == "observation" or item["state"] == "claimed":
                raise Conflict("Observations and claimed task definitions cannot be edited")
            if item["body"] == body:
                return {"item": item}
            self.db.execute("UPDATE items SET body=?, revision=revision+1, "
                            "content_updated_at=? WHERE id=?", (body, now, item_id))
            return {"item": self._event(item_id, item["kind"] + ".updated", now)}
        return self._write("update_body", payload, request_id, action)

    def set_state(self, item_id, state, *, expected_revision, request_id):
        payload = dict(item_id=item_id, state=state, expected_revision=expected_revision)

        def action(now):
            item = self._item(item_id)
            if item["revision"] != expected_revision:
                raise RevisionConflict("Item revision changed")
            allowed = {"active", "paused", "achieved", "abandoned"} if item["kind"] == "goal" \
                else {"ready", "blocked", "cancelled"} if item["kind"] == "task" else set()
            if state not in allowed or (item["kind"] == "task" and
                (item["state"] == "done" or item["state"] == "claimed" and state != "cancelled")):
                raise Conflict("Transition requires a claim operation or is unsupported")
            if item["kind"] == "goal" and state in {"achieved", "abandoned"} and self.db.execute(
                "SELECT 1 FROM items WHERE goal_id=? AND kind='task' AND state NOT IN ('done','cancelled')",
                (item_id,)).fetchone():
                raise Conflict("Finish or explicitly cancel open tasks before finishing their goal")
            if state == item["state"]:
                return {"item": item}
            self.db.execute("UPDATE items SET state=?, revision=revision+1, state_updated_at=?, "
                            "worker_id=NULL,lease_token=NULL,lease_until=NULL WHERE id=?",
                            (state, now, item_id))
            return {"item": self._event(item_id, item["kind"] + ".state_changed", now)}
        return self._write("set_state", payload, request_id, action)

    @staticmethod
    def _duration(seconds):
        if not math.isfinite(seconds) or seconds <= 0:
            raise ValueError("Lease duration must be positive and finite")

    def claim_next_task(self, worker_id, *, lease_seconds=600, request_id):
        self._duration(lease_seconds)
        payload = dict(worker_id=worker_id, lease_seconds=lease_seconds)

        def action(now):
            row = self.db.execute("""SELECT t.id FROM items t JOIN items g ON g.id=t.goal_id
                WHERE t.kind='task' AND g.state='active' AND
                (t.state='ready' OR (t.state='claimed' AND t.lease_until<=?))
                ORDER BY t.created_at,t.id LIMIT 1""", (now,)).fetchone()
            if row is None:
                return {"task": None}
            self.db.execute("""UPDATE items SET state='claimed',worker_id=?,lease_token=?,
                lease_until=?,revision=revision+1,state_updated_at=? WHERE id=?""",
                (worker_id, uuid.uuid4().hex, now + lease_seconds, now, row["id"]))
            return {"task": self._event(row["id"], "task.claimed", now)}
        return self._write("claim_next_task", payload, request_id, action)

    def _claim_update(self, task_id, token, now, statement, args):
        result = self.db.execute(statement + """ WHERE id=? AND kind='task' AND
            state='claimed' AND lease_token=? AND lease_until>? AND EXISTS
            (SELECT 1 FROM items g WHERE g.id=items.goal_id AND g.state IN ('active','paused'))""",
            (*args, task_id, token, now))
        if result.rowcount != 1:
            raise LeaseConflict("No matching unexpired claim under a nonterminal goal")

    def renew_claim(self, task_id, token, *, lease_seconds=600, request_id):
        self._duration(lease_seconds)
        payload = dict(task_id=task_id, token=token, lease_seconds=lease_seconds)

        def action(now):
            self._claim_update(task_id, token, now, "UPDATE items SET lease_until=?",
                               (now + lease_seconds,))
            return {"task": self._item(task_id)}
        return self._write("renew_claim", payload, request_id, action)

    def complete(self, task_id, token, *, result_title, result_body, request_id):
        payload = dict(task_id=task_id, token=token, result_title=result_title,
                       result_body=result_body)

        def action(now):
            # The conditional state update can fail after staging the observation.
            # Both writes and their events roll back together in that case.
            observation = self._observation(now, result_title, result_body,
                                            task_id=task_id, attempt_token=token)
            self._claim_update(task_id, token, now, "UPDATE items SET state='done', "
                               "revision=revision+1,state_updated_at=?,worker_id=NULL, "
                               "lease_token=NULL,lease_until=NULL", (now,))
            return {"task": self._event(task_id, "task.completed", now),
                    "observation": observation,
                    "goal_paused": self._item(observation["goal_id"], "goal")["state"] == "paused"}
        return self._write("complete", payload, request_id, action)

    def read_item(self, item_id):
        self.db.execute("BEGIN IMMEDIATE")
        try:
            item = self._item(item_id)
            self.db.execute("""INSERT INTO retrievals VALUES (?,1,?) ON CONFLICT(item_id)
                DO UPDATE SET read_count=read_count+1,last_retrieved_at=excluded.last_retrieved_at""",
                (item_id, float(self.clock())))
            self.db.execute("COMMIT")
            return item
        except BaseException:
            self.db.execute("ROLLBACK")
            raise

    def changes_since(self, cursor=None, *, limit=100):
        if not isinstance(limit, int) or not 1 <= limit <= 1000:
            raise ValueError("limit must be an integer from 1 to 1000")
        if cursor and cursor["vault_id"] != self.vault_id:
            raise ValueError("Cursor belongs to another vault")
        after = cursor["after"] if cursor else 0
        self.db.execute("BEGIN")
        try:
            watermark = self.db.execute("SELECT COALESCE(MAX(seq),0) FROM changes").fetchone()[0]
            if not isinstance(after, int) or after < 0 or after > watermark:
                raise ValueError("Invalid cursor; resync required")
            rows = self.db.execute("SELECT * FROM changes WHERE seq>? AND seq<=? "
                                   "ORDER BY seq LIMIT ?", (after, watermark, limit)).fetchall()
            next_seq = rows[-1]["seq"] if rows else watermark
            self.db.execute("COMMIT")
            return {"changes": [dict(row) for row in rows], "high_watermark": watermark,
                    "next_cursor": {"vault_id": self.vault_id, "after": next_seq},
                    "has_more": next_seq < watermark}
        except BaseException:
            self.db.execute("ROLLBACK")
            raise
