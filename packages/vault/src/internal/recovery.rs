use std::fs::{self, DirBuilder, File, OpenOptions};
#[cfg(unix)]
use std::io::Read;
use std::io::{self, ErrorKind};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf, absolute};
use std::time::{Duration, SystemTime};

use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, OpenFlags, TransactionBehavior};

use crate::internal::{
    self, DATABASE_FILENAME, DEFAULT_LOCK_WAIT, record_store, requests::Write, storage_error, time,
};
use crate::{VaultError, work_service};

const PRIOR_BACKUP: &str = "vault.pre-migration.sqlite3";

pub(super) fn backup(vault: &internal::Vault, destination: &Path) -> Result<(), VaultError> {
    let destination = absolute(destination).map_err(storage_error)?;
    let database = vault.database()?;
    publish_backup(&database, &destination, None)
}

pub(super) fn backup_before_migration(path: &Path, lock_wait: Duration) -> Result<(), VaultError> {
    let source = internal::connect(path, OpenFlags::SQLITE_OPEN_READ_ONLY, lock_wait)?;
    publish_backup(&source, &path.with_file_name(PRIOR_BACKUP), Some(path))
}

pub(super) fn restore(backup: &Path, directory: &Path) -> Result<internal::Vault, VaultError> {
    let directory = absolute(directory).map_err(storage_error)?;
    let parent = parent_directory(&directory)?;
    let backup = absolute(backup).map_err(storage_error)?;
    let source = internal::connect(&backup, OpenFlags::SQLITE_OPEN_READ_ONLY, DEFAULT_LOCK_WAIT)?;

    let staging = StagingDirectory::new(parent, &source)?;
    let staged_path = staging.0.join(DATABASE_FILENAME);
    let mut database = copy_database(&source, &staged_path)?;
    drop(source);
    reconcile(&mut database)?;
    internal::enable_wal(&database)?;
    finish_copy(database, &staged_path)?;

    // Reserve the directory without replacing an existing entry. The only
    // published file is the fully reconciled database.
    private_directory(&directory).map_err(storage_error)?;
    let path = directory.join(DATABASE_FILENAME);
    if let Err(error) = fs::hard_link(&staged_path, &path) {
        let _ = fs::remove_dir(&directory);
        return Err(storage_error(error));
    }
    let result = (|| {
        sync_directory(&directory)?;
        sync_directory(parent)?;
        internal::open(&directory)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&directory);
    }
    result
}

fn reconcile(database: &mut Connection) -> Result<(), VaultError> {
    let transaction = database
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage_error)?;
    let version = internal::schema_version(&transaction)?;
    internal::read_identity(&transaction)?;
    let check: String = transaction
        .pragma_query_value(None, "quick_check", |row| row.get(0))
        .map_err(storage_error)?;
    if check != "ok" {
        return Err(storage_error(io::Error::other(check)));
    }
    if version == 0 {
        // The supplied snapshot remains available as the independent prior copy.
        internal::upgrade_schema(&transaction)?;
    }
    transaction
        .execute_batch(
            "UPDATE vault_meta SET change_log_epoch = lower(hex(randomblob(16)))
             WHERE singleton = 1;
             DELETE FROM consumer_checkpoints;",
        )
        .map_err(storage_error)?;
    let now = SystemTime::now();
    let timestamp = time::utc_timestamp(&transaction, now)?;
    work_service::block_restored_claims(&Write {
        database: &transaction,
        actor: "host:restore",
        timestamp: &timestamp,
        now,
    })?;
    transaction.commit().map_err(storage_error)
}

fn publish_backup(
    source: &Connection,
    destination: &Path,
    migration_source: Option<&Path>,
) -> Result<(), VaultError> {
    let parent = parent_directory(destination)?;
    let staging = StagingDirectory::new(parent, source)?;
    let staged_path = staging.0.join(DATABASE_FILENAME);
    finish_copy(copy_database(source, &staged_path)?, &staged_path)?;

    // A hard link publishes the finished file and fails if the name is taken.
    if let Err(error) = fs::hard_link(&staged_path, destination) {
        let Some(live_path) = migration_source.filter(|_| error.kind() == ErrorKind::AlreadyExists)
        else {
            return Err(storage_error(error));
        };
        if !same_backup(live_path, &staged_path, destination).map_err(storage_error)? {
            return Err(storage_error(error));
        }
    }
    sync_directory(parent)
}

fn copy_database(source: &Connection, path: &Path) -> Result<Connection, VaultError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    options.open(path).map_err(storage_error)?;

    // New databases start in rollback journal mode. Copy from a single SQLite
    // read snapshot, including committed frames in the source WAL.
    let mut destination =
        internal::connect(path, OpenFlags::SQLITE_OPEN_READ_WRITE, DEFAULT_LOCK_WAIT)?;
    {
        let backup = Backup::new(source, &mut destination).map_err(storage_error)?;
        match backup.step(-1).map_err(storage_error)? {
            StepResult::Done => {}
            StepResult::Busy | StepResult::Locked => return Err(VaultError::Busy),
            _ => return Err(storage_error(io::Error::other("incomplete SQLite backup"))),
        }
    }
    Ok(destination)
}

fn finish_copy(database: Connection, path: &Path) -> Result<(), VaultError> {
    database
        .close()
        .map_err(|(_, error)| storage_error(error))?;
    File::open(path)
        .and_then(|file| file.sync_all())
        .map_err(storage_error)
}

// A retry after rollback can reuse the exact prior snapshot. If the legacy
// database has changed, the old backup must be moved before a new copy can be published.
#[cfg(unix)]
fn same_backup(live: &Path, staged: &Path, existing: &Path) -> io::Result<bool> {
    if !fs::symlink_metadata(existing)?.is_file() {
        return Ok(false);
    }
    let mut existing = File::open(existing)?;
    let saved = existing.metadata()?;
    let live = fs::metadata(live)?;
    let mut staged = File::open(staged)?;
    let mut remaining = staged.metadata()?.len();
    if saved.len() != remaining || (saved.dev(), saved.ino()) == (live.dev(), live.ino()) {
        return Ok(false);
    }
    let mut staged_bytes = [0; 8192];
    let mut existing_bytes = [0; 8192];
    while remaining > 0 {
        let len = remaining.min(staged_bytes.len() as u64) as usize;
        staged.read_exact(&mut staged_bytes[..len])?;
        existing.read_exact(&mut existing_bytes[..len])?;
        if staged_bytes[..len] != existing_bytes[..len] {
            return Ok(false);
        }
        remaining -= len as u64;
    }
    existing.sync_all()?;
    Ok(true)
}

#[cfg(not(unix))]
fn same_backup(_live: &Path, _staged: &Path, _existing: &Path) -> io::Result<bool> {
    // Reuse requires checking that the prior file has its own identity.
    Ok(false)
}

fn parent_directory(path: &Path) -> Result<&Path, VaultError> {
    path.parent().ok_or_else(|| {
        storage_error(io::Error::new(
            ErrorKind::InvalidInput,
            "missing parent directory",
        ))
    })
}

fn private_directory(path: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    builder.mode(0o700);
    builder.create(path)
}

fn sync_directory(path: &Path) -> Result<(), VaultError> {
    #[cfg(unix)]
    File::open(path)
        .and_then(|directory| directory.sync_all())
        .map_err(storage_error)?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

struct StagingDirectory(PathBuf);

impl StagingDirectory {
    fn new(parent: &Path, database: &Connection) -> Result<Self, VaultError> {
        let path = parent.join(record_store::new_id(database, ".vault-recovery")?);
        private_directory(&path).map_err(storage_error)?;
        Ok(Self(path))
    }
}

impl Drop for StagingDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
