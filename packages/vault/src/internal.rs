use std::error::Error;
use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, absolute};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

use rusqlite::config::DbConfig;
use rusqlite::{
    Connection, ErrorCode, OpenFlags, OptionalExtension, Transaction, TransactionBehavior,
};

use super::{ChangeLogEpoch, VaultError, VaultId};

pub(super) mod record_store;
pub(super) mod requests;
pub(super) mod time;
pub(super) mod work_store;

pub(super) const DEFAULT_LOCK_WAIT: Duration = Duration::from_secs(3);
const MAX_LOCK_WAIT: Duration = Duration::from_millis(i32::MAX as u64);
pub(super) const DATABASE_FILENAME: &str = "vault.sqlite3";
const SCHEMA_VERSION: i64 = 1;

pub(super) struct Vault {
    pub(super) id: VaultId,
    pub(super) change_log_epoch: ChangeLogEpoch,
    database: Mutex<Connection>,
    lock_wait: Duration,
}

impl fmt::Debug for Vault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Vault")
            .field("id", &self.id)
            .field("change_log_epoch", &self.change_log_epoch)
            .finish()
    }
}

impl Vault {
    pub(super) fn database(&self) -> Result<MutexGuard<'_, Connection>, VaultError> {
        self.database.lock().map_err(|_| poisoned_connection())
    }

    pub(super) fn with_database<T>(
        &self,
        deadline: Option<Instant>,
        run: impl FnOnce(&mut Connection) -> Result<T, VaultError>,
    ) -> Result<T, VaultError> {
        let Some(deadline) = deadline else {
            return run(&mut *self.database()?);
        };
        let lock_wait = self.lock_wait.min(MAX_LOCK_WAIT);
        let started = Instant::now();
        let mut database = loop {
            check_deadline(Some(deadline))?;
            match self.database.try_lock() {
                Ok(database) => break database,
                Err(TryLockError::Poisoned(_)) => return Err(poisoned_connection()),
                Err(TryLockError::WouldBlock) => {
                    if !wait_for_lock(started, lock_wait, deadline) {
                        check_deadline(Some(deadline))?;
                        return Err(VaultError::Busy);
                    }
                }
            }
        };
        let scoped = RestoreConnection {
            database: &mut database,
            lock_wait,
        };
        // SQLite's default timeout counts milliseconds slept. Use the absolute
        // deadline at each retry so time already spent in the write counts too.
        let mut lock_started = started;
        scoped
            .database
            .busy_handler(Some(move |attempt| {
                if attempt == 0 {
                    lock_started = Instant::now();
                }
                wait_for_lock(lock_started, lock_wait, deadline)
            }))
            .map_err(storage_error)?;
        // SQLite may spend most of a callback scanning rows in one statement.
        scoped
            .database
            .progress_handler(256, Some(move || Instant::now() >= deadline))
            .map_err(storage_error)?;
        check_deadline(Some(deadline))?;
        match run(scoped.database) {
            Err(VaultError::Busy) => {
                check_deadline(Some(deadline))?;
                Err(VaultError::Busy)
            }
            result => result,
        }
    }
}

struct RestoreConnection<'a> {
    database: &'a mut Connection,
    lock_wait: Duration,
}

impl Drop for RestoreConnection<'_> {
    fn drop(&mut self) {
        // Restoring a valid SQLite timeout unregisters the invocation handler.
        let _ = self.database.progress_handler(0, None::<fn() -> bool>);
        let _ = self.database.busy_timeout(self.lock_wait);
    }
}

pub(super) fn check_deadline(deadline: Option<Instant>) -> Result<(), VaultError> {
    if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
        return Err(VaultError::DeadlineExceeded);
    }
    Ok(())
}

fn wait_for_lock(started: Instant, lock_wait: Duration, deadline: Instant) -> bool {
    let now = Instant::now();
    let wait = lock_wait
        .saturating_sub(now.duration_since(started))
        .min(deadline.saturating_duration_since(now));
    if wait.is_zero() {
        return false;
    }
    thread::sleep(wait.min(Duration::from_millis(5)));
    Instant::now() < deadline
}

fn poisoned_connection() -> VaultError {
    storage_error(io::Error::other("vault connection lock poisoned"))
}

pub(super) fn initialize(directory: &Path) -> Result<Vault, VaultError> {
    let directory = absolute(directory).map_err(storage_error)?;
    fs::create_dir_all(&directory).map_err(storage_error)?;
    let path = directory.join(DATABASE_FILENAME);
    let database = connect(
        &path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        DEFAULT_LOCK_WAIT,
    )?;
    load(database, &path, DEFAULT_LOCK_WAIT, true)
}

pub(super) fn enable_wal(database: &Connection) -> Result<(), VaultError> {
    let journal_mode: String = database
        .pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))
        .map_err(storage_error)?;
    if journal_mode != "wal" {
        return Err(storage_error(io::Error::other(
            "could not enable vault WAL",
        )));
    }
    Ok(())
}

pub(super) fn open(directory: &Path) -> Result<Vault, VaultError> {
    open_with_lock_wait(directory, DEFAULT_LOCK_WAIT)
}

pub(super) fn open_with_lock_wait(
    directory: &Path,
    lock_wait: Duration,
) -> Result<Vault, VaultError> {
    let path = absolute(directory)
        .map_err(storage_error)?
        .join(DATABASE_FILENAME);
    match fs::metadata(&path) {
        Ok(_) => (),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Err(VaultError::MissingVault);
        }
        Err(error) => return Err(storage_error(error)),
    }

    let database = connect(&path, OpenFlags::SQLITE_OPEN_READ_WRITE, lock_wait)?;
    load(database, &path, lock_wait, false)
}

fn load(
    mut database: Connection,
    path: &Path,
    lock_wait: Duration,
    initialize: bool,
) -> Result<Vault, VaultError> {
    // Closing a rejected WAL database must not checkpoint its committed pages.
    let no_checkpoint_on_close = DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE;
    database
        .set_db_config(no_checkpoint_on_close, true)
        .map_err(storage_error)?;
    if schema_version(&database)? == 0 {
        if !initialize && !has_metadata(&database)? {
            return Err(VaultError::MissingVault);
        }
        let transaction = database
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        // Another opener may have upgraded the vault while this connection waited.
        if schema_version(&transaction)? == 0 {
            if has_metadata(&transaction)? {
                read_identity(&transaction)?;
                // Keep the writer reservation until commit. A separate reader
                // supplies the committed pages to SQLite's backup API.
                super::recovery::backup_before_migration(path, lock_wait)?;
            } else if initialize {
                create_metadata(&transaction)?;
            } else {
                return Err(VaultError::MissingVault);
            }
            upgrade_schema(&transaction)?;
        }
        transaction.commit().map_err(storage_error)?;
    }

    if !has_metadata(&database)? {
        return Err(VaultError::MissingVault);
    }
    let (id, change_log_epoch) = read_identity(&database)?;
    if initialize {
        enable_wal(&database)?;
    }
    database
        .set_db_config(no_checkpoint_on_close, false)
        .map_err(storage_error)?;
    Ok(Vault {
        id,
        change_log_epoch,
        database: Mutex::new(database),
        lock_wait,
    })
}

pub(super) fn schema_version(database: &Connection) -> Result<i64, VaultError> {
    let version = database
        .pragma_query_value(Some("main"), "user_version", |row| row.get(0))
        .map_err(storage_error)?;
    match version {
        0 | SCHEMA_VERSION => Ok(version),
        _ => Err(VaultError::UnsupportedSchemaVersion { version }),
    }
}

fn has_metadata(database: &Connection) -> Result<bool, VaultError> {
    database
        .table_exists(Some("main"), "vault_meta")
        .map_err(storage_error)
}

fn create_metadata(database: &Transaction<'_>) -> Result<(), VaultError> {
    database
        .execute_batch(
            "CREATE TABLE vault_meta (
                singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                vault_id TEXT NOT NULL,
                change_log_epoch TEXT NOT NULL
            );
            INSERT INTO vault_meta (singleton, vault_id, change_log_epoch)
            VALUES (1, lower(hex(randomblob(16))), lower(hex(randomblob(16))));",
        )
        .map_err(storage_error)
}

pub(super) fn upgrade_schema(database: &Transaction<'_>) -> Result<(), VaultError> {
    create_record_schema(database)?;
    work_store::create_schema(database)?;
    create_continuation_schema(database)?;
    create_evidence_schema(database)?;
    create_procedure_schema(database)?;
    super::portability_service::create_schema(database)?;
    database
        .pragma_update(Some("main"), "user_version", SCHEMA_VERSION)
        .map_err(storage_error)
}

pub(super) fn connect(
    path: impl AsRef<Path>,
    flags: OpenFlags,
    lock_wait: Duration,
) -> Result<Connection, VaultError> {
    let database = Connection::open_with_flags(path, flags).map_err(storage_error)?;
    database
        .busy_timeout(lock_wait.min(MAX_LOCK_WAIT))
        .map_err(storage_error)?;
    database
        .pragma_update(None, "foreign_keys", true)
        .map_err(storage_error)?;
    Ok(database)
}

pub(super) fn read_identity(
    database: &Connection,
) -> Result<(VaultId, ChangeLogEpoch), VaultError> {
    database
        .query_row(
            "SELECT vault_id, change_log_epoch FROM main.vault_meta WHERE singleton = 1",
            [],
            |row| Ok((VaultId(row.get(0)?), ChangeLogEpoch(row.get(1)?))),
        )
        .optional()
        .map_err(storage_error)?
        .ok_or(VaultError::MissingVault)
}

fn create_record_schema(database: &Connection) -> Result<(), VaultError> {
    database
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS observations (
                id TEXT PRIMARY KEY NOT NULL,
                service TEXT NOT NULL,
                namespace TEXT NOT NULL,
                object_type TEXT NOT NULL,
                object_id TEXT NOT NULL,
                source_version TEXT NOT NULL,
                capture_selector TEXT NOT NULL,
                record_json TEXT NOT NULL,
                UNIQUE (service, namespace, object_type, object_id, source_version, capture_selector)
            );
            CREATE TABLE IF NOT EXISTS request_receipts (
                actor TEXT NOT NULL,
                request_id TEXT NOT NULL,
                operation TEXT NOT NULL,
                payload_hash TEXT NOT NULL,
                committed_at TEXT NOT NULL,
                result_json TEXT NOT NULL,
                PRIMARY KEY (actor, request_id)
            );
            CREATE TABLE IF NOT EXISTS record_versions (
                sequence INTEGER PRIMARY KEY,
                item_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                revision INTEGER NOT NULL,
                record_json TEXT NOT NULL,
                UNIQUE (item_id, revision)
            );
            CREATE TABLE IF NOT EXISTS record_heads (
                item_id TEXT PRIMARY KEY NOT NULL,
                kind TEXT NOT NULL,
                business_key TEXT,
                revision INTEGER NOT NULL,
                UNIQUE (kind, business_key),
                FOREIGN KEY (item_id, revision) REFERENCES record_versions (item_id, revision)
            );
            INSERT INTO record_versions (item_id, kind, revision, record_json)
            SELECT id, 'observation', 1, record_json FROM observations
            WHERE NOT EXISTS (SELECT 1 FROM record_heads WHERE item_id = observations.id)
            ORDER BY rowid;
            INSERT INTO record_heads (item_id, kind, revision)
            SELECT id, 'observation', 1 FROM observations
            WHERE NOT EXISTS (SELECT 1 FROM record_heads WHERE item_id = observations.id);",
        )
        .map_err(storage_error)
}

fn create_continuation_schema(database: &Connection) -> Result<(), VaultError> {
    database
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS state_reasons (
                item_id TEXT NOT NULL,
                revision INTEGER NOT NULL,
                reason TEXT NOT NULL,
                PRIMARY KEY (item_id, revision),
                FOREIGN KEY (item_id, revision) REFERENCES record_versions (item_id, revision)
            );
            CREATE TABLE IF NOT EXISTS consumer_checkpoints (
                consumer_id TEXT PRIMARY KEY NOT NULL,
                cursor TEXT NOT NULL
            );
            INSERT INTO state_reasons (item_id, revision, reason)
            SELECT item_id, revision, json_extract(details_json, '$') FROM work_revisions
            WHERE json_type(details_json) = 'text'
            ON CONFLICT (item_id, revision) DO NOTHING;",
        )
        .map_err(storage_error)
}

fn create_procedure_schema(database: &Connection) -> Result<(), VaultError> {
    database
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS procedure_revisions (
                alias TEXT NOT NULL,
                revision INTEGER NOT NULL CHECK (revision > 0),
                summary_json TEXT NOT NULL,
                code TEXT NOT NULL,
                PRIMARY KEY (alias, revision)
            );
            CREATE TABLE IF NOT EXISTS procedure_heads (
                alias TEXT PRIMARY KEY NOT NULL,
                revision INTEGER NOT NULL,
                FOREIGN KEY (alias, revision) REFERENCES procedure_revisions (alias, revision)
            );",
        )
        .map_err(storage_error)
}

fn create_evidence_schema(database: &Connection) -> Result<(), VaultError> {
    if database
        .table_exists(Some("main"), "record_search")
        .map_err(storage_error)?
    {
        return Ok(());
    }
    database
        .execute_batch(
            "CREATE TABLE materialization_events (
                sequence INTEGER PRIMARY KEY,
                actor TEXT NOT NULL,
                invocation_id TEXT NOT NULL,
                returned_at TEXT NOT NULL,
                content_json TEXT NOT NULL
            );
            CREATE INDEX materializations_by_invocation
                ON materialization_events (actor, invocation_id, sequence);
            CREATE TABLE check_reports (
                sequence INTEGER PRIMARY KEY,
                item_id TEXT NOT NULL REFERENCES record_heads (item_id),
                content_revision INTEGER NOT NULL,
                report_json TEXT NOT NULL
            );
            CREATE INDEX checks_by_content_revision
                ON check_reports (item_id, content_revision, sequence);

            CREATE VIEW record_search_text AS
            SELECT sequence, item_id, revision,
                   json_extract(record_json, '$.title') AS title,
                   json_extract(record_json, '$.summary') AS summary,
                   json_extract(record_json, '$.body') AS body,
                   (SELECT group_concat(value, char(10)) FROM json_each(record_json, '$.tags')) AS tags,
                   (SELECT group_concat(atom, char(10)) FROM json_tree(record_json, '$.payload')
                    WHERE type = 'text' AND (
                        (path = '$.payload' AND key IN (
                            'action', 'expected_result', 'conclusion', 'instruction',
                            'outcome', 'rationale', 'scope', 'uncertainty', 'basis_note'
                        ))
                        OR path = '$.payload.acceptance_criteria'
                        OR fullkey = '$.payload.triage.rationale'
                        OR fullkey GLOB '$.payload.scope.*'
                    )) AS payload_text
            FROM record_versions;

            CREATE VIRTUAL TABLE record_search USING fts5(
                title, summary, body, tags, payload_text, content='', contentless_delete=1
            );
            INSERT INTO record_search (rowid, title, summary, body, tags, payload_text)
            SELECT text.sequence, text.title, text.summary, text.body, text.tags, text.payload_text
            FROM record_heads h JOIN record_search_text text USING (item_id, revision);

            CREATE TRIGGER record_search_insert AFTER INSERT ON record_heads BEGIN
                INSERT INTO record_search (rowid, title, summary, body, tags, payload_text)
                SELECT sequence, title, summary, body, tags, payload_text FROM record_search_text
                WHERE item_id = new.item_id AND revision = new.revision;
            END;
            CREATE TRIGGER record_search_update AFTER UPDATE OF revision ON record_heads BEGIN
                DELETE FROM record_search WHERE rowid = (
                    SELECT sequence FROM record_versions
                    WHERE item_id = old.item_id AND revision = old.revision
                );
                INSERT INTO record_search (rowid, title, summary, body, tags, payload_text)
                SELECT sequence, title, summary, body, tags, payload_text FROM record_search_text
                WHERE item_id = new.item_id AND revision = new.revision;
            END;",
        )
        .map_err(storage_error)
}

pub(super) fn storage_error(error: impl Into<Box<dyn Error + Send + Sync>>) -> VaultError {
    let error = error.into();
    match error
        .downcast_ref::<rusqlite::Error>()
        .and_then(rusqlite::Error::sqlite_error_code)
    {
        Some(ErrorCode::OperationInterrupted) => VaultError::DeadlineExceeded,
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => VaultError::Busy,
        _ => VaultError::Storage(error),
    }
}
