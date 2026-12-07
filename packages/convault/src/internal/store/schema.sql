CREATE TABLE vault_metadata (
    singleton INTEGER PRIMARY KEY,
    vault_id TEXT NOT NULL,
    instance_epoch TEXT NOT NULL,
    changes_cursor_key BLOB
);

CREATE TRIGGER vault_metadata_singleton_insert
    AFTER INSERT ON vault_metadata WHEN NEW.singleton <> 1
    BEGIN SELECT RAISE(ABORT, 'vault metadata key must be 1'); END;

CREATE TRIGGER vault_metadata_singleton_update
    AFTER UPDATE ON vault_metadata WHEN NEW.singleton <> 1
    BEGIN SELECT RAISE(ABORT, 'vault metadata key must be 1'); END;

CREATE TABLE item_history (
    id TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    item TEXT NOT NULL,
    PRIMARY KEY (id, revision)
);

CREATE TABLE current_items (
    id TEXT PRIMARY KEY NOT NULL,
    revision INTEGER NOT NULL,
    FOREIGN KEY (id, revision) REFERENCES item_history (id, revision)
);

CREATE TABLE guidance_history (
    revision INTEGER PRIMARY KEY CHECK (revision > 0),
    body TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    updated_by TEXT NOT NULL
);

CREATE TABLE item_creation_intents (
    id TEXT PRIMARY KEY REFERENCES current_items (id),
    arguments TEXT NOT NULL
);

CREATE TABLE vault_events (
    seq INTEGER PRIMARY KEY CHECK (seq > 0),
    subject_type TEXT NOT NULL,
    kind TEXT,
    id TEXT,
    revision INTEGER,
    guidance_revision INTEGER REFERENCES guidance_history (revision),
    change TEXT NOT NULL,
    source_id TEXT,
    source_revision INTEGER,
    FOREIGN KEY (id, revision) REFERENCES item_history (id, revision),
    FOREIGN KEY (source_id, source_revision) REFERENCES item_history (id, revision),
    CHECK (
        (subject_type = 'item' AND kind IS NOT NULL AND id IS NOT NULL
         AND revision IS NOT NULL AND guidance_revision IS NULL
         AND source_id IS NULL AND source_revision IS NULL)
        OR
        (subject_type = 'guidance' AND kind IS NULL AND id IS NULL
         AND revision IS NULL AND guidance_revision IS NOT NULL
         AND source_id IS NULL AND source_revision IS NULL)
        OR
        (subject_type = 'source_observation' AND kind IS 'observation'
         AND id IS NOT NULL AND revision IS NOT NULL AND guidance_revision IS NULL
         AND source_id IS NOT NULL AND source_revision IS NOT NULL)
    )
);

CREATE UNIQUE INDEX source_observation_pair ON vault_events (source_id, id)
    WHERE subject_type = 'source_observation';

CREATE TABLE item_identities (
    identity TEXT PRIMARY KEY NOT NULL,
    id TEXT NOT NULL UNIQUE REFERENCES item_creation_intents (id)
);

CREATE TABLE mutation_receipts (
    actor TEXT NOT NULL,
    request_id TEXT NOT NULL,
    operation TEXT NOT NULL,
    fingerprint BLOB NOT NULL CHECK (typeof(fingerprint) = 'blob' AND length(fingerprint) = 32),
    value TEXT NOT NULL,
    commit_seq INTEGER REFERENCES vault_events (seq),
    grant TEXT NOT NULL CHECK (grant IN ('work', 'policy')),
    PRIMARY KEY (actor, request_id)
);

CREATE TABLE task_attempts (
    attempt_id TEXT PRIMARY KEY NOT NULL,
    task_id TEXT NOT NULL,
    attempt_number INTEGER NOT NULL CHECK (attempt_number > 0),
    owner TEXT NOT NULL,
    token TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    status TEXT NOT NULL CHECK (
        status IN ('current', 'replaced', 'completed', 'revoked', 'released')
    ),
    task_revision INTEGER NOT NULL,
    goal_id TEXT NOT NULL,
    goal_revision INTEGER NOT NULL,
    guidance_revision INTEGER NOT NULL REFERENCES guidance_history (revision),
    closed_seq INTEGER REFERENCES vault_events (seq),
    close_note TEXT,
    FOREIGN KEY (task_id, task_revision) REFERENCES item_history (id, revision),
    FOREIGN KEY (goal_id, goal_revision) REFERENCES item_history (id, revision),
    UNIQUE (task_id, attempt_number)
);

CREATE UNIQUE INDEX current_task_attempt ON task_attempts (task_id)
    WHERE status = 'current';

CREATE INDEX task_creation_order ON vault_events (id, seq)
    WHERE subject_type = 'item' AND kind = 'task' AND change = 'create';

CREATE TABLE attempt_evidence (
    evidence_id INTEGER PRIMARY KEY,
    attempt_id TEXT NOT NULL REFERENCES task_attempts (attempt_id),
    reported_at TEXT NOT NULL,
    note TEXT NOT NULL,
    evidence_refs TEXT NOT NULL,
    late INTEGER NOT NULL CHECK (late IN (0, 1))
);

CREATE INDEX attempt_evidence_history ON attempt_evidence (attempt_id, evidence_id);

CREATE TABLE source_scans (
    scan_id TEXT PRIMARY KEY NOT NULL,
    source_id TEXT,
    source_revision INTEGER,
    report TEXT NOT NULL,
    recorded_by TEXT NOT NULL,
    recorded_at TEXT NOT NULL,
    CHECK ((source_id IS NULL) = (source_revision IS NULL)),
    FOREIGN KEY (source_id, source_revision) REFERENCES item_history (id, revision)
);

CREATE TABLE source_progress (
    source_id TEXT NOT NULL,
    stream TEXT NOT NULL,
    purpose TEXT NOT NULL,
    parameters TEXT NOT NULL,
    source_revision INTEGER NOT NULL,
    progress_revision INTEGER NOT NULL CHECK (progress_revision > 0),
    cursor TEXT,
    PRIMARY KEY (source_id, stream, purpose, parameters),
    FOREIGN KEY (source_id, source_revision) REFERENCES item_history (id, revision)
);

CREATE TABLE concern_reviews (
    review_id TEXT PRIMARY KEY NOT NULL,
    concern_id TEXT NOT NULL,
    concern_revision INTEGER NOT NULL,
    review TEXT NOT NULL,
    review_after_key TEXT,
    recorded_by TEXT NOT NULL,
    recorded_at TEXT NOT NULL,
    FOREIGN KEY (concern_id, concern_revision) REFERENCES item_history (id, revision)
);

CREATE INDEX concern_reviews_by_concern ON concern_reviews (concern_id);

CREATE TABLE review_supersessions (
    predecessor_id TEXT NOT NULL REFERENCES concern_reviews (review_id),
    successor_id TEXT NOT NULL REFERENCES concern_reviews (review_id),
    PRIMARY KEY (predecessor_id, successor_id)
);

CREATE TABLE consumer_checkpoints (
    consumer TEXT PRIMARY KEY NOT NULL,
    filters TEXT NOT NULL,
    processor_version TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version > 0),
    cursor TEXT NOT NULL,
    position INTEGER NOT NULL CHECK (position >= 0)
);

CREATE TABLE batch_receipt_metadata (
    actor TEXT NOT NULL,
    request_id TEXT NOT NULL,
    first_seq INTEGER REFERENCES vault_events (seq),
    additional_policy INTEGER NOT NULL CHECK (additional_policy IN (0, 1)),
    PRIMARY KEY (actor, request_id),
    FOREIGN KEY (actor, request_id) REFERENCES mutation_receipts (actor, request_id)
);

CREATE TABLE script_history (
    alias TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    definition TEXT NOT NULL,
    PRIMARY KEY (alias, revision)
);

CREATE TABLE current_scripts (
    alias TEXT PRIMARY KEY NOT NULL,
    revision INTEGER NOT NULL,
    FOREIGN KEY (alias, revision) REFERENCES script_history (alias, revision)
);

CREATE TABLE task_blocking_notes (
    event_seq INTEGER PRIMARY KEY REFERENCES vault_events (seq),
    note TEXT NOT NULL
);

CREATE INDEX task_state_events ON vault_events (id, seq DESC)
    WHERE subject_type = 'item' AND kind = 'task'
      AND change IN ('create', 'state_change');

INSERT INTO vault_metadata (singleton, vault_id, instance_epoch, changes_cursor_key)
VALUES (1, lower(hex(randomblob(16))), lower(hex(randomblob(16))), randomblob(32));

INSERT INTO guidance_history (revision, body, updated_at, updated_by)
VALUES (1, '', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 'system');
