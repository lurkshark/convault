use std::error::Error;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, absolute};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior};

use super::{ChangeLogEpoch, VaultError, VaultId};

const DATABASE_FILENAME: &str = "vault.sqlite3";

#[derive(Debug)]
pub(super) struct Vault {
    pub(super) id: VaultId,
    pub(super) change_log_epoch: ChangeLogEpoch,
}

pub(super) fn initialize(directory: &Path) -> Result<Vault, VaultError> {
    let directory = absolute(directory).map_err(storage_error)?;
    fs::create_dir_all(&directory).map_err(storage_error)?;
    let mut database = connect(
        directory.join(DATABASE_FILENAME),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    database
        .pragma_update(None, "journal_mode", "WAL")
        .map_err(storage_error)?;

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
    let vault = read_identity(&transaction)?;
    transaction.commit().map_err(storage_error)?;
    Ok(vault)
}

pub(super) fn open(directory: &Path) -> Result<Vault, VaultError> {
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

    let database = connect(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if !database
        .table_exists(Some("main"), "vault_meta")
        .map_err(storage_error)?
    {
        return Err(VaultError::MissingVault);
    }
    read_identity(&database)
}

fn connect(path: impl AsRef<Path>, flags: OpenFlags) -> Result<Connection, VaultError> {
    let database = Connection::open_with_flags(path, flags).map_err(storage_error)?;
    database.busy_timeout(Duration::from_secs(3)).map_err(storage_error)?;
    database.pragma_update(None, "foreign_keys", true).map_err(storage_error)?;
    Ok(database)
}

fn read_identity(database: &Connection) -> Result<Vault, VaultError> {
    database
        .query_row(
            "SELECT vault_id, change_log_epoch FROM main.vault_meta WHERE singleton = 1",
            [],
            |row| {
                Ok(Vault {
                    id: VaultId(row.get(0)?),
                    change_log_epoch: ChangeLogEpoch(row.get(1)?),
                })
            },
        )
        .optional()
        .map_err(storage_error)?
        .ok_or(VaultError::MissingVault)
}

fn storage_error(error: impl Into<Box<dyn Error + Send + Sync>>) -> VaultError {
    VaultError::Storage(error.into())
}
