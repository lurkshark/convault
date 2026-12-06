use std::{
    fs::{self, File},
    io,
    path::Path,
};

use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};

use crate::{VaultError, VaultErrorKind};

use super::{
    DATABASE_FILE, SCHEMA_VERSION, StagingDirectory, Store,
    capture::{read_item, timestamp},
    configure_connection, connect, migrate, read_identity, records, supported_schema, vault_error,
};

const RESTORE_NOTE: &str =
    "Restored from backup. Verify external effects before releasing the hold.";

impl Store {
    pub(crate) fn backup(&self, output: &Path) -> Result<(), VaultError> {
        publish_backup(&self.0, output)
    }

    pub(crate) fn restore(vault: &Path, input: &Path) -> Result<Self, VaultError> {
        let vault = std::path::absolute(vault)?;
        let parent = output_parent(&vault)?;
        if super::entry_exists(&vault)? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "restore destination already exists",
            )
            .into());
        }
        let source = connect(input, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        supported_schema(&source)?;
        read_identity(&source)?;
        let staging = StagingDirectory::new(parent)?;
        make_private(staging.path(), 0o700)?;
        let path = staging.path().join(DATABASE_FILE);
        copy_snapshot(&source, &path)?;

        let mut db = connect(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        validate_snapshot(&db)?;
        configure_connection(&db)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migrate(&tx, supported_schema(&tx)?)?;
        apply_restore(&tx)?;
        tx.commit()?;
        let busy: i64 = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
        if busy != 0 {
            return Err(vault_error(
                VaultErrorKind::Busy,
                "restored database checkpoint was busy",
            ));
        }
        db.close().map_err(|(_, error)| error)?;
        File::open(&path)?.sync_all()?;
        #[cfg(unix)]
        File::open(staging.path())?.sync_all()?;
        staging.publish_directory(&vault)?;
        #[cfg(unix)]
        File::open(parent)?.sync_all()?;
        Self::open(&vault)
    }
}

pub(super) fn prior_schema_backup(path: &Path, version: u32) -> Result<(), VaultError> {
    debug_assert!(version < SCHEMA_VERSION);
    // The migration caller holds an immediate transaction on a separate
    // connection. WAL readers can copy the exact pre-migration snapshot.
    let source = connect(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let parent = output_parent(path)?;
    for attempt in 0..100 {
        let name = if attempt == 0 {
            format!("vault.pre-migration-v{version}.sqlite3")
        } else {
            format!("vault.pre-migration-v{version}-{attempt}.sqlite3")
        };
        let target = parent.join(name);
        if super::entry_exists(&target)? {
            continue;
        }
        return publish_backup(&source, &target);
    }
    Err(vault_error(
        VaultErrorKind::Other,
        "pre-migration backup names are exhausted",
    ))
}

fn publish_backup(source: &Connection, output: &Path) -> Result<(), VaultError> {
    let output = std::path::absolute(output)?;
    let parent = output_parent(&output)?;
    if super::entry_exists(&output)? {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "backup destination already exists",
        )
        .into());
    }
    supported_schema(source)?;
    let stage = StagingDirectory::new(parent)?;
    make_private(stage.path(), 0o700)?;
    let staged = stage.path().join(DATABASE_FILE);
    copy_snapshot(source, &staged)?;
    let snapshot = connect(&staged, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    validate_snapshot(&snapshot)?;
    snapshot.close().map_err(|(_, error)| error)?;
    make_private(&staged, 0o600)?;
    File::open(&staged)?.sync_all()?;
    fs::hard_link(&staged, &output)?;
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    Ok(())
}

#[cfg(unix)]
fn make_private(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn make_private(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

fn copy_snapshot(source: &Connection, output: &Path) -> Result<(), VaultError> {
    // VACUUM INTO reads one consistent SQLite snapshot including committed WAL
    // pages. Its output is a standalone database, not a raw main-file copy.
    source.execute(
        "VACUUM INTO CAST(?1 AS TEXT)",
        [output.as_os_str().as_encoded_bytes()],
    )?;
    Ok(())
}

fn output_parent(path: &Path) -> Result<&Path, VaultError> {
    path.parent()
        .ok_or_else(|| vault_error(VaultErrorKind::Other, "expected a named output path"))
}

fn validate_snapshot(db: &Connection) -> Result<(), VaultError> {
    supported_schema(db)?;
    read_identity(db)?;
    let integrity: String = db.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    let mut check = db.prepare("PRAGMA foreign_key_check")?;
    if integrity != "ok" || check.query([])?.next()?.is_some() {
        return Err(vault_error(
            VaultErrorKind::Other,
            "database snapshot failed integrity validation",
        ));
    }
    Ok(())
}

fn apply_restore(tx: &Transaction<'_>) -> Result<(), VaultError> {
    let (vault_id, snapshot_epoch) = read_identity(tx)?;
    let restored_at = timestamp(tx)?;
    tx.execute_batch(
        "UPDATE vault_metadata SET instance_epoch = lower(hex(randomblob(16))),
             changes_cursor_key = randomblob(32) WHERE singleton = 1;
         DELETE FROM consumer_checkpoints;",
    )?;

    let mut after = String::new();
    loop {
        let ids = {
            let mut rows = tx.prepare(
                "SELECT current.id FROM current_items AS current
                 JOIN item_history AS history USING (id, revision)
                 WHERE current.id > ?1 AND history.item ->> '$.kind' IN ('goal', 'task')
                   AND history.item ->> '$.state' NOT IN ('done', 'cancelled')
                 ORDER BY current.id LIMIT 128",
            )?;
            rows.query_map([&after], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let Some(last) = ids.last() else { break };
        for id in &ids {
            let mut item = read_item(tx, id, None)?
                .ok_or_else(|| vault_error(VaultErrorKind::Other, "restore lost a current item"))?;
            let previous_state = item["state"].clone();
            item["state"] = if item["kind"] == "goal" {
                json!("paused")
            } else {
                json!("blocked")
            };
            item["recovery"] = json!({
                "required":true, "previous_state":previous_state,
                "snapshot_vault_id":vault_id, "snapshot_epoch":snapshot_epoch,
                "restored_at":restored_at, "reason":RESTORE_NOTE,
            });
            let (_, sequence) =
                records::update_at(tx, "vault-restore", item, "state_change", &restored_at)?;
            tx.execute(
                "UPDATE task_attempts SET status = 'revoked', closed_seq = ?2, close_note = ?3
                 WHERE task_id = ?1 AND status = 'current'",
                params![id, sequence, RESTORE_NOTE],
            )?;
        }
        after.clone_from(last);
    }
    Ok(())
}

pub(super) fn held(item: &Value) -> bool {
    !item["recovery"].is_null() && item["recovery"]["required"] != false
}
