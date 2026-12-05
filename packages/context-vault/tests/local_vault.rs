use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{self, Output},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use context_vault::{VaultError, VaultErrorKind, VaultInfo, VaultStore};
use rusqlite::{Connection, ErrorCode, OpenFlags, params};
use serde_json::Value;
use tokio::{process::Command, sync::oneshot, time::timeout};

const DATABASE_FILE: &str = "vault.sqlite3";
const APPLICATION_ID: i32 = 0x4356_4c54;
const CAPTURE_SCHEMA_VERSION: u32 = 3;
const MAX_BUSY_MS: u64 = 5_000;
const PROCESS_DEADLINE: Duration = Duration::from_secs(10);
const VAULT_ID: &str = "prior-vault";
const EPOCH: &str = "prior-epoch";
const PAYLOAD: &[u8] = b"legacy evidence\x00\xff\n";

#[tokio::test]
async fn test_cv_007_independent_initializers_and_reopens_share_one_durable_identity() {
    let directory = TestDirectory::new();
    let vault = directory.0.join("shared vault");
    let (first, second, third) = tokio::join!(
        run_cv("init", &vault),
        run_cv("init", &vault),
        run_cv("init", &vault),
    );
    for output in [&first, &second, &third] {
        assert!(
            output.status.success(),
            "concurrent cv init failed: {output:?}"
        );
    }
    let opened = VaultStore::open(&vault).expect("open the vault created by cv init");
    let info = opened.info().expect("inspect the library connection");
    assert_settings(&info);
    for output in [first, second, third, run_cv("info", &vault).await] {
        assert_cli_info(output, &info);
    }
    drop(opened);

    let db = existing_database(&vault);
    assert_eq!(pragma::<u32>(&db, "user_version"), info.schema_version);
    assert!(pragma::<String>(&db, "journal_mode").eq_ignore_ascii_case("wal"));
    db.execute_batch("CREATE TABLE eval_evidence (body BLOB NOT NULL)")
        .unwrap();
    db.execute("INSERT INTO eval_evidence VALUES (?1)", [PAYLOAD])
        .unwrap();
    drop(db);

    assert_cli_info(run_cv("init", &vault).await, &info);
    assert_cli_info(run_cv("info", &vault).await, &info);
    assert_eq!(evidence(&existing_database(&vault)), PAYLOAD);

    let other = directory.0.join("another vault");
    let other = VaultStore::initialize(&other)
        .expect("create a separate vault through the Rust API")
        .info()
        .unwrap();
    assert_settings(&other);
    assert_ne!(info.vault_id, other.vault_id);
    assert_ne!(info.instance_epoch, other.instance_epoch);
}

#[tokio::test]
async fn test_cv_007_open_requires_initialization_without_creating_storage() {
    let directory = TestDirectory::new();
    let missing = directory.0.join("missing");
    let empty = directory.0.join("empty");
    fs::create_dir(&empty).unwrap();

    for vault in [&missing, &empty] {
        assert_error_kind(VaultStore::open(vault), VaultErrorKind::NotInitialized);
        assert_rejected(run_cv("info", vault).await);
    }
    assert!(!missing.exists());
    assert_eq!(fs::read_dir(empty).unwrap().count(), 0);
}

#[tokio::test]
async fn test_cv_007_unrelated_database_is_never_adopted() {
    let directory = TestDirectory::new();
    let vault = &directory.0;
    // Even a database with recognizable tables and a supported version is foreign
    // without the vault's application marker.
    seed_v1(vault, 0);
    let path = vault.join(DATABASE_FILE);
    let original = fs::read(&path).unwrap();

    assert_rejected(run_cv("init", vault).await);
    assert_rejected(run_cv("info", vault).await);
    assert_error_kind(
        VaultStore::initialize(vault),
        VaultErrorKind::UnrelatedDatabase,
    );
    assert_error_kind(VaultStore::open(vault), VaultErrorKind::UnrelatedDatabase);

    assert_eq!(fs::read(path).unwrap(), original);
    assert_eq!(evidence(&existing_database(vault)), PAYLOAD);
}

#[tokio::test]
async fn test_cv_007_unknown_and_newer_versions_are_refused_without_rewriting() {
    let directory = TestDirectory::new();
    for version in [0, i32::MAX] {
        let vault = directory.0.join(version.to_string());
        let created = VaultStore::initialize(&vault).expect("initialize a genuine vault");
        drop(created);
        let db = existing_database(&vault);
        db.pragma_update(None, "user_version", version).unwrap();
        drop(db);
        let path = vault.join(DATABASE_FILE);
        let original = fs::read(&path).unwrap();

        assert_rejected(run_cv("info", &vault).await);
        assert_rejected(run_cv("init", &vault).await);
        assert_error_kind(VaultStore::open(&vault), VaultErrorKind::UnsupportedSchema);
        assert_error_kind(
            VaultStore::initialize(&vault),
            VaultErrorKind::UnsupportedSchema,
        );
        assert_eq!(fs::read(path).unwrap(), original);
    }
}

#[tokio::test]
async fn test_cv_007_supported_upgrade_keeps_identity_epoch_and_existing_data() {
    let directory = TestDirectory::new();
    let vault = &directory.0;
    seed_v1(vault, APPLICATION_ID);

    let upgraded = run_cv("init", vault).await;
    assert!(
        upgraded.status.success(),
        "cv could not upgrade v1: {upgraded:?}"
    );
    let info = VaultStore::open(vault).unwrap().info().unwrap();
    assert_settings(&info);
    assert_eq!(info.vault_id, VAULT_ID);
    assert_eq!(info.instance_epoch, EPOCH);
    assert_cli_info(upgraded, &info);
    assert_cli_info(run_cv("info", vault).await, &info);

    let db = existing_database(vault);
    assert_eq!(pragma::<u32>(&db, "user_version"), info.schema_version);
    assert_eq!(evidence(&db), PAYLOAD);
    let duplicate_metadata = db.execute(
        "INSERT INTO vault_metadata (singleton, vault_id, instance_epoch)
         VALUES (2, 'another-id', 'another-epoch')",
        [],
    );
    assert_eq!(
        duplicate_metadata.unwrap_err().sqlite_error_code(),
        Some(ErrorCode::ConstraintViolation),
        "v2 must enforce the singleton metadata row"
    );
}

#[tokio::test]
async fn test_cv_007_failed_upgrade_leaves_prior_schema_and_data_intact() {
    let directory = TestDirectory::new();
    let vault = &directory.0;
    seed_v1(vault, APPLICATION_ID);
    let db = existing_database(vault);
    // This v1 table permits a second row, which cannot be migrated to the v2 singleton.
    db.execute(
        "INSERT INTO vault_metadata (singleton, vault_id, instance_epoch)
         VALUES (2, 'duplicate', 'duplicate')",
        [],
    )
    .unwrap();
    let schema = schema_objects(&db);
    let rows = metadata_rows(&db);
    drop(db);

    assert!(VaultStore::open(vault).is_err());
    assert_rejected(run_cv("init", vault).await);
    let db = existing_database(vault);
    assert_eq!(pragma::<u32>(&db, "user_version"), 1);
    assert_eq!(pragma::<i32>(&db, "application_id"), APPLICATION_ID);
    assert_eq!(schema_objects(&db), schema);
    assert_eq!(metadata_rows(&db), rows);
    assert_eq!(evidence(&db), PAYLOAD);

    db.execute("DELETE FROM vault_metadata WHERE singleton = 2", [])
        .unwrap();
    drop(db);
    // An operational open can complete the upgrade after the underlying failure is fixed.
    let info = VaultStore::open(vault).unwrap().info().unwrap();
    assert_settings(&info);
    assert_eq!(info.vault_id, VAULT_ID);
    assert_eq!(info.instance_epoch, EPOCH);
    assert_eq!(evidence(&existing_database(vault)), PAYLOAD);
}

#[tokio::test]
async fn test_cv_007_outlasting_busy_timeout_reports_busy_and_reopen_recovers() {
    let directory = TestDirectory::new();
    let vault = &directory.0;
    let info = VaultStore::initialize(vault).unwrap().info().unwrap();
    assert_settings(&info);

    let holder = existing_database(vault);
    holder
        .execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE")
        .expect("take an exclusive lock over the WAL database");
    let contender = existing_database(vault);
    contender.busy_timeout(Duration::ZERO).unwrap();
    assert_eq!(
        contender
            .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row
                .get::<_, i32>(0))
            .unwrap_err()
            .sqlite_error_code(),
        Some(ErrorCode::DatabaseBusy),
        "the held lock must block a distinct connection"
    );
    drop(contender);

    let (sender, receiver) = oneshot::channel();
    let contender_path = vault.clone();
    thread::spawn(move || {
        let started = Instant::now();
        let outcome = VaultStore::open(&contender_path).and_then(|store| store.info());
        let _ = sender.send((outcome, started.elapsed()));
    });
    let waited = Duration::from_millis(info.connection.busy_timeout_ms);
    let (rust, cli) = tokio::join!(
        timeout(waited + Duration::from_secs(3), receiver),
        run_cv("info", vault)
    );
    let (outcome, elapsed) = rust
        .expect("store must return within its busy bound")
        .unwrap();
    assert_error_kind(outcome, VaultErrorKind::Busy);
    assert!(
        elapsed >= waited.saturating_sub(Duration::from_millis(5)),
        "store returned after {elapsed:?} instead of waiting for {waited:?}"
    );
    assert!(
        !cli.status.success(),
        "cv returned success while locked: {cli:?}"
    );
    let diagnostic: Value = serde_json::from_slice(&cli.stderr).expect("structured cv diagnostic");
    assert_eq!(diagnostic["error"]["code"].as_str(), Some("BUSY"));

    drop(holder);
    assert_cli_info(run_cv("info", vault).await, &info);
}

fn assert_settings(info: &VaultInfo) {
    assert!(info.schema_version >= CAPTURE_SCHEMA_VERSION);
    assert!(!info.vault_id.trim().is_empty());
    assert!(!info.instance_epoch.trim().is_empty());
    assert!(info.connection.journal_mode.eq_ignore_ascii_case("wal"));
    assert!(info.connection.synchronous.eq_ignore_ascii_case("full"));
    assert!(info.connection.foreign_keys);
    assert!((1..=MAX_BUSY_MS).contains(&info.connection.busy_timeout_ms));

    assert_eq!(info.sqlite_version, rusqlite::version());
    let version = rusqlite::version_number();
    // https://www.sqlite.org/wal.html#walreset
    assert!(
        version >= 3_051_003
            || (3_044_006..3_045_000).contains(&version)
            || (3_050_007..3_051_000).contains(&version),
        "linked SQLite {} must include the WAL-reset fix",
        info.sqlite_version
    );
}

fn assert_cli_info(output: Output, info: &VaultInfo) {
    assert!(output.status.success(), "cv command failed: {output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).expect("structured cv info");
    assert_eq!(
        report["schema_version"].as_u64(),
        Some(info.schema_version.into())
    );
    assert_eq!(report["vault_id"].as_str(), Some(info.vault_id.as_str()));
    assert_eq!(
        report["instance_epoch"].as_str(),
        Some(info.instance_epoch.as_str())
    );
    assert_eq!(
        report["sqlite_version"].as_str(),
        Some(info.sqlite_version.as_str())
    );
    let settings = &report["connection"];
    assert!(
        settings["journal_mode"]
            .as_str()
            .unwrap()
            .eq_ignore_ascii_case("wal")
    );
    assert!(
        settings["synchronous"]
            .as_str()
            .unwrap()
            .eq_ignore_ascii_case("full")
    );
    assert_eq!(settings["foreign_keys"].as_bool(), Some(true));
    assert_eq!(
        settings["busy_timeout_ms"].as_u64(),
        Some(info.connection.busy_timeout_ms)
    );
}

fn assert_error_kind<T>(outcome: Result<T, VaultError>, expected: VaultErrorKind) {
    let error = outcome.err().expect("expected a vault failure");
    assert_eq!(error.kind(), expected, "{error:?}");
}

fn assert_rejected(output: Output) {
    assert!(
        !output.status.success(),
        "cv unexpectedly succeeded: {output:?}"
    );
}

async fn run_cv(command: &str, vault: &Path) -> Output {
    timeout(
        PROCESS_DEADLINE,
        Command::new(env!("CARGO_BIN_EXE_cv"))
            .arg(command)
            .arg("--vault")
            .arg(vault)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap_or_else(|_| panic!("cv {command} did not return"))
    .unwrap_or_else(|error| panic!("could not run cv {command}: {error}"))
}

fn existing_database(vault: &Path) -> Connection {
    Connection::open_with_flags(vault.join(DATABASE_FILE), OpenFlags::SQLITE_OPEN_READ_WRITE)
        .expect("open the database without creating a replacement")
}

fn pragma<T: rusqlite::types::FromSql>(db: &Connection, name: &str) -> T {
    db.pragma_query_value(None, name, |row| row.get(0)).unwrap()
}

// Construct old/foreign storage at the SQLite boundary because the current API cannot create v1.
fn seed_v1(vault: &Path, application_id: i32) {
    let mut db = Connection::open(vault.join(DATABASE_FILE)).unwrap();
    let tx = db.transaction().unwrap();
    tx.execute_batch(
        "CREATE TABLE vault_metadata (
            singleton INTEGER PRIMARY KEY,
            vault_id TEXT NOT NULL,
            instance_epoch TEXT NOT NULL
        );
        CREATE TABLE eval_evidence (body BLOB NOT NULL)",
    )
    .unwrap();
    tx.execute(
        "INSERT INTO vault_metadata VALUES (1, ?1, ?2)",
        params![VAULT_ID, EPOCH],
    )
    .unwrap();
    tx.execute("INSERT INTO eval_evidence VALUES (?1)", [PAYLOAD])
        .unwrap();
    tx.pragma_update(None, "application_id", application_id)
        .unwrap();
    tx.pragma_update(None, "user_version", 1).unwrap();
    tx.commit().unwrap();
}

fn evidence(db: &Connection) -> Vec<u8> {
    db.query_row("SELECT body FROM eval_evidence", [], |row| row.get(0))
        .unwrap()
}

fn schema_objects(db: &Connection) -> Vec<(String, Option<String>)> {
    db.prepare("SELECT name, sql FROM sqlite_schema ORDER BY type, name")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn metadata_rows(db: &Connection) -> Vec<(i64, String, String)> {
    db.prepare("SELECT singleton, vault_id, instance_epoch FROM vault_metadata ORDER BY singleton")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = env::temp_dir().join(format!("cv-vault-{}-{timestamp}-{id}", process::id()));
        fs::create_dir(&path).expect("create a test directory for the vault");
        Self(path)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
