-- Snapshot of schema 4 created with cv init and cv exec before business deduplication.
-- Two actors created equivalent Goals and Observations. Both revised their Goal,
-- and the first actor also created and revised one Task.
PRAGMA application_id = 0x43564c54;
PRAGMA user_version = 4;
PRAGMA foreign_keys = OFF;
BEGIN TRANSACTION;
CREATE TABLE current_items (
            id TEXT PRIMARY KEY NOT NULL,
            revision INTEGER NOT NULL,
            FOREIGN KEY (id, revision) REFERENCES item_history (id, revision)
        );
INSERT INTO "current_items" VALUES('obs_5f3fa6821fa64fd8c80287b243d2372c',1);
INSERT INTO "current_items" VALUES('gol_1aa9161a6cfc16bd17d8c409096b97f1',2);
INSERT INTO "current_items" VALUES('tsk_a2b3af60e6f893d1e8c2264fc2a69724',2);
INSERT INTO "current_items" VALUES('obs_458259cbf249142f7e9df42b1aad63f9',1);
INSERT INTO "current_items" VALUES('gol_9091cd48aa0d882fa7a637789249a1b9',2);
CREATE TABLE guidance_history (
            revision INTEGER PRIMARY KEY CHECK (revision > 0),
            body TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            updated_by TEXT NOT NULL
        );
INSERT INTO "guidance_history" VALUES(1,'','2026-12-05T23:40:34.873Z','system');
CREATE TABLE item_creation_intents (
            id TEXT PRIMARY KEY REFERENCES current_items (id),
            arguments TEXT NOT NULL
        );
INSERT INTO "item_creation_intents" VALUES('obs_5f3fa6821fa64fd8c80287b243d2372c','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"origin":{"external_id":"TEST-42","namespace":"example/team","object_type":"ticket","provider_version":"etag-1","selector":"whole","service":"issues"}},"kind":"observation","related_to":[],"state":"active","tags":[],"title":"Capture by bound-author"}');
INSERT INTO "item_creation_intents" VALUES('gol_1aa9161a6cfc16bd17d8c409096b97f1','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"basis":[],"concern_refs":[]},"kind":"goal","related_to":[],"state":"active","tags":[],"title":"goal title","work_key":"legacy-goal"}');
INSERT INTO "item_creation_intents" VALUES('tsk_a2b3af60e6f893d1e8c2264fc2a69724','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"basis":[],"dependencies":[],"goal_id":"gol_1aa9161a6cfc16bd17d8c409096b97f1","not_before":"2026-12-01T00:00:00Z","priority":17,"required_capabilities":["issue-reader"]},"kind":"task","related_to":[],"state":"ready","tags":[],"title":"task title","work_key":"legacy-task"}');
INSERT INTO "item_creation_intents" VALUES('obs_458259cbf249142f7e9df42b1aad63f9','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"origin":{"external_id":"TEST-42","namespace":"example/team","object_type":"ticket","provider_version":"etag-1","selector":"whole","service":"issues"}},"kind":"observation","related_to":[],"state":"active","tags":[],"title":"Capture by other-process"}');
INSERT INTO "item_creation_intents" VALUES('gol_9091cd48aa0d882fa7a637789249a1b9','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"basis":[],"concern_refs":[]},"kind":"goal","related_to":[],"state":"active","tags":[],"title":"goal title","work_key":"legacy-goal"}');
CREATE TABLE item_history (
            id TEXT NOT NULL,
            revision INTEGER NOT NULL CHECK (revision > 0),
            item TEXT NOT NULL,
            PRIMARY KEY (id, revision)
        );
INSERT INTO "item_history" VALUES('obs_5f3fa6821fa64fd8c80287b243d2372c',1,'{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:40:35.004Z","created_by":"bound-author","fields":{"body_sha256":"f91fcaf0c704aee2677763fc812a6fba421ae6da48e435f1115901bfd87420c7","origin":{"external_id":"TEST-42","namespace":"example/team","object_type":"ticket","provider_version":"etag-1","selector":"whole","service":"issues"}},"id":"obs_5f3fa6821fa64fd8c80287b243d2372c","kind":"observation","related_to":[],"revision":1,"schema_version":"0.4","state":"active","tags":[],"title":"Capture by bound-author","updated_at":"2026-12-05T23:40:35.004Z","updated_by":"bound-author","vault_id":"58316bbbad430f119335d189b66864f5"}');
INSERT INTO "item_history" VALUES('gol_1aa9161a6cfc16bd17d8c409096b97f1',1,'{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:40:35.005Z","created_by":"bound-author","fields":{"basis":[],"concern_refs":[]},"id":"gol_1aa9161a6cfc16bd17d8c409096b97f1","kind":"goal","related_to":[],"revision":1,"schema_version":"0.4","state":"active","tags":[],"title":"goal title","updated_at":"2026-12-05T23:40:35.005Z","updated_by":"bound-author","vault_id":"58316bbbad430f119335d189b66864f5","work_key":"legacy-goal"}');
INSERT INTO "item_history" VALUES('tsk_a2b3af60e6f893d1e8c2264fc2a69724',1,'{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:40:35.006Z","created_by":"bound-author","fields":{"basis":[],"dependencies":[],"goal_id":"gol_1aa9161a6cfc16bd17d8c409096b97f1","not_before":"2026-12-01T00:00:00Z","priority":17,"required_capabilities":["issue-reader"]},"id":"tsk_a2b3af60e6f893d1e8c2264fc2a69724","kind":"task","related_to":[],"revision":1,"schema_version":"0.4","state":"ready","tags":[],"title":"task title","updated_at":"2026-12-05T23:40:35.006Z","updated_by":"bound-author","vault_id":"58316bbbad430f119335d189b66864f5","work_key":"legacy-task"}');
INSERT INTO "item_history" VALUES('tsk_a2b3af60e6f893d1e8c2264fc2a69724',2,'{"body":"# Follow-up\nNew evidence with é.\n","created_at":"2026-12-05T23:40:35.006Z","created_by":"bound-author","fields":{"basis":[],"dependencies":[],"goal_id":"gol_1aa9161a6cfc16bd17d8c409096b97f1","not_before":"2026-12-01T00:00:00Z","priority":17,"required_capabilities":["issue-reader"]},"id":"tsk_a2b3af60e6f893d1e8c2264fc2a69724","kind":"task","related_to":[],"revision":2,"schema_version":"0.4","state":"ready","tags":[],"title":"task title","updated_at":"2026-12-05T23:40:35.007Z","updated_by":"bound-author","vault_id":"58316bbbad430f119335d189b66864f5","work_key":"legacy-task"}');
INSERT INTO "item_history" VALUES('gol_1aa9161a6cfc16bd17d8c409096b97f1',2,'{"body":"# Follow-up\nNew evidence with é.\n","created_at":"2026-12-05T23:40:35.005Z","created_by":"bound-author","fields":{"basis":[],"concern_refs":[]},"id":"gol_1aa9161a6cfc16bd17d8c409096b97f1","kind":"goal","related_to":[],"revision":2,"schema_version":"0.4","state":"active","tags":[],"title":"goal title","updated_at":"2026-12-05T23:40:35.007Z","updated_by":"bound-author","vault_id":"58316bbbad430f119335d189b66864f5","work_key":"legacy-goal"}');
INSERT INTO "item_history" VALUES('obs_458259cbf249142f7e9df42b1aad63f9',1,'{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:40:35.037Z","created_by":"other-process","fields":{"body_sha256":"f91fcaf0c704aee2677763fc812a6fba421ae6da48e435f1115901bfd87420c7","origin":{"external_id":"TEST-42","namespace":"example/team","object_type":"ticket","provider_version":"etag-1","selector":"whole","service":"issues"}},"id":"obs_458259cbf249142f7e9df42b1aad63f9","kind":"observation","related_to":[],"revision":1,"schema_version":"0.4","state":"active","tags":[],"title":"Capture by other-process","updated_at":"2026-12-05T23:40:35.037Z","updated_by":"other-process","vault_id":"58316bbbad430f119335d189b66864f5"}');
INSERT INTO "item_history" VALUES('gol_9091cd48aa0d882fa7a637789249a1b9',1,'{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:40:35.038Z","created_by":"other-process","fields":{"basis":[],"concern_refs":[]},"id":"gol_9091cd48aa0d882fa7a637789249a1b9","kind":"goal","related_to":[],"revision":1,"schema_version":"0.4","state":"active","tags":[],"title":"goal title","updated_at":"2026-12-05T23:40:35.038Z","updated_by":"other-process","vault_id":"58316bbbad430f119335d189b66864f5","work_key":"legacy-goal"}');
INSERT INTO "item_history" VALUES('gol_9091cd48aa0d882fa7a637789249a1b9',2,'{"body":"# Follow-up\nNew evidence with é.\n","created_at":"2026-12-05T23:40:35.038Z","created_by":"other-process","fields":{"basis":[],"concern_refs":[]},"id":"gol_9091cd48aa0d882fa7a637789249a1b9","kind":"goal","related_to":[],"revision":2,"schema_version":"0.4","state":"active","tags":[],"title":"goal title","updated_at":"2026-12-05T23:40:35.040Z","updated_by":"other-process","vault_id":"58316bbbad430f119335d189b66864f5","work_key":"legacy-goal"}');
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
INSERT INTO "mutation_receipts" VALUES('bound-author','legacy-observation','create_item','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"origin":{"external_id":"TEST-42","namespace":"example/team","object_type":"ticket","provider_version":"etag-1","selector":"whole","service":"issues"}},"kind":"observation","related_to":[],"state":"active","tags":[],"title":"Capture by bound-author"}','{"created":true,"item":{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:40:35.004Z","created_by":"bound-author","fields":{"body_sha256":"f91fcaf0c704aee2677763fc812a6fba421ae6da48e435f1115901bfd87420c7","origin":{"external_id":"TEST-42","namespace":"example/team","object_type":"ticket","provider_version":"etag-1","selector":"whole","service":"issues"}},"id":"obs_5f3fa6821fa64fd8c80287b243d2372c","kind":"observation","related_to":[],"revision":1,"schema_version":"0.4","state":"active","tags":[],"title":"Capture by bound-author","updated_at":"2026-12-05T23:40:35.004Z","updated_by":"bound-author","vault_id":"58316bbbad430f119335d189b66864f5"},"matched_by":"new","ref":{"id":"obs_5f3fa6821fa64fd8c80287b243d2372c","revision":1,"vault_id":"58316bbbad430f119335d189b66864f5"}}',1,'work',0);
INSERT INTO "mutation_receipts" VALUES('bound-author','legacy-goal','create_item','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"basis":[],"concern_refs":[]},"kind":"goal","related_to":[],"state":"active","tags":[],"title":"goal title","work_key":"legacy-goal"}','{"created":true,"item":{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:40:35.005Z","created_by":"bound-author","fields":{"basis":[],"concern_refs":[]},"id":"gol_1aa9161a6cfc16bd17d8c409096b97f1","kind":"goal","related_to":[],"revision":1,"schema_version":"0.4","state":"active","tags":[],"title":"goal title","updated_at":"2026-12-05T23:40:35.005Z","updated_by":"bound-author","vault_id":"58316bbbad430f119335d189b66864f5","work_key":"legacy-goal"},"matched_by":"new","ref":{"id":"gol_1aa9161a6cfc16bd17d8c409096b97f1","revision":1,"vault_id":"58316bbbad430f119335d189b66864f5"}}',2,'work',0);
INSERT INTO "mutation_receipts" VALUES('bound-author','legacy-task','create_item','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"basis":[],"dependencies":[],"goal_id":"gol_1aa9161a6cfc16bd17d8c409096b97f1","not_before":"2026-12-01T00:00:00Z","priority":17,"required_capabilities":["issue-reader"]},"kind":"task","related_to":[],"state":"ready","tags":[],"title":"task title","work_key":"legacy-task"}','{"created":true,"item":{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:40:35.006Z","created_by":"bound-author","fields":{"basis":[],"dependencies":[],"goal_id":"gol_1aa9161a6cfc16bd17d8c409096b97f1","not_before":"2026-12-01T00:00:00Z","priority":17,"required_capabilities":["issue-reader"]},"id":"tsk_a2b3af60e6f893d1e8c2264fc2a69724","kind":"task","related_to":[],"revision":1,"schema_version":"0.4","state":"ready","tags":[],"title":"task title","updated_at":"2026-12-05T23:40:35.006Z","updated_by":"bound-author","vault_id":"58316bbbad430f119335d189b66864f5","work_key":"legacy-task"},"matched_by":"new","ref":{"id":"tsk_a2b3af60e6f893d1e8c2264fc2a69724","revision":1,"vault_id":"58316bbbad430f119335d189b66864f5"}}',3,'work',0);
INSERT INTO "mutation_receipts" VALUES('bound-author','legacy-edit-task','revise_item','{"changes":{"body":"# Follow-up\nNew evidence with é.\n"},"expected_revision":1,"item_id":"tsk_a2b3af60e6f893d1e8c2264fc2a69724"}','{"item":{"body":"# Follow-up\nNew evidence with é.\n","created_at":"2026-12-05T23:40:35.006Z","created_by":"bound-author","fields":{"basis":[],"dependencies":[],"goal_id":"gol_1aa9161a6cfc16bd17d8c409096b97f1","not_before":"2026-12-01T00:00:00Z","priority":17,"required_capabilities":["issue-reader"]},"id":"tsk_a2b3af60e6f893d1e8c2264fc2a69724","kind":"task","related_to":[],"revision":2,"schema_version":"0.4","state":"ready","tags":[],"title":"task title","updated_at":"2026-12-05T23:40:35.007Z","updated_by":"bound-author","vault_id":"58316bbbad430f119335d189b66864f5","work_key":"legacy-task"},"ref":{"id":"tsk_a2b3af60e6f893d1e8c2264fc2a69724","revision":2,"vault_id":"58316bbbad430f119335d189b66864f5"}}',4,'work',0);
INSERT INTO "mutation_receipts" VALUES('bound-author','legacy-edit-goal','revise_item','{"changes":{"body":"# Follow-up\nNew evidence with é.\n"},"expected_revision":1,"item_id":"gol_1aa9161a6cfc16bd17d8c409096b97f1"}','{"item":{"body":"# Follow-up\nNew evidence with é.\n","created_at":"2026-12-05T23:40:35.005Z","created_by":"bound-author","fields":{"basis":[],"concern_refs":[]},"id":"gol_1aa9161a6cfc16bd17d8c409096b97f1","kind":"goal","related_to":[],"revision":2,"schema_version":"0.4","state":"active","tags":[],"title":"goal title","updated_at":"2026-12-05T23:40:35.007Z","updated_by":"bound-author","vault_id":"58316bbbad430f119335d189b66864f5","work_key":"legacy-goal"},"ref":{"id":"gol_1aa9161a6cfc16bd17d8c409096b97f1","revision":2,"vault_id":"58316bbbad430f119335d189b66864f5"}}',5,'work',0);
INSERT INTO "mutation_receipts" VALUES('other-process','legacy-observation','create_item','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"origin":{"external_id":"TEST-42","namespace":"example/team","object_type":"ticket","provider_version":"etag-1","selector":"whole","service":"issues"}},"kind":"observation","related_to":[],"state":"active","tags":[],"title":"Capture by other-process"}','{"created":true,"item":{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:40:35.037Z","created_by":"other-process","fields":{"body_sha256":"f91fcaf0c704aee2677763fc812a6fba421ae6da48e435f1115901bfd87420c7","origin":{"external_id":"TEST-42","namespace":"example/team","object_type":"ticket","provider_version":"etag-1","selector":"whole","service":"issues"}},"id":"obs_458259cbf249142f7e9df42b1aad63f9","kind":"observation","related_to":[],"revision":1,"schema_version":"0.4","state":"active","tags":[],"title":"Capture by other-process","updated_at":"2026-12-05T23:40:35.037Z","updated_by":"other-process","vault_id":"58316bbbad430f119335d189b66864f5"},"matched_by":"new","ref":{"id":"obs_458259cbf249142f7e9df42b1aad63f9","revision":1,"vault_id":"58316bbbad430f119335d189b66864f5"}}',6,'work',0);
INSERT INTO "mutation_receipts" VALUES('other-process','legacy-goal','create_item','{"body":"## Café\r\nOriginal exact Markdown.\n","fields":{"basis":[],"concern_refs":[]},"kind":"goal","related_to":[],"state":"active","tags":[],"title":"goal title","work_key":"legacy-goal"}','{"created":true,"item":{"body":"## Café\r\nOriginal exact Markdown.\n","created_at":"2026-12-05T23:40:35.038Z","created_by":"other-process","fields":{"basis":[],"concern_refs":[]},"id":"gol_9091cd48aa0d882fa7a637789249a1b9","kind":"goal","related_to":[],"revision":1,"schema_version":"0.4","state":"active","tags":[],"title":"goal title","updated_at":"2026-12-05T23:40:35.038Z","updated_by":"other-process","vault_id":"58316bbbad430f119335d189b66864f5","work_key":"legacy-goal"},"matched_by":"new","ref":{"id":"gol_9091cd48aa0d882fa7a637789249a1b9","revision":1,"vault_id":"58316bbbad430f119335d189b66864f5"}}',7,'work',0);
INSERT INTO "mutation_receipts" VALUES('other-process','legacy-edit-goal','revise_item','{"changes":{"body":"# Follow-up\nNew evidence with é.\n"},"expected_revision":1,"item_id":"gol_9091cd48aa0d882fa7a637789249a1b9"}','{"item":{"body":"# Follow-up\nNew evidence with é.\n","created_at":"2026-12-05T23:40:35.038Z","created_by":"other-process","fields":{"basis":[],"concern_refs":[]},"id":"gol_9091cd48aa0d882fa7a637789249a1b9","kind":"goal","related_to":[],"revision":2,"schema_version":"0.4","state":"active","tags":[],"title":"goal title","updated_at":"2026-12-05T23:40:35.040Z","updated_by":"other-process","vault_id":"58316bbbad430f119335d189b66864f5","work_key":"legacy-goal"},"ref":{"id":"gol_9091cd48aa0d882fa7a637789249a1b9","revision":2,"vault_id":"58316bbbad430f119335d189b66864f5"}}',8,'work',0);
CREATE TABLE vault_events (
            seq INTEGER PRIMARY KEY CHECK (seq > 0),
            subject_type TEXT NOT NULL,
            kind TEXT,
            id TEXT,
            revision INTEGER,
            guidance_revision INTEGER REFERENCES guidance_history (revision),
            change TEXT NOT NULL,
            FOREIGN KEY (id, revision) REFERENCES item_history (id, revision),
            CHECK (
                (subject_type = 'item' AND kind IS NOT NULL AND id IS NOT NULL
                 AND revision IS NOT NULL AND guidance_revision IS NULL)
                OR
                (subject_type = 'guidance' AND kind IS NULL AND id IS NULL
                 AND revision IS NULL AND guidance_revision IS NOT NULL)
            )
        );
INSERT INTO "vault_events" VALUES(1,'item','observation','obs_5f3fa6821fa64fd8c80287b243d2372c',1,NULL,'create');
INSERT INTO "vault_events" VALUES(2,'item','goal','gol_1aa9161a6cfc16bd17d8c409096b97f1',1,NULL,'create');
INSERT INTO "vault_events" VALUES(3,'item','task','tsk_a2b3af60e6f893d1e8c2264fc2a69724',1,NULL,'create');
INSERT INTO "vault_events" VALUES(4,'item','task','tsk_a2b3af60e6f893d1e8c2264fc2a69724',2,NULL,'update');
INSERT INTO "vault_events" VALUES(5,'item','goal','gol_1aa9161a6cfc16bd17d8c409096b97f1',2,NULL,'update');
INSERT INTO "vault_events" VALUES(6,'item','observation','obs_458259cbf249142f7e9df42b1aad63f9',1,NULL,'create');
INSERT INTO "vault_events" VALUES(7,'item','goal','gol_9091cd48aa0d882fa7a637789249a1b9',1,NULL,'create');
INSERT INTO "vault_events" VALUES(8,'item','goal','gol_9091cd48aa0d882fa7a637789249a1b9',2,NULL,'update');
CREATE TABLE vault_metadata (
                singleton INTEGER PRIMARY KEY,
                vault_id TEXT NOT NULL,
                instance_epoch TEXT NOT NULL
            );
INSERT INTO "vault_metadata" VALUES(1,'58316bbbad430f119335d189b66864f5','ba04791fa8364be93f7d944c838a2447');
CREATE TRIGGER vault_metadata_singleton_insert
                AFTER INSERT ON vault_metadata WHEN NEW.singleton <> 1
                BEGIN SELECT RAISE(ABORT, 'vault metadata key must be 1'); END;
CREATE TRIGGER vault_metadata_singleton_update
                AFTER UPDATE ON vault_metadata WHEN NEW.singleton <> 1
                BEGIN SELECT RAISE(ABORT, 'vault metadata key must be 1'); END;
COMMIT;
