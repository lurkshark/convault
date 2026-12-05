use std::fs;
use std::path::Path;
use std::time::SystemTime;

use rusqlite::{Connection, OpenFlags};
use serde_json::json;
use vault::{
    AddObservation, AttemptOutcome, Changes, CheckpointConsumer, ClaimNextTask, CompleteTask,
    EnsureGoal, EnsureTask, ImportBatch, ImportConflict, ImportConflictCode, ImportSubject, Mode,
    Observation, ObservationResult, ObservationState, ReadItem, Record, ReleaseClaim,
    ReleasedTaskState, SearchText, SetObservationState, SnapshotLimits, TaskState, Vault,
    VaultError,
};

mod support;
use support::TestDirectory;

const DATABASE: &str = "vault.sqlite3";
const PRIOR_BACKUP: &str = "vault.pre-migration.sqlite3";
const PRE_DISCOVERY: &[u8] = include_bytes!("fixtures/pre-discovery-vault.sqlite3");
const ACTOR: &str = "recovery-worker";
const IMPORT_REQUEST: &str = "reviewed-import";

fn capture(key: &str) -> AddObservation {
    serde_json::from_value(json!({
        "title": "Checkout trace", "body": "The café checkout regression passed.",
        "source": {"service": "logs", "namespace": "checkout", "object_type": "run", "object_id": key},
        "request_id": key
    }))
    .unwrap()
}

fn read_db(path: &Path) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

#[test]
fn test_vlt_031_restores_committed_wal_history_and_revokes_ownership() {
    let root = TestDirectory::new();
    let path = root.create_subdirectory("source");
    let source = Vault::initialize(&path).unwrap();
    let worker = source.session(ACTOR, Mode::Work);
    let main = path.join(DATABASE);
    // Pin a reader before the writes so an automatic checkpoint cannot copy them
    // into the main file and let a main-file-only backup pass this eval.
    let pinned = read_db(&main);
    let journal: String = pinned
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .unwrap();
    assert_eq!(journal, "wal");
    pinned.execute_batch("BEGIN").unwrap();
    let read_count = || {
        pinned
            .query_row("SELECT count(*) FROM record_versions", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap()
    };
    let starting_count = read_count();

    let observation = worker
        .add_observation(capture("before-backup"))
        .unwrap()
        .item;
    let archived = worker
        .set_observation_state(SetObservationState {
            item_id: observation.id.clone(),
            expected_revision: observation.revision,
            state: ObservationState::Archived,
            request_id: "archive".into(),
        })
        .unwrap()
        .item;
    let goal_args: EnsureGoal = serde_json::from_value(json!({
        "dedupe_key": "checkout", "title": "Review checkout", "outcome": "A verified retry",
        "acceptance_criteria": ["Review the regression trace"], "request_id": "goal"
    }))
    .unwrap();
    let goal = worker.ensure_goal(goal_args).unwrap().item;
    let mut batch = ImportBatch {
        snapshot: worker.export_snapshot(SnapshotLimits::default()).unwrap(),
        adopt_policy: false,
    };
    batch
        .snapshot
        .records
        .iter_mut()
        .find(|entry| entry.record["id"] == goal.id)
        .unwrap()
        .record["title"] = json!("Review checkout retry");
    let plan = worker.plan_import(&batch).unwrap();
    assert!(plan.conflicts.is_empty(), "{plan:?}");
    let imported = worker.apply_import(&batch, &plan, IMPORT_REQUEST).unwrap();
    let import_receipt = worker.get_request_receipt(IMPORT_REQUEST).unwrap().unwrap();

    let task_args: EnsureTask = serde_json::from_value(json!({
        "goal_id": goal.id, "dedupe_key": "inspect", "title": "Inspect the trace",
        "action": "Review the checkout output", "expected_result": "A reviewed trace",
        "request_id": "task"
    }))
    .unwrap();
    let ready = worker.ensure_task(task_args).unwrap().item;
    let now = SystemTime::now();
    let clock = || now;
    let claim = |key: &str| {
        worker
            .claim_next_task_with_clock(
                ClaimNextTask {
                    capabilities: None,
                    lease_seconds: 3600,
                    request_id: key.into(),
                },
                &clock,
            )
            .unwrap()
            .unwrap()
    };
    let first = claim("first-claim");
    worker
        .release_claim_with_clock(
            ReleaseClaim {
                task_id: ready.id.clone(),
                claim_token: first.claim.token,
                next_state: ReleasedTaskState::Ready,
                reason: "Waited for a refreshed trace.".into(),
                not_before: None,
                request_id: "release".into(),
            },
            &clock,
        )
        .unwrap();
    let held = claim("live-claim");
    assert_eq!(held.task.id, ready.id);
    let live = worker
        .read_live_claim_with_clock(&ready.id, &clock)
        .unwrap();
    assert_eq!(live.as_ref().unwrap().attempt_id, held.claim.attempt_id);
    let pinned_execution = worker
        .read_task_execution(ReadItem {
            item_id: ready.id.clone(),
            revision: Some(held.task.revision),
        })
        .unwrap();
    let attempts = worker.list_task_attempts(&ready.id).unwrap();
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0].outcome, Some(AttemptOutcome::Released));
    assert_eq!(attempts[1].outcome, None);
    let feed = worker.changes(Changes::default()).unwrap();
    let checkpoint = CheckpointConsumer {
        consumer_id: "checkout-feed".into(),
        cursor: feed.next_cursor.clone(),
        expected_cursor: None,
        request_id: "source-checkpoint".into(),
    };
    worker.checkpoint_consumer(checkpoint.clone()).unwrap();
    assert_eq!(read_count(), starting_count);
    let main_only = root.create_subdirectory("main-only").join(DATABASE);
    fs::copy(&main, &main_only).unwrap();
    let copied_main = read_db(&main_only);
    if copied_main.table_exists(None, "record_heads").unwrap() {
        let contains_capture: bool = copied_main
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM record_heads WHERE item_id = ?1)",
                [&observation.id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(
            !contains_capture,
            "the new capture must still be in the WAL"
        );
    }

    let backup = root.0.join("checkout-backup.sqlite3");
    source.backup(&backup).expect("back up the open WAL vault");
    let published = fs::read(&backup).unwrap();
    let later = worker
        .add_observation(capture("after-backup"))
        .unwrap()
        .item;
    assert!(
        source.backup(&backup).is_err(),
        "backup must not overwrite a file"
    );
    assert_eq!(fs::read(&backup).unwrap(), published);

    // Move a copy of only the published file out of its original directory.
    let standalone = root
        .create_subdirectory("standalone")
        .join("snapshot.sqlite3");
    fs::copy(&backup, &standalone).unwrap();
    let destination = root.0.join("restored");
    let restored =
        Vault::restore(&standalone, &destination).expect("restore a standalone snapshot");
    assert_eq!(restored.id(), source.id());
    assert_ne!(restored.change_log_epoch(), source.change_log_epoch());
    assert_eq!(fs::read(&standalone).unwrap(), published);

    let reopened = Vault::open(&destination).unwrap();
    assert_eq!(reopened.id(), restored.id());
    assert_eq!(reopened.change_log_epoch(), restored.change_log_epoch());
    let recovered = reopened.session(ACTOR, Mode::Work);
    assert_eq!(
        recovered
            .read_item(&observation.id, Some(observation.revision))
            .unwrap(),
        observation,
    );
    assert_eq!(
        recovered.read_item(&observation.id, None).unwrap(),
        archived
    );
    assert!(matches!(
        recovered.read_item(&later.id, None),
        Err(VaultError::MissingItem { item_id }) if item_id == later.id
    ));
    let current_task = ReadItem {
        item_id: ready.id.clone(),
        revision: None,
    };
    let claimed_task = ReadItem {
        revision: Some(held.task.revision),
        ..current_task.clone()
    };
    assert_eq!(
        recovered.read_record(claimed_task.clone()).unwrap(),
        Record::Task(held.task.clone()),
    );
    assert_eq!(
        recovered.read_task_execution(claimed_task).unwrap(),
        pinned_execution
    );
    let Record::Task(blocked) = recovered.read_record(current_task.clone()).unwrap() else {
        panic!("expected the restored task");
    };
    assert_eq!(blocked.state, TaskState::Blocked);
    assert!(blocked.revision > held.task.revision);
    assert_eq!(blocked.content_revision, held.task.content_revision);
    assert_eq!(blocked.payload, held.task.payload);
    assert!(
        recovered
            .read_task_execution(current_task)
            .unwrap()
            .claim_summary
            .is_none()
    );
    assert_eq!(
        recovered
            .read_live_claim_with_clock(&ready.id, &clock)
            .unwrap(),
        None
    );

    let history = recovered.list_task_attempts(&ready.id).unwrap();
    let [released, revoked] = history.as_slice() else {
        panic!("expected both attempts after restore, got {history:?}");
    };
    assert_eq!(released, &attempts[0]);
    assert_eq!(revoked.outcome, Some(AttemptOutcome::Revoked));
    assert!(revoked.finished_at.is_some());
    assert_eq!(
        *revoked,
        vault::TaskAttempt {
            outcome: revoked.outcome,
            finished_at: revoked.finished_at.clone(),
            ..attempts[1].clone()
        }
    );

    assert_eq!(
        recovered.get_request_receipt(IMPORT_REQUEST).unwrap(),
        Some(import_receipt)
    );
    let restored_feed = recovered.changes(Changes::default()).unwrap();
    for key in [IMPORT_REQUEST, "unseen-import-request"] {
        let rejected = recovered.apply_import(&batch, &plan, key);
        assert!(
            matches!(&rejected, Err(VaultError::ImportRejected { conflicts })
            if conflicts.contains(&ImportConflict {
                subject: ImportSubject::Batch,
                code: ImportConflictCode::DestinationMismatch,
            })),
            "old epoch import with request {key} returned {rejected:?}"
        );
    }
    assert!(
        recovered
            .get_request_receipt("unseen-import-request")
            .unwrap()
            .is_none()
    );
    assert_eq!(
        recovered.changes(Changes::default()).unwrap(),
        restored_feed
    );
    assert!(restored_feed.changes.starts_with(&feed.changes));

    assert_eq!(
        recovered
            .get_consumer_checkpoint(&checkpoint.consumer_id)
            .unwrap(),
        None
    );
    assert!(matches!(
        recovered.changes(Changes {
            after: Some(feed.next_cursor),
            ..Changes::default()
        }),
        Err(VaultError::ValidationError { field: "after" })
    ));
    assert!(matches!(
        recovered.checkpoint_consumer(CheckpointConsumer {
            request_id: "try-old-cursor".into(),
            ..checkpoint.clone()
        }),
        Err(VaultError::ValidationError { field: "cursor" })
    ));
    let fresh = recovered
        .checkpoint_consumer(CheckpointConsumer {
            cursor: restored_feed.next_cursor.clone(),
            request_id: "new-checkpoint".into(),
            ..checkpoint.clone()
        })
        .unwrap();
    assert_eq!(fresh.cursor, restored_feed.next_cursor);

    let complete: CompleteTask = serde_json::from_value(json!({
        "task_id": ready.id, "claim_token": held.claim.token,
        "result": {"summary": "Reviewed checkout on the source."}, "request_id": "complete"
    }))
    .unwrap();
    assert!(matches!(
        recovered.complete_task_with_clock(complete.clone(), &clock),
        Err(VaultError::ClaimReplaced { task_id }) if task_id == ready.id
    ));
    assert_eq!(
        worker
            .get_consumer_checkpoint(&checkpoint.consumer_id)
            .unwrap(),
        Some(checkpoint.cursor)
    );
    assert_eq!(
        worker.apply_import(&batch, &plan, IMPORT_REQUEST).unwrap(),
        imported
    );
    assert_eq!(
        worker
            .read_live_claim_with_clock(&ready.id, &clock)
            .unwrap(),
        live
    );
    assert_eq!(worker.list_task_attempts(&ready.id).unwrap(), attempts);
    assert_eq!(
        worker
            .complete_task_with_clock(complete, &clock)
            .unwrap()
            .task
            .state,
        TaskState::Done,
    );
}

#[test]
fn test_vlt_031_failed_operations_leave_destinations_unpublished() {
    let root = TestDirectory::new();
    let source_path = root.create_subdirectory("source");
    let vault = Vault::initialize(&source_path).unwrap();
    let worker = vault.session(ACTOR, Mode::Work);
    let item = worker.add_observation(capture("kept")).unwrap().item;
    let before = worker.changes(Changes::default()).unwrap();

    let parent_file = root.0.join("parent-is-a-file");
    fs::write(&parent_file, b"existing contents").unwrap();
    let unusable_path = parent_file.join("backup.sqlite3");
    assert!(vault.backup(&unusable_path).is_err());
    assert!(!unusable_path.exists());
    assert_eq!(fs::read(parent_file).unwrap(), b"existing contents");

    let broken = root.0.join("unrelated.sqlite3");
    let unrelated = Connection::open(&broken).unwrap();
    unrelated
        .execute_batch("CREATE TABLE unrelated (value INTEGER); INSERT INTO unrelated VALUES (42);")
        .unwrap();
    drop(unrelated);
    let before_restore = fs::read(&broken).unwrap();
    let destination = root.0.join("retry-restore");
    assert!(Vault::restore(&broken, &destination).is_err());
    assert!(matches!(
        Vault::open(&destination),
        Err(VaultError::MissingVault)
    ));
    assert_eq!(fs::read(&broken).unwrap(), before_restore);

    let backup = root.0.join("sound.sqlite3");
    // Prepare this fixture independently of Vault::backup so the restore test
    // can exercise a valid snapshot even when the vault backup API is unavailable.
    read_db(&source_path.join(DATABASE))
        .backup(rusqlite::MAIN_DB, &backup, rusqlite::backup::NO_PROGRESS)
        .unwrap();
    assert!(Vault::restore(&backup, &source_path).is_err());
    let original = Vault::open(&source_path).unwrap();
    assert_eq!(original.id(), vault.id());
    assert_eq!(original.change_log_epoch(), vault.change_log_epoch());
    assert_eq!(worker.changes(Changes::default()).unwrap(), before);

    let restored = Vault::restore(&backup, &destination).expect("retry the same destination");
    assert_eq!(
        restored
            .session(ACTOR, Mode::Read)
            .read_item(&item.id, None)
            .unwrap(),
        item
    );
}

fn schema_version(database: &Connection) -> i64 {
    database
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap()
}

fn schema(database: &Connection) -> Vec<(String, String, Option<String>)> {
    database
        .prepare("SELECT type, name, sql FROM sqlite_schema ORDER BY type, name")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn identity(database: &Connection) -> (String, String) {
    database
        .query_row(
            "SELECT vault_id, change_log_epoch FROM vault_meta",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
}

fn original_capture(database: &Connection) -> ObservationResult {
    let json: String = database
        .query_row(
            "SELECT result_json FROM request_receipts
             WHERE actor = 'legacy-collector' AND request_id = 'legacy-marigold-capture'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    serde_json::from_str(&json).unwrap()
}

fn check_legacy_upgrade(upgrade: fn(&Path) -> Result<Vault, VaultError>) {
    let root = TestDirectory::new();
    let legacy = root.create_subdirectory("legacy");
    let database = legacy.join(DATABASE);
    fs::write(&database, PRE_DISCOVERY).unwrap();
    let before = read_db(&database);
    let before_schema = schema(&before);
    let before_identity = identity(&before);
    let original = original_capture(&before);
    assert_eq!(schema_version(&before), 0);
    drop(before);

    let upgraded = upgrade(&legacy).expect("upgrade a supported unversioned vault");
    assert_eq!(upgraded.id().as_str(), before_identity.0);
    assert_eq!(upgraded.change_log_epoch().as_str(), before_identity.1);

    let backup = legacy.join(PRIOR_BACKUP);
    let saved_bytes = fs::read(&backup).expect("retain the pre-migration database");
    let isolated = root.create_subdirectory("isolated").join("prior.sqlite3");
    fs::copy(&backup, &isolated).unwrap();
    let saved = read_db(&isolated);
    assert_eq!(schema_version(&saved), 0);
    assert_eq!(schema(&saved), before_schema);
    assert_eq!(identity(&saved), before_identity);
    assert_eq!(original_capture(&saved), original);
    let historical: String = saved
        .query_row(
            "SELECT record_json FROM record_versions WHERE item_id = ?1 AND revision = ?2",
            rusqlite::params![
                original.item.id,
                i64::try_from(original.item.revision).unwrap()
            ],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Observation>(&historical).unwrap(),
        original.item
    );

    let read = upgraded.session("legacy-collector", Mode::Read);
    assert_eq!(
        read.read_item(&original.item.id, Some(original.item.revision))
            .unwrap(),
        original.item
    );
    assert_eq!(
        read.get_receipt("legacy-marigold-capture")
            .unwrap()
            .unwrap()
            .result,
        original
    );
    let search = read
        .search_text(SearchText {
            query: "marigold".into(),
            kind: None,
            goal_id: None,
            cursor: None,
            limit: 10,
        })
        .unwrap();
    assert_eq!(search.items.len(), 1);
    assert_eq!(search.items[0].id, original.item.id);

    let later = upgraded
        .session(ACTOR, Mode::Work)
        .add_observation(capture("after-migration"))
        .unwrap()
        .item;
    let current = read_db(&database);
    let upgraded_version = schema_version(&current);
    assert!(upgraded_version > 0);
    let fresh_path = root.0.join("fresh");
    let fresh = Vault::initialize(&fresh_path).unwrap();
    assert_eq!(
        upgraded_version,
        schema_version(&read_db(&fresh_path.join(DATABASE)))
    );
    assert!(!fresh_path.join(PRIOR_BACKUP).exists());
    assert_ne!(fresh.id(), upgraded.id());

    let schema_cookie = || -> i64 {
        current
            .pragma_query_value(None, "schema_version", |row| row.get(0))
            .unwrap()
    };
    let upgraded_cookie = schema_cookie();
    for open in [Vault::open, Vault::initialize] {
        let again = open(&legacy).expect("open a current vault");
        assert_eq!(again.id(), upgraded.id());
        assert_eq!(again.change_log_epoch(), upgraded.change_log_epoch());
        assert_eq!(
            again
                .session(ACTOR, Mode::Read)
                .read_item(&later.id, None)
                .unwrap(),
            later
        );
        assert_eq!(schema_version(&current), upgraded_version);
        assert_eq!(schema_cookie(), upgraded_cookie);
        assert_eq!(fs::read(&backup).unwrap(), saved_bytes);
        assert_eq!(open(&fresh_path).unwrap().id(), fresh.id());
        assert!(!fresh_path.join(PRIOR_BACKUP).exists());
    }
}

#[test]
fn test_vlt_032_open_upgrades_a_legacy_database_with_an_independent_prior_copy() {
    check_legacy_upgrade(Vault::open);
}

#[test]
fn test_vlt_032_initialize_upgrades_a_legacy_database_with_an_independent_prior_copy() {
    check_legacy_upgrade(Vault::initialize);
}

#[test]
fn test_vlt_032_unavailable_backup_leaves_the_legacy_database_eligible_for_retry() {
    let root = TestDirectory::new();
    let database = root.0.join(DATABASE);
    fs::write(&database, PRE_DISCOVERY).unwrap();
    let before = read_db(&database);
    let before_schema = schema(&before);
    let before_identity = identity(&before);
    let original = original_capture(&before);
    drop(before);

    // A directory at the publication path prevents a backup without relying on
    // filesystem permissions or leaving a file that could be mistaken for a backup.
    let occupied = root.create_subdirectory(PRIOR_BACKUP);
    fs::write(occupied.join("keep"), b"existing contents").unwrap();
    let result = Vault::open(&root.0);
    assert_eq!(
        fs::read(occupied.join("keep")).unwrap(),
        b"existing contents"
    );
    let still_legacy = read_db(&database);
    assert!(
        schema(&still_legacy) == before_schema,
        "schema changed without a prior backup"
    );
    assert_eq!(schema_version(&still_legacy), 0);
    assert_eq!(identity(&still_legacy), before_identity);
    assert_eq!(original_capture(&still_legacy), original);
    assert!(result.is_err(), "open succeeded without a prior backup");
    drop(still_legacy);

    fs::rename(&occupied, root.0.join("moved-aside")).unwrap();
    let upgraded = Vault::open(&root.0).expect("retry migration after removing the obstruction");
    assert_eq!(upgraded.id().as_str(), before_identity.0);
    assert_eq!(original_capture(&read_db(&occupied)), original);
}

#[test]
fn test_vlt_032_upgrade_versions_an_unversioned_vault_with_a_complete_schema() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let original = vault
        .session(ACTOR, Mode::Work)
        .add_observation(capture("retained"))
        .unwrap();
    let path = root.0.join(DATABASE);
    let marker = Connection::open(&path).unwrap();
    let current_schema = schema(&marker);
    // The most recent legacy vaults have the complete schema but no version marker.
    marker.pragma_update(None, "user_version", 0).unwrap();
    drop(marker);
    drop(vault);

    let upgraded = Vault::open(&root.0).unwrap();
    let backup = read_db(&root.0.join(PRIOR_BACKUP));
    assert_eq!(schema_version(&backup), 0);
    assert_eq!(schema(&backup), current_schema);
    assert!(schema_version(&read_db(&path)) > 0);
    let work = upgraded.session(ACTOR, Mode::Work);
    assert_eq!(
        work.read_item(&original.item.id, None).unwrap(),
        original.item
    );
    assert_eq!(work.add_observation(capture("retained")).unwrap(), original);
}

#[test]
fn test_vlt_032_unknown_future_version_is_refused_without_mutation() {
    let root = TestDirectory::new();
    let path = root.0.join(DATABASE);
    fs::write(&path, PRE_DISCOVERY).unwrap();
    let writable = Connection::open(&path).unwrap();
    // Start in rollback journal mode so an early attempt to enable WAL is detectable.
    let journal: String = writable
        .pragma_update_and_check(None, "journal_mode", "DELETE", |row| row.get(0))
        .unwrap();
    assert_eq!(journal, "delete");
    let future = 32_767_i64;
    writable
        .pragma_update(None, "user_version", future)
        .unwrap();
    drop(writable);
    let before = fs::read(&path).unwrap();
    for open in [Vault::open, Vault::initialize] {
        let outcome = open(&root.0);
        assert!(
            matches!(&outcome, Err(VaultError::UnsupportedSchemaVersion { version }) if *version == future),
            "future version returned {outcome:?}"
        );
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(!root.0.join(PRIOR_BACKUP).exists());
    }
}

#[test]
fn test_vlt_032_failing_schema_upgrade_rolls_back_and_keeps_the_prior_copy() {
    let root = TestDirectory::new();
    let path = root.0.join(DATABASE);
    fs::write(&path, PRE_DISCOVERY).unwrap();
    let legacy = Connection::open(&path).unwrap();
    // The discovery migration creates tables before installing its search view.
    // A local table with that name makes the later DDL statement fail.
    legacy
        .execute("CREATE TABLE record_search_text (local_note TEXT)", [])
        .unwrap();
    let original_schema = schema(&legacy);
    let capture = original_capture(&legacy);
    drop(legacy);

    Vault::open(&root.0).expect_err("migration must report the schema collision");
    for copy in [path, root.0.join(PRIOR_BACKUP)] {
        let db = read_db(&copy);
        assert_eq!(schema_version(&db), 0);
        assert_eq!(schema(&db), original_schema);
        assert_eq!(original_capture(&db), capture);
    }
}
