use rusqlite::{Connection, OptionalExtension, params};

use crate::internal::{record_store, requests::Write, storage_error};
use crate::planner::{change_sequence, cursor_prefix, mutate, required};
use crate::{CheckpointConsumer, CheckpointResult, VaultError, VaultSession};

pub(crate) fn get_consumer_checkpoint(
    session: &VaultSession<'_>,
    consumer_id: &str,
) -> Result<Option<String>, VaultError> {
    required("consumer_id", consumer_id)?;
    read_checkpoint(&*session.vault.database()?, consumer_id)
}

pub(crate) fn checkpoint_consumer(
    session: &VaultSession<'_>,
    args: CheckpointConsumer,
) -> Result<CheckpointResult, VaultError> {
    let prefix = cursor_prefix(session, "changes");
    mutate(
        session,
        "checkpoint_consumer",
        &args.request_id,
        &args,
        |write| apply_checkpoint_consumer(write, &args, &prefix),
    )
}

pub(super) fn apply_checkpoint_consumer(
    write: &Write<'_, '_>,
    args: &CheckpointConsumer,
    prefix: &str,
) -> Result<CheckpointResult, VaultError> {
    required("consumer_id", &args.consumer_id)?;
    let sequence = change_sequence(&args.cursor, prefix, "cursor")?;
    let latest = record_store::latest_sequence(write.database)?;
    if sequence > latest {
        return Err(VaultError::ValidationError { field: "cursor" });
    }
    let expected_sequence = args
        .expected_cursor
        .as_deref()
        .map(|cursor| change_sequence(cursor, prefix, "expected_cursor"))
        .transpose()?;
    if expected_sequence.is_some_and(|previous| previous > latest) {
        return Err(VaultError::ValidationError {
            field: "expected_cursor",
        });
    }
    let current_cursor = read_checkpoint(write.database, &args.consumer_id)?;
    if args.expected_cursor != current_cursor {
        return Err(VaultError::CheckpointConflict {
            consumer_id: args.consumer_id.clone(),
            expected_cursor: args.expected_cursor.clone(),
            current_cursor,
        });
    }
    if expected_sequence.is_some_and(|previous| sequence < previous) {
        return Err(VaultError::ValidationError { field: "cursor" });
    }
    write
        .database
        .execute(
            "INSERT INTO consumer_checkpoints (consumer_id, cursor) VALUES (?1, ?2)
         ON CONFLICT (consumer_id) DO UPDATE SET cursor = excluded.cursor",
            params![args.consumer_id, args.cursor],
        )
        .map_err(storage_error)?;
    Ok(CheckpointResult {
        cursor: args.cursor.clone(),
    })
}

fn read_checkpoint(database: &Connection, consumer_id: &str) -> Result<Option<String>, VaultError> {
    database
        .query_row(
            "SELECT cursor FROM consumer_checkpoints WHERE consumer_id = ?1",
            [consumer_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)
}
