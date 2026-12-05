use std::error::Error;
use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, absolute};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, TransactionBehavior};

use super::{ChangeLogEpoch, VaultError, VaultId};

pub(super) mod record_store;
pub(super) mod requests;
pub(super) mod time;
pub(super) mod work_store;

const DEFAULT_LOCK_WAIT: Duration = Duration::from_secs(3);
const DATABASE_FILENAME: &str = "vault.sqlite3";

pub(super) struct Vault {
    pub(super) id: VaultId,
    pub(super) change_log_epoch: ChangeLogEpoch,
    database: Mutex<Connection>,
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
        self.database
            .lock()
            .map_err(|_| storage_error(io::Error::other("vault connection lock poisoned")))
    }
}

pub(super) fn initialize(directory: &Path) -> Result<Vault, VaultError> {
    let directory = absolute(directory).map_err(storage_error)?;
    fs::create_dir_all(&directory).map_err(storage_error)?;
    let mut database = connect(
        directory.join(DATABASE_FILENAME),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        DEFAULT_LOCK_WAIT,
    )?;
    let journal_mode: String = database
        .pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))
        .map_err(storage_error)?;
    if journal_mode != "wal" {
        return Err(storage_error(io::Error::other(
            "could not enable vault WAL",
        )));
    }

    let transaction = database
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage_error)?;
    transaction
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS vault_meta (
                singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                vault_id TEXT NOT NULL,
                change_log_epoch TEXT NOT NULL
            );
            INSERT INTO vault_meta (singleton, vault_id, change_log_epoch)
            VALUES (1, lower(hex(randomblob(16))), lower(hex(randomblob(16))))
            ON CONFLICT (singleton) DO NOTHING;",
        )
        .map_err(storage_error)?;
    let (id, change_log_epoch) = read_identity(&transaction)?;
    create_record_schema(&transaction)?;
    work_store::create_schema(&transaction)?;
    create_continuation_schema(&transaction)?;
    transaction.commit().map_err(storage_error)?;
    Ok(Vault {
        id,
        change_log_epoch,
        database: Mutex::new(database),
    })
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

    let mut database = connect(path, OpenFlags::SQLITE_OPEN_READ_WRITE, lock_wait)?;
    if !database
        .table_exists(Some("main"), "vault_meta")
        .map_err(storage_error)?
    {
        return Err(VaultError::MissingVault);
    }
    let (id, change_log_epoch) = read_identity(&database)?;

    let has_records = database
        .table_exists(Some("main"), "record_heads")
        .map_err(storage_error)?;
    let has_work = database
        .table_exists(Some("main"), "task_attempts")
        .map_err(storage_error)?;
    let has_continuation = database
        .table_exists(Some("main"), "consumer_checkpoints")
        .map_err(storage_error)?;
    if !has_records || !has_work || !has_continuation {
        let transaction = database
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        if !has_records {
            create_record_schema(&transaction)?;
        }
        work_store::create_schema(&transaction)?;
        create_continuation_schema(&transaction)?;
        transaction.commit().map_err(storage_error)?;
    }

    Ok(Vault {
        id,
        change_log_epoch,
        database: Mutex::new(database),
    })
}

fn connect(
    path: impl AsRef<Path>,
    flags: OpenFlags,
    lock_wait: Duration,
) -> Result<Connection, VaultError> {
    let database = Connection::open_with_flags(path, flags).map_err(storage_error)?;
    database
        .busy_timeout(lock_wait.min(Duration::from_millis(i32::MAX as u64)))
        .map_err(storage_error)?;
    database
        .pragma_update(None, "foreign_keys", true)
        .map_err(storage_error)?;
    Ok(database)
}

fn read_identity(database: &Connection) -> Result<(VaultId, ChangeLogEpoch), VaultError> {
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

pub(super) fn storage_error(error: impl Into<Box<dyn Error + Send + Sync>>) -> VaultError {
    let error = error.into();
    match error
        .downcast_ref::<rusqlite::Error>()
        .and_then(rusqlite::Error::sqlite_error_code)
    {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => VaultError::Busy,
        _ => VaultError::Storage(error),
    }
}
