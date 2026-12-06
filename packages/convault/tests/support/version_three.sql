PRAGMA application_id = 0x43564c54;
PRAGMA user_version = 3;
CREATE TABLE vault_metadata (
    singleton INTEGER PRIMARY KEY,
    vault_id TEXT NOT NULL,
    instance_epoch TEXT NOT NULL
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
CREATE TABLE item_events (
    seq INTEGER PRIMARY KEY CHECK (seq > 0),
    kind TEXT NOT NULL,
    id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    change TEXT NOT NULL,
    FOREIGN KEY (id, revision) REFERENCES item_history (id, revision)
);
CREATE TABLE mutation_receipts (
    actor TEXT NOT NULL,
    request_id TEXT NOT NULL,
    operation TEXT NOT NULL,
    arguments TEXT NOT NULL,
    value TEXT NOT NULL,
    commit_seq INTEGER NOT NULL REFERENCES item_events (seq),
    PRIMARY KEY (actor, request_id)
);
