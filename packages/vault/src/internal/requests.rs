use std::time::SystemTime;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{CommitReceipt, RequestReceipt, VaultError, VaultSession};

use super::{check_deadline, storage_error, time};

pub(crate) struct Write<'a, 'conn> {
    pub database: &'a Transaction<'conn>,
    pub actor: &'a str,
    pub timestamp: &'a str,
    pub now: SystemTime,
}

pub(crate) fn commit<T: Serialize + DeserializeOwned>(
    session: &VaultSession<'_>,
    operation: &'static str,
    request_id: &str,
    arguments: Value,
    mutate: impl FnOnce(&Write<'_, '_>) -> Result<T, VaultError>,
) -> Result<T, VaultError> {
    commit_with_clock(
        session,
        operation,
        request_id,
        arguments,
        &SystemTime::now,
        mutate,
    )
}

pub(crate) fn commit_with_clock<T: Serialize + DeserializeOwned>(
    session: &VaultSession<'_>,
    operation: &'static str,
    request_id: &str,
    arguments: Value,
    clock: &dyn Fn() -> SystemTime,
    mutate: impl FnOnce(&Write<'_, '_>) -> Result<T, VaultError>,
) -> Result<T, VaultError> {
    commit_checked(
        session,
        operation,
        request_id,
        arguments,
        clock,
        |_| Ok(()),
        mutate,
    )
}

pub(crate) fn commit_checked<T: Serialize + DeserializeOwned>(
    session: &VaultSession<'_>,
    operation: &'static str,
    request_id: &str,
    arguments: Value,
    clock: &dyn Fn() -> SystemTime,
    authorize_replay: impl FnOnce(&Connection) -> Result<(), VaultError>,
    mutate: impl FnOnce(&Write<'_, '_>) -> Result<T, VaultError>,
) -> Result<T, VaultError> {
    let deadline = session
        .invocation
        .as_ref()
        .map(|invocation| invocation.deadline);
    check_deadline(deadline)?;
    validate_request_id(request_id)?;
    let payload_hash = hash_arguments(arguments)?;
    let (result, replayed) = session.vault.with_database(deadline, |database| {
        // Take the writer lock before resolving either the receipt or a business key.
        let transaction = database
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        if let Some(stored) = find(&transaction, session.actor, request_id)? {
            if stored.operation != operation || stored.payload_hash != payload_hash {
                return Err(VaultError::IdempotencyConflict {
                    request_id: request_id.into(),
                });
            }
            authorize_replay(&transaction)?;
            return Ok((stored.decode()?, true));
        }
        check_deadline(deadline)?;
        let now = clock();
        let timestamp = time::utc_timestamp(&transaction, now)?;
        check_deadline(deadline)?;
        let result = mutate(&Write {
            database: &transaction,
            actor: session.actor,
            timestamp: &timestamp,
            now,
        })?;
        transaction
            .execute(
                "INSERT INTO request_receipts
                    (actor, request_id, operation, payload_hash, committed_at, result_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    session.actor,
                    request_id,
                    operation,
                    payload_hash,
                    timestamp,
                    serde_json::to_string(&result).map_err(storage_error)?,
                ],
            )
            .map_err(storage_error)?;
        check_deadline(deadline)?;
        transaction.commit().map_err(storage_error)?;
        Ok((result, false))
    })?;
    // Release the connection before invoking host code, which may read this vault.
    if let Some(invocation) = &session.invocation {
        (invocation.on_commit)(CommitReceipt {
            operation,
            request_id: request_id.into(),
            replayed,
        });
    }
    Ok(result)
}

fn validate_request_id(request_id: &str) -> Result<(), VaultError> {
    if request_id.trim().is_empty() || request_id.chars().take(129).count() > 128 {
        return Err(VaultError::ValidationError {
            field: "request_id",
        });
    }
    Ok(())
}

pub(crate) fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn hash_arguments(mut arguments: Value) -> Result<String, VaultError> {
    arguments.sort_all_objects();
    let encoded = serde_json::to_vec(&arguments).map_err(storage_error)?;
    Ok(sha256(&encoded))
}

pub(crate) struct StoredReceipt {
    pub operation: String,
    pub payload_hash: String,
    pub committed_at: String,
    result_json: String,
}

impl StoredReceipt {
    pub(crate) fn decode<T: DeserializeOwned>(&self) -> Result<T, VaultError> {
        serde_json::from_str(&self.result_json).map_err(storage_error)
    }

    pub(crate) fn into_receipt(
        self,
        actor: &str,
        request_id: &str,
    ) -> Result<RequestReceipt, VaultError> {
        let result = self.decode()?;
        Ok(RequestReceipt {
            request_id: request_id.into(),
            actor: actor.into(),
            operation: self.operation,
            payload_hash: self.payload_hash,
            committed_at: self.committed_at,
            result,
        })
    }
}

pub(crate) fn find(
    database: &Connection,
    actor: &str,
    request_id: &str,
) -> Result<Option<StoredReceipt>, VaultError> {
    database
        .query_row(
            "SELECT operation, payload_hash, committed_at, result_json
             FROM request_receipts WHERE actor = ?1 AND request_id = ?2",
            params![actor, request_id],
            |row| {
                Ok(StoredReceipt {
                    operation: row.get(0)?,
                    payload_hash: row.get(1)?,
                    committed_at: row.get(2)?,
                    result_json: row.get(3)?,
                })
            },
        )
        .optional()
        .map_err(storage_error)
}
