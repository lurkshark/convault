use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use context_vault::{VaultGrant as Grant, VaultStore};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let root = std::env::temp_dir().join(format!(
                "cv-recovery-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&root) {
                Ok(()) => return Self(root),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("{error}"),
            }
        }
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn cli(command: &str, vault: &Path, extra: Option<(&str, &Path)>, expected_success: bool) -> Value {
    let mut cli = Command::new(env!("CARGO_BIN_EXE_cv"));
    cli.arg(command).arg("--vault").arg(vault);
    if let Some((flag, path)) = extra {
        cli.arg(flag).arg(path);
    }
    let result = cli.output().unwrap();
    assert_eq!(
        result.status.success(),
        expected_success,
        "{cli:?}\n{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let json = if result.stdout.is_empty() {
        &result.stderr
    } else {
        &result.stdout
    };
    serde_json::from_slice(json).unwrap()
}

fn call(store: &mut VaultStore, actor: &str, grant: Grant, operation: &str, args: Value) -> Value {
    store.dispatch(operation, &args, actor, &[grant]).unwrap()
}

fn ok(reply: Value) -> Value {
    assert_eq!(reply["ok"], true, "{reply}");
    reply["value"].clone()
}

fn read(store: &mut VaultStore, reference: &Value, exact: bool) -> Value {
    let mut args = json!({"item_id": reference["id"]});
    if exact {
        args["revision"] = reference["revision"].clone();
    }
    ok(call(store, "reader", Grant::Read, "get_item", args))["item"].clone()
}

fn create_work(store: &mut VaultStore, kind: &str, name: &str, fields: Value) -> Value {
    ok(call(
        store,
        "planner",
        Grant::Work,
        "create_item",
        json!({
            "kind":kind, "title":name, "body":"Check the provider first.",
            "work_key":name, "fields":fields, "request_id":name,
        }),
    ))["ref"]
        .clone()
}

fn task(store: &mut VaultStore, goal: &Value, name: &str) -> Value {
    create_work(
        store,
        "task",
        name,
        json!({
            "goal_id":goal["id"],"dependencies":[],"basis":[],
            "required_capabilities":[name], "priority":0
        }),
    )
}

fn peek(store: &mut VaultStore) -> Value {
    ok(call(
        store,
        "reader",
        Grant::Read,
        "peek_next_task",
        json!({"capabilities":["claimed","ready"]}),
    ))
}

fn state(
    store: &mut VaultStore,
    row: &Value,
    status: &str,
    request: &str,
    note: &str,
    reconcile: bool,
    grant: Grant,
) -> Value {
    call(
        store,
        "planner",
        grant,
        "set_state",
        json!({
            "item_id":row["id"], "expected_revision":row["revision"], "state":status,
            "request_id":request, "note":note, "reconcile":reconcile,
        }),
    )
}

#[test]
fn test_cv_038_keeps_committed_wal_pages_and_backs_up_the_prior_schema() {
    let tmp = Temp::new();
    let source = tmp.0.join("source");
    let mut store = VaultStore::initialize(&source).unwrap();
    let db_path = source.join("vault.sqlite3");
    let reader = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    let count: i64 = reader
        .query_row("SELECT count(*) FROM current_items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 0);
    let goal = create_work(
        &mut store,
        "goal",
        "Wal committed",
        json!({"concern_refs":[],"basis":[]}),
    );
    assert!(
        fs::metadata(source.join("vault.sqlite3-wal"))
            .unwrap()
            .len()
            > 32
    );
    let output = tmp.0.join("backup.sqlite3");
    cli("backup", &source, Some(("--output", &output)), true);
    let artifact = Connection::open_with_flags(&output, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let present: String = artifact
        .query_row("SELECT id FROM current_items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(present, goal["id"].as_str().unwrap());
    let integrity: String = artifact
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let violations: i64 = artifact
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(violations, 0);
    assert_eq!(
        artifact
            .pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))
            .unwrap(),
        store.info().unwrap().schema_version
    );
    let hash_bytes = fs::read(&output).unwrap();
    cli("backup", &source, Some(("--output", &output)), false);
    assert_eq!(fs::read(&output).unwrap(), hash_bytes);
    drop(reader);
    drop(store);

    // No scripts exist. Dropping these two empty tables recreates the schema-12
    // layout while preserving the committed domain rows, vault ID and epoch.
    let downgraded = Connection::open(&db_path).unwrap();
    downgraded
        .execute_batch(
            "DROP TABLE current_scripts; DROP TABLE script_history; PRAGMA user_version = 12;",
        )
        .unwrap();
    drop(downgraded);
    let upgraded = cli("info", &source, None, true);
    assert!(upgraded["schema_version"].as_u64().unwrap() > 12);
    let prior = source.join("vault.pre-migration-v12.sqlite3");
    let prior = Connection::open_with_flags(prior, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let version: u32 = prior
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    let id: String = prior
        .query_row("SELECT id FROM current_items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 12);
    assert_eq!(id, goal["id"].as_str().unwrap());
    let mut reopened = VaultStore::open(&source).unwrap();
    assert_eq!(read(&mut reopened, &goal, true)["title"], "Wal committed");
}

#[test]
fn test_cv_039_cv_040_restores_exact_history_and_requires_two_explicit_work_decisions() {
    let tmp = Temp::new();
    let src = tmp.0.join("source");
    let mut store = VaultStore::initialize(&src).unwrap();
    let goal = create_work(
        &mut store,
        "goal",
        "One goal",
        json!({"concern_refs":[],"basis":[]}),
    );
    let claimed = task(&mut store, &goal, "claimed");
    let ready = task(&mut store, &goal, "ready");
    let dependent = create_work(
        &mut store,
        "task",
        "dependent",
        json!({
            "goal_id":goal["id"], "dependencies":[ready["id"]], "basis":[],
            "required_capabilities":["dependent"], "priority":0
        }),
    );
    let paused = create_work(
        &mut store,
        "goal",
        "Already paused",
        json!({"concern_refs":[],"basis":[]}),
    );
    let blocked = task(&mut store, &paused, "already-blocked");
    let paused = read(&mut store, &paused, false);
    let paused = ok(state(
        &mut store,
        &paused,
        "paused",
        "initial-pause",
        "",
        false,
        Grant::Work,
    ))["ref"]
        .clone();
    let blocked = read(&mut store, &blocked, false);
    let blocked = ok(state(
        &mut store,
        &blocked,
        "blocked",
        "initial-block",
        "",
        false,
        Grant::Work,
    ))["ref"]
        .clone();
    let terminal = task(&mut store, &goal, "terminal");
    let terminal_record = read(&mut store, &terminal, false);
    let terminal = ok(state(
        &mut store,
        &terminal_record,
        "cancelled",
        "cancel-terminal",
        "",
        false,
        Grant::Work,
    ))["item"]
        .clone();
    let lease = ok(call(
        &mut store,
        "owner",
        Grant::Work,
        "claim_next_task",
        json!({"capabilities":["claimed"],"request_id":"take"}),
    ));
    assert_eq!(lease["task_ref"]["id"], claimed["id"]);
    let page = ok(call(
        &mut store,
        "planner",
        Grant::Read,
        "changes",
        json!({"subscription":"fixture","filters":{}}),
    ));
    let cursor = page["checkpoint_cursor"].clone();
    ok(call(
        &mut store,
        "planner",
        Grant::Work,
        "put_checkpoint",
        json!({
            "consumer":"fixture","filters":{},"processor_version":"1","expected_version":0,
            "cursor":cursor,"request_id":"checkpoint"
        }),
    ));
    let before = store.info().unwrap();
    let output = tmp.0.join("backup.sqlite3");
    cli("backup", &src, Some(("--output", &output)), true);
    let restored = tmp.0.join("restored");
    cli("restore", &restored, Some(("--from", &output)), true);
    cli("restore", &restored, Some(("--from", &output)), false);
    let mut restored = VaultStore::open(&restored).unwrap();
    let after = restored.info().unwrap();
    assert_eq!(before.vault_id, after.vault_id);
    assert_ne!(before.instance_epoch, after.instance_epoch);

    let g = read(&mut restored, &goal, false);
    let c = read(&mut restored, &claimed, false);
    let r = read(&mut restored, &ready, false);
    for (item, original, held) in [
        (&g, "active", "paused"),
        (&c, "claimed", "blocked"),
        (&r, "ready", "blocked"),
    ] {
        assert_eq!(item["state"], held);
        assert_eq!(item["recovery"]["required"], true);
        assert_eq!(item["recovery"]["previous_state"], original);
        assert_eq!(item["recovery"]["snapshot_epoch"], before.instance_epoch);
    }
    assert_eq!(
        read(&mut restored, &lease["task_ref"], true)["state"],
        "claimed"
    );
    assert_eq!(read(&mut restored, &ready, true)["state"], "ready");
    for (reference, prior_state) in [(&paused, "paused"), (&blocked, "blocked")] {
        let current = read(&mut restored, reference, false);
        assert_eq!(current["state"], prior_state);
        assert_eq!(current["recovery"]["required"], true);
        assert_eq!(current["recovery"]["previous_state"], prior_state);
        assert_eq!(current["recovery"]["snapshot_epoch"], before.instance_epoch);
        assert_eq!(
            current["revision"].as_i64().unwrap(),
            reference["revision"].as_i64().unwrap() + 1
        );
    }
    let terminal_ref = json!({"id":terminal["id"], "revision":terminal["revision"]});
    assert_eq!(read(&mut restored, &terminal_ref, false), terminal);
    let replay = call(
        &mut restored,
        "owner",
        Grant::Work,
        "claim_next_task",
        json!({"capabilities":["claimed"],"request_id":"take"}),
    );
    assert_eq!(replay["receipt"]["replayed"], true);
    assert_eq!(replay["value"], lease);
    let checkpoint = ok(call(
        &mut restored,
        "planner",
        Grant::Read,
        "get_checkpoint",
        json!({"consumer":"fixture","filters":{},"processor_version":"1"}),
    ));
    assert!(checkpoint["cursor"].is_null());
    let stale = call(
        &mut restored,
        "planner",
        Grant::Read,
        "changes",
        json!({"subscription":"fixture","filters":{},"cursor":cursor}),
    );
    assert_eq!(stale["ok"], false);
    let stale = call(
        &mut restored,
        "owner",
        Grant::Work,
        "renew_claim",
        json!({
            "task_id":claimed["id"],"attempt_id":lease["attempt_id"],"token":lease["token"],"request_id":"old-token"
        }),
    );
    assert_eq!(stale["ok"], false);
    let status = ok(call(
        &mut restored,
        "owner",
        Grant::Read,
        "get_claim_status",
        json!({"task_id":claimed["id"],"attempt_id":lease["attempt_id"]}),
    ));
    assert_eq!(status["status"], "revoked");
    assert!(peek(&mut restored).is_null());
    assert_eq!(
        state(
            &mut restored,
            &r,
            "ready",
            "ordinary-task",
            "",
            false,
            Grant::Work
        )["error"]["code"],
        "RECOVERY_REQUIRED"
    );
    let revised = ok(call(
        &mut restored,
        "planner",
        Grant::Work,
        "revise_item",
        json!({
            "item_id":r["id"], "expected_revision":r["revision"], "changes":{"title":"Recheck existing draft"},
            "request_id":"revise-held-task"
        }),
    ));
    let stale = state(
        &mut restored,
        &r,
        "ready",
        "stale-reconcile",
        "Provider checked.",
        true,
        Grant::Work,
    );
    assert_eq!(stale["error"]["code"], "REVISION_CONFLICT");
    assert_eq!(read(&mut restored, &ready, false), revised["item"]);
    let r = revised["item"].clone();
    assert_eq!(r["recovery"]["required"], true);
    assert_eq!(r["state"], "blocked");
    let finish = call(
        &mut restored,
        "planner",
        Grant::Work,
        "finish_goal",
        json!({
            "goal_id": g["id"], "expected_revision":g["revision"],"expected_guidance_revision":1,
            "completion_note":"Provider checked.", "result_refs":[], "request_id":"finish-held"
        }),
    );
    assert_eq!(finish["error"]["code"], "RECOVERY_REQUIRED");

    assert_eq!(
        state(
            &mut restored,
            &g,
            "active",
            "ordinary",
            "",
            false,
            Grant::Work
        )["error"]["code"],
        "RECOVERY_REQUIRED"
    );
    assert_eq!(
        state(
            &mut restored,
            &g,
            "active",
            "no-note",
            "  ",
            true,
            Grant::Work
        )["ok"],
        false
    );
    assert_eq!(
        state(
            &mut restored,
            &g,
            "active",
            "policy",
            "Verified.",
            true,
            Grant::Policy
        )["error"]["code"],
        "CAPABILITY_DENIED"
    );
    let cancel_goal = state(
        &mut restored,
        &g,
        "cancelled",
        "premature-cancel",
        "Check pending children.",
        true,
        Grant::Work,
    );
    assert_eq!(cancel_goal["error"]["code"], "VALIDATION_ERROR");
    assert_eq!(read(&mut restored, &goal, false), g);
    let go = ok(state(
        &mut restored,
        &g,
        "active",
        "reconcile-goal",
        "Provider checked.",
        true,
        Grant::Work,
    ));
    assert_eq!(go["item"]["recovery"]["required"], false);
    assert!(peek(&mut restored).is_null());

    let done = ok(state(
        &mut restored,
        &c,
        "cancelled",
        "close-claimed",
        "Existing draft found.",
        true,
        Grant::Work,
    ));
    assert_eq!(done["item"]["state"], "cancelled");
    let cleared = ok(state(
        &mut restored,
        &r,
        "blocked",
        "clear-ready-hold",
        "Draft can be reviewed.",
        true,
        Grant::Work,
    ));
    assert_eq!(cleared["item"]["recovery"]["required"], false);
    assert_eq!(cleared["item"]["state"], "blocked");
    assert!(peek(&mut restored).is_null());
    let resumed = ok(state(
        &mut restored,
        &cleared["item"],
        "ready",
        "resume-ready",
        "",
        false,
        Grant::Work,
    ));
    assert_eq!(peek(&mut restored)["task_ref"], resumed["ref"]);
    let dependent = read(&mut restored, &dependent, false);
    let dependent = ok(state(
        &mut restored,
        &dependent,
        "ready",
        "clear-dependent",
        "Prerequisite still needs review.",
        true,
        Grant::Work,
    ));
    assert_eq!(dependent["item"]["recovery"]["required"], false);
    let blocked_by_dependency = ok(call(
        &mut restored,
        "owner",
        Grant::Read,
        "peek_next_task",
        json!({"capabilities":["dependent"]}),
    ));
    assert!(blocked_by_dependency.is_null());

    assert_eq!(read(&mut store, &claimed, false)["state"], "claimed");
}

#[test]
fn test_cv_038_keeps_prior_schema_snapshot_when_migration_fails() {
    let tmp = Temp::new();
    let vault = tmp.0.join("vault");
    drop(VaultStore::initialize(&vault).unwrap());
    let database = vault.join("vault.sqlite3");
    let source = Connection::open(&database).unwrap();
    // Leave a table that migrating from schema 12 would attempt to create.
    source.pragma_update(None, "user_version", 12).unwrap();
    drop(source);
    cli("info", &vault, None, false);
    let backup = vault.join("vault.pre-migration-v12.sqlite3");
    for path in [database, backup] {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let version: i64 = db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        let integrity: String = db
            .query_row("PRAGMA quick_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 12);
        assert_eq!(integrity, "ok");
    }
}
