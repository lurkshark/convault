use std::{
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

use rusqlite::{Connection, ErrorCode, OpenFlags, TransactionBehavior, types::FromSql};

use crate::{VaultConnectionSettings, VaultError, VaultErrorKind, VaultInfo};

#[path = "store/capture.rs"]
mod capture;
#[path = "store/changes.rs"]
mod changes;
#[path = "store/claims.rs"]
mod claims;
#[path = "store/clock.rs"]
mod clock;
#[path = "store/context.rs"]
mod context;
#[path = "store/discovery.rs"]
mod discovery;
#[path = "store/files.rs"]
pub(super) mod files;
#[path = "store/knowledge_snapshot.rs"]
mod knowledge_snapshot;
#[path = "store/records.rs"]
mod records;
#[path = "store/recovery.rs"]
mod recovery;
#[path = "store/reviews.rs"]
mod reviews;
#[path = "store/scans.rs"]
mod scans;
#[path = "store/scripts.rs"]
pub(super) mod scripts;

pub(super) use capture::{ClaimAuthority, DomainError, Mutation, MutationRequest, MutationResult};
pub(super) use changes::CheckpointDefinition;
pub(super) use records::Kind;

const DATABASE_FILE: &str = "vault.sqlite3";
const APPLICATION_ID: i32 = 0x4356_4c54;
const SCHEMA_VERSION: u32 = 14;
const BUSY_TIMEOUT: Duration = Duration::from_secs(1);
const MAX_BUSY_TIMEOUT_MS: u32 = 5_000;

pub(super) struct Store(Connection);

impl Store {
    pub(super) fn initialize(vault: &Path) -> Result<Self, VaultError> {
        verify_sqlite_version()?;
        fs::create_dir_all(vault)?;
        let path = vault.join(DATABASE_FILE);
        if !entry_exists(&path)? {
            create_database(vault, &path)?;
        }
        let store = Self::open_database(&path)?;
        #[cfg(unix)]
        fs::File::open(vault.join("."))?.sync_all()?;
        Ok(store)
    }

    pub(super) fn open(vault: &Path) -> Result<Self, VaultError> {
        verify_sqlite_version()?;
        let path = vault.join(DATABASE_FILE);
        if !entry_exists(&path)? {
            return Err(vault_error(
                VaultErrorKind::NotInitialized,
                format!("vault database {} is missing", path.display()),
            ));
        }
        Self::open_database(&path)
    }

    fn open_database(path: &Path) -> Result<Self, VaultError> {
        let mut db = connect(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        // Check ownership and compatibility before a persistent change to journal mode.
        let version = supported_schema(&db)?;
        configure_connection(&db)?;
        if version < SCHEMA_VERSION {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            // Another process may have upgraded the database while acquiring the lock.
            let current = supported_schema(&tx)?;
            if current < SCHEMA_VERSION {
                recovery::prior_schema_backup(path, current)?;
                migrate(&tx, current)?;
            }
            read_identity(&tx)?;
            tx.commit()?;
        } else {
            read_identity(&db)?;
        }
        Ok(Self(db))
    }

    pub(super) fn info(&self) -> Result<VaultInfo, VaultError> {
        let schema_version = supported_schema(&self.0)?;
        let (vault_id, instance_epoch) = read_identity(&self.0)?;
        Ok(VaultInfo {
            schema_version,
            vault_id,
            instance_epoch,
            sqlite_version: rusqlite::version().into(),
            connection: verified_settings(&self.0)?,
        })
    }
}

fn create_database(vault: &Path, path: &Path) -> Result<(), VaultError> {
    for sidecar in [
        "vault.sqlite3-wal",
        "vault.sqlite3-shm",
        "vault.sqlite3-journal",
    ] {
        if entry_exists(&vault.join(sidecar))? {
            if entry_exists(path)? {
                return Ok(());
            }
            return Err(vault_error(
                VaultErrorKind::UnrelatedDatabase,
                format!("found {sidecar} without its database"),
            ));
        }
    }

    // Build privately so a preexisting empty file is never mistaken for a new vault.
    let staging = StagingDirectory::new(vault)?;
    let staged_path = staging.0.join(DATABASE_FILE);
    let mut db = connect(
        &staged_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    configure_connection(&db)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.pragma_update(None, "application_id", APPLICATION_ID)?;
    migrate(&tx, 0)?;
    read_identity(&tx)?;
    tx.commit()?;

    // Publish only the main file, after all committed pages have left the WAL.
    let checkpoint_busy: i32 =
        db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
    if checkpoint_busy != 0 {
        return Err(vault_error(
            VaultErrorKind::Busy,
            "could not checkpoint the newly initialized vault",
        ));
    }
    db.close().map_err(|(_, error)| error)?;
    match fs::hard_link(staged_path, path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(crate) struct StagingDirectory(PathBuf);

impl StagingDirectory {
    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    pub(crate) fn publish_directory(&self, destination: &Path) -> io::Result<()> {
        // Reserve the path with create_dir so a concurrent publisher cannot overwrite it.
        fs::create_dir(destination)?;
        if let Err(error) = fs::rename(&self.0, destination) {
            let _ = fs::remove_dir(destination);
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn new(vault: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = vault.join(format!(".cv-init-{}-{sequence}", process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for StagingDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn entry_exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn connect(path: &Path, flags: OpenFlags) -> Result<Connection, VaultError> {
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(BUSY_TIMEOUT)?;
    Ok(db)
}

fn verify_sqlite_version() -> Result<(), VaultError> {
    let version = rusqlite::version_number();
    // Fixed releases and backports listed at https://www.sqlite.org/wal.html#walreset.
    if version >= 3_051_003
        || (3_044_006..3_045_000).contains(&version)
        || (3_050_007..3_051_000).contains(&version)
    {
        return Ok(());
    }
    Err(vault_error(
        VaultErrorKind::Other,
        format!("SQLite {} lacks the WAL-reset fix", rusqlite::version()),
    ))
}

fn configure_connection(db: &Connection) -> Result<(), VaultError> {
    db.pragma_update(None, "synchronous", "FULL")?;
    db.pragma_update(None, "foreign_keys", "ON")?;
    enable_wal(db)?;
    verified_settings(db)?;
    Ok(())
}

fn enable_wal(db: &Connection) -> Result<(), VaultError> {
    let deadline = Instant::now() + BUSY_TIMEOUT;
    loop {
        let error = match db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())) {
            Ok(()) => return Ok(db.busy_timeout(BUSY_TIMEOUT)?),
            Err(error) if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) => error,
            Err(error) => return Err(error.into()),
        };
        // Concurrent WAL transitions can return BUSY without calling the busy handler.
        let remaining = deadline.saturating_duration_since(Instant::now());
        thread::sleep(remaining.min(Duration::from_millis(5)));
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining < Duration::from_millis(1) {
            thread::sleep(remaining);
            return Err(error.into());
        }
        db.busy_timeout(remaining)?;
    }
}

fn verified_settings(db: &Connection) -> Result<VaultConnectionSettings, VaultError> {
    let journal_mode: String = pragma(db, "journal_mode")?;
    let synchronous: i32 = pragma(db, "synchronous")?;
    let foreign_keys: bool = pragma(db, "foreign_keys")?;
    let busy_timeout_ms: u32 = pragma(db, "busy_timeout")?;
    if !journal_mode.eq_ignore_ascii_case("wal")
        || synchronous != 2 // FULL
        || !foreign_keys
        || !(1..=MAX_BUSY_TIMEOUT_MS).contains(&busy_timeout_ms)
    {
        return Err(vault_error(
            VaultErrorKind::Other,
            "SQLite did not apply the required vault connection settings",
        ));
    }
    Ok(VaultConnectionSettings {
        journal_mode,
        synchronous: "full".into(),
        foreign_keys,
        busy_timeout_ms: busy_timeout_ms.into(),
    })
}

fn supported_schema(db: &Connection) -> Result<u32, VaultError> {
    if pragma::<i32>(db, "application_id")? != APPLICATION_ID {
        return Err(vault_error(
            VaultErrorKind::UnrelatedDatabase,
            "database is missing the context vault application ID",
        ));
    }
    let version: i32 = pragma(db, "user_version")?;
    if !(1..=SCHEMA_VERSION as i32).contains(&version) {
        return Err(vault_error(
            VaultErrorKind::UnsupportedSchema,
            format!("unsupported vault schema version {version}"),
        ));
    }
    Ok(version as u32)
}

fn read_identity(db: &Connection) -> Result<(String, String), VaultError> {
    Ok(db.query_row(
        "SELECT vault_id, instance_epoch FROM vault_metadata WHERE singleton = 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?)
}

fn migrate(tx: &rusqlite::Transaction<'_>, version: u32) -> Result<(), VaultError> {
    if version < 1 {
        tx.execute_batch(
            "CREATE TABLE vault_metadata (
                singleton INTEGER PRIMARY KEY,
                vault_id TEXT NOT NULL,
                instance_epoch TEXT NOT NULL
            );
            INSERT INTO vault_metadata VALUES (1, lower(hex(randomblob(16))), lower(hex(randomblob(16))));",
        )?;
        tx.pragma_update(None, "user_version", 1)?;
    }
    if version < 2 {
        if tx.query_row("SELECT count(*) FROM vault_metadata", [], |row| {
            row.get::<_, i64>(0)
        })? != 1
        {
            return Err(vault_error(
                VaultErrorKind::Other,
                "vault metadata must contain exactly one row",
            ));
        }
        // Enforce key 1 without replacing the table or affecting references to it.
        tx.execute_batch(
            "CREATE TRIGGER vault_metadata_singleton_insert
                AFTER INSERT ON vault_metadata WHEN NEW.singleton <> 1
                BEGIN SELECT RAISE(ABORT, 'vault metadata key must be 1'); END;
            CREATE TRIGGER vault_metadata_singleton_update
                AFTER UPDATE ON vault_metadata WHEN NEW.singleton <> 1
                BEGIN SELECT RAISE(ABORT, 'vault metadata key must be 1'); END;",
        )?;
        tx.pragma_update(None, "user_version", 2)?;
    }
    if version < 3 {
        capture::migrate(tx)?;
        tx.pragma_update(None, "user_version", 3)?;
    }
    if version < 4 {
        records::migrate(tx)?;
        tx.pragma_update(None, "user_version", 4)?;
    }
    if version < 5 {
        capture::migrate_associations(tx)?;
        records::migrate_identities(tx)?;
        tx.pragma_update(None, "user_version", 5)?;
    }
    if version < 6 {
        capture::migrate_receipt_fingerprints(tx)?;
        tx.pragma_update(None, "user_version", 6)?;
    }
    if version < 7 {
        claims::migrate(tx)?;
        tx.pragma_update(None, "user_version", 7)?;
    }
    if version < 8 {
        claims::migrate_settlement(tx)?;
        tx.pragma_update(None, "user_version", 8)?;
    }
    if version < 9 {
        scans::migrate(tx)?;
        tx.pragma_update(None, "user_version", 9)?;
    }
    if version < 10 {
        reviews::migrate(tx)?;
        tx.pragma_update(None, "user_version", 10)?;
    }
    if version < 11 {
        changes::migrate(tx)?;
        tx.pragma_update(None, "user_version", 11)?;
    }
    if version < 12 {
        capture::migrate_batch_receipts(tx)?;
        tx.pragma_update(None, "user_version", 12)?;
    }
    if version < 13 {
        scripts::migrate(tx)?;
        tx.pragma_update(None, "user_version", 13)?;
    }
    if version < 14 {
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS task_blocking_notes (
                 event_seq INTEGER PRIMARY KEY REFERENCES vault_events (seq),
                 note TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS task_state_events ON vault_events (id, seq DESC)
                 WHERE subject_type = 'item' AND kind = 'task'
                   AND change IN ('create', 'state_change');",
        )?;
        tx.pragma_update(None, "user_version", 14)?;
    }
    Ok(())
}

fn pragma<T: FromSql>(db: &Connection, name: &str) -> Result<T, VaultError> {
    Ok(db.pragma_query_value(None, name, |row| row.get(0))?)
}

fn vault_error(
    kind: VaultErrorKind,
    source: impl Into<Box<dyn Error + Send + Sync>>,
) -> VaultError {
    VaultError {
        kind,
        source: source.into(),
    }
}

impl From<rusqlite::Error> for VaultError {
    fn from(error: rusqlite::Error) -> Self {
        let kind = match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => VaultErrorKind::Busy,
            Some(ErrorCode::NotADatabase) => VaultErrorKind::UnrelatedDatabase,
            _ => VaultErrorKind::Other,
        };
        vault_error(kind, error)
    }
}

impl From<io::Error> for VaultError {
    fn from(error: io::Error) -> Self {
        vault_error(VaultErrorKind::Other, error)
    }
}
