-- Schema 5 snapshot written by cv init and cv exec before receipt fingerprints.
PRAGMA application_id = 0x43564c54;
PRAGMA user_version = 5;
PRAGMA foreign_keys=OFF;
BEGIN TRANSACTION;
CREATE TABLE vault_metadata (
                singleton INTEGER PRIMARY KEY,
                vault_id TEXT NOT NULL,
                instance_epoch TEXT NOT NULL
            );
INSERT INTO vault_metadata VALUES(1,'b500753fdf62c15335666fffd9a1e04a','1f687406aac238b96350689cc1db0af4');
CREATE TABLE item_history (
            id TEXT NOT NULL,
            revision INTEGER NOT NULL CHECK (revision > 0),
            item TEXT NOT NULL,
            PRIMARY KEY (id, revision)
        );
INSERT INTO item_history VALUES('gol_921ba6c1ae392689399a7468286982d4',1,'{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:54:27.570Z","created_by":"bound-author","fields":{"basis":[],"concern_refs":[]},"id":"gol_921ba6c1ae392689399a7468286982d4","kind":"goal","related_to":[],"revision":1,"schema_version":"0.4","state":"active","tags":[],"title":"Plan by bound-author","updated_at":"2026-12-05T23:54:27.570Z","updated_by":"bound-author","vault_id":"b500753fdf62c15335666fffd9a1e04a","work_key":"legacy-first"}');
INSERT INTO item_history VALUES('gol_921ba6c1ae392689399a7468286982d4',2,'{"body":"# Follow-up\nNew evidence with é.\n","created_at":"2026-12-05T23:54:27.570Z","created_by":"bound-author","fields":{"basis":[],"concern_refs":[]},"id":"gol_921ba6c1ae392689399a7468286982d4","kind":"goal","related_to":[],"revision":2,"schema_version":"0.4","state":"active","tags":[],"title":"Plan by bound-author","updated_at":"2026-12-05T23:54:27.594Z","updated_by":"bound-author","vault_id":"b500753fdf62c15335666fffd9a1e04a","work_key":"legacy-first"}');
INSERT INTO item_history VALUES('gol_7b737ec24930b20490173eb8c290f61e',1,'{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:54:27.643Z","created_by":"other-process","fields":{"basis":[],"concern_refs":[]},"id":"gol_7b737ec24930b20490173eb8c290f61e","kind":"goal","related_to":[],"revision":1,"schema_version":"0.4","state":"active","tags":[],"title":"Plan by other-process","updated_at":"2026-12-05T23:54:27.643Z","updated_by":"other-process","vault_id":"b500753fdf62c15335666fffd9a1e04a","work_key":"legacy-second"}');
CREATE TABLE current_items (
            id TEXT PRIMARY KEY NOT NULL,
            revision INTEGER NOT NULL,
            FOREIGN KEY (id, revision) REFERENCES item_history (id, revision)
        );
INSERT INTO current_items VALUES('gol_921ba6c1ae392689399a7468286982d4',2);
INSERT INTO current_items VALUES('gol_7b737ec24930b20490173eb8c290f61e',1);
CREATE TABLE guidance_history (
            revision INTEGER PRIMARY KEY CHECK (revision > 0),
            body TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            updated_by TEXT NOT NULL
        );
INSERT INTO guidance_history VALUES(1,'','2026-12-05T23:54:27.540Z','system');
INSERT INTO guidance_history VALUES(2,unistr('## Café\u000d\u000aOriginal exact Markdown.\u000a'),'2026-12-05T23:54:27.667Z','other-process');
CREATE TABLE item_creation_intents (
            id TEXT PRIMARY KEY REFERENCES current_items (id),
            arguments TEXT NOT NULL
        );
INSERT INTO item_creation_intents VALUES('gol_921ba6c1ae392689399a7468286982d4','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"basis":[],"concern_refs":[]},"kind":"goal","related_to":[],"state":"active","tags":[],"title":"Plan by bound-author","work_key":"legacy-first"}');
INSERT INTO item_creation_intents VALUES('gol_7b737ec24930b20490173eb8c290f61e','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"basis":[],"concern_refs":[]},"kind":"goal","related_to":[],"state":"active","tags":[],"title":"Plan by other-process","work_key":"legacy-second"}');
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
INSERT INTO vault_events VALUES(1,'item','goal','gol_921ba6c1ae392689399a7468286982d4',1,NULL,'create',NULL,NULL);
INSERT INTO vault_events VALUES(2,'item','goal','gol_921ba6c1ae392689399a7468286982d4',2,NULL,'update',NULL,NULL);
INSERT INTO vault_events VALUES(3,'item','goal','gol_7b737ec24930b20490173eb8c290f61e',1,NULL,'create',NULL,NULL);
INSERT INTO vault_events VALUES(4,'guidance',NULL,NULL,NULL,2,'update',NULL,NULL);
CREATE TABLE mutation_receipts (
            actor TEXT NOT NULL,
            request_id TEXT NOT NULL,
            operation TEXT NOT NULL,
            arguments TEXT NOT NULL,
            value TEXT NOT NULL,
            commit_seq INTEGER REFERENCES vault_events (seq),
            grant TEXT NOT NULL CHECK (grant IN ('work', 'policy')),
            legacy INTEGER NOT NULL DEFAULT 0 CHECK (legacy IN (0, 1)),
            PRIMARY KEY (actor, request_id)
        );
INSERT INTO mutation_receipts VALUES('bound-author','legacy-plan','create_item','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"basis":[],"concern_refs":[]},"kind":"goal","related_to":[],"state":"active","tags":[],"title":"Plan by bound-author","work_key":"legacy-first"}','{"created":true,"item":{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:54:27.570Z","created_by":"bound-author","fields":{"basis":[],"concern_refs":[]},"id":"gol_921ba6c1ae392689399a7468286982d4","kind":"goal","related_to":[],"revision":1,"schema_version":"0.4","state":"active","tags":[],"title":"Plan by bound-author","updated_at":"2026-12-05T23:54:27.570Z","updated_by":"bound-author","vault_id":"b500753fdf62c15335666fffd9a1e04a","work_key":"legacy-first"},"matched_by":"new","ref":{"id":"gol_921ba6c1ae392689399a7468286982d4","revision":1,"vault_id":"b500753fdf62c15335666fffd9a1e04a"}}',1,'work',0);
INSERT INTO mutation_receipts VALUES('bound-author','legacy-edit','revise_item','{"changes":{"body":"# Follow-up\nNew evidence with é.\n"},"expected_revision":1,"item_id":"gol_921ba6c1ae392689399a7468286982d4"}','{"item":{"body":"# Follow-up\nNew evidence with é.\n","created_at":"2026-12-05T23:54:27.570Z","created_by":"bound-author","fields":{"basis":[],"concern_refs":[]},"id":"gol_921ba6c1ae392689399a7468286982d4","kind":"goal","related_to":[],"revision":2,"schema_version":"0.4","state":"active","tags":[],"title":"Plan by bound-author","updated_at":"2026-12-05T23:54:27.594Z","updated_by":"bound-author","vault_id":"b500753fdf62c15335666fffd9a1e04a","work_key":"legacy-first"},"ref":{"id":"gol_921ba6c1ae392689399a7468286982d4","revision":2,"vault_id":"b500753fdf62c15335666fffd9a1e04a"}}',2,'work',0);
INSERT INTO mutation_receipts VALUES('bound-author','legacy-noop','set_state','{"expected_revision":2,"item_id":"gol_921ba6c1ae392689399a7468286982d4","state":"active"}','{"item":{"body":"# Follow-up\nNew evidence with é.\n","created_at":"2026-12-05T23:54:27.570Z","created_by":"bound-author","fields":{"basis":[],"concern_refs":[]},"id":"gol_921ba6c1ae392689399a7468286982d4","kind":"goal","related_to":[],"revision":2,"schema_version":"0.4","state":"active","tags":[],"title":"Plan by bound-author","updated_at":"2026-12-05T23:54:27.594Z","updated_by":"bound-author","vault_id":"b500753fdf62c15335666fffd9a1e04a","work_key":"legacy-first"},"ref":{"id":"gol_921ba6c1ae392689399a7468286982d4","revision":2,"vault_id":"b500753fdf62c15335666fffd9a1e04a"}}',NULL,'work',0);
INSERT INTO mutation_receipts VALUES('other-process','legacy-plan','create_item','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"basis":[],"concern_refs":[]},"kind":"goal","related_to":[],"state":"active","tags":[],"title":"Plan by other-process","work_key":"legacy-second"}','{"created":true,"item":{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:54:27.643Z","created_by":"other-process","fields":{"basis":[],"concern_refs":[]},"id":"gol_7b737ec24930b20490173eb8c290f61e","kind":"goal","related_to":[],"revision":1,"schema_version":"0.4","state":"active","tags":[],"title":"Plan by other-process","updated_at":"2026-12-05T23:54:27.643Z","updated_by":"other-process","vault_id":"b500753fdf62c15335666fffd9a1e04a","work_key":"legacy-second"},"matched_by":"new","ref":{"id":"gol_7b737ec24930b20490173eb8c290f61e","revision":1,"vault_id":"b500753fdf62c15335666fffd9a1e04a"}}',3,'work',0);
INSERT INTO mutation_receipts VALUES('other-process','legacy-guidance','revise_guidance','{"body":"## Café\r\nOriginal exact Markdown.\n","expected_revision":1}','{"body":"## Café\r\nOriginal exact Markdown.\n","revision":2,"updated_at":"2026-12-05T23:54:27.667Z","updated_by":"other-process"}',4,'policy',0);
CREATE TABLE item_identities (
            identity TEXT PRIMARY KEY NOT NULL,
            id TEXT NOT NULL UNIQUE REFERENCES item_creation_intents (id)
        );
INSERT INTO item_identities VALUES('["goal","legacy-first",null]','gol_921ba6c1ae392689399a7468286982d4');
INSERT INTO item_identities VALUES('["goal","legacy-second",null]','gol_7b737ec24930b20490173eb8c290f61e');
CREATE TRIGGER vault_metadata_singleton_insert
                AFTER INSERT ON vault_metadata WHEN NEW.singleton <> 1
                BEGIN SELECT RAISE(ABORT, 'vault metadata key must be 1'); END;
CREATE TRIGGER vault_metadata_singleton_update
                AFTER UPDATE ON vault_metadata WHEN NEW.singleton <> 1
                BEGIN SELECT RAISE(ABORT, 'vault metadata key must be 1'); END;
CREATE UNIQUE INDEX source_observation_pair ON vault_events (source_id, id)
        WHERE subject_type = 'source_observation';
COMMIT;
