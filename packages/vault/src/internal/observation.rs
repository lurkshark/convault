use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::internal::{Vault, storage_error};
use crate::{
    AddObservation, Mode, Observation, ObservationPayload, ObservationResult, ObservationState,
    Receipt, RecordKind, VaultError,
};

const OPERATION: &str = "add_observation";

pub(super) fn add(
    vault: &Vault,
    actor: &str,
    mode: Mode,
    args: AddObservation,
) -> Result<ObservationResult, VaultError> {
    if mode == Mode::Read {
        return Err(VaultError::CapabilityDenied {
            operation: OPERATION,
        });
    }
    validate(&args)?;
    let payload_hash = hash_arguments(&args)?;
    let content_hash = sha256(args.body.as_bytes());

    let mut database = vault.database()?;
    // Reserve the writer before checking either key so independent handles arbitrate together.
    let transaction = database
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage_error)?;
    if let Some(stored) = find_receipt(&transaction, actor, &args.request_id)? {
        if stored.operation != OPERATION || stored.payload_hash != payload_hash {
            return Err(VaultError::IdempotencyConflict {
                request_id: args.request_id,
            });
        }
        return serde_json::from_str(&stored.result_json).map_err(storage_error);
    }

    let timestamp: String = transaction
        .query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |row| {
            row.get(0)
        })
        .map_err(storage_error)?;
    let request_id = args.request_id.clone();
    let result = capture(&transaction, actor, args, content_hash, &timestamp)?;
    let result_json = serde_json::to_string(&result).map_err(storage_error)?;
    transaction
        .execute(
            "INSERT INTO request_receipts
                (actor, request_id, operation, payload_hash, committed_at, result_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                actor,
                request_id,
                OPERATION,
                payload_hash,
                timestamp,
                result_json
            ],
        )
        .map_err(storage_error)?;
    transaction.commit().map_err(storage_error)?;
    Ok(result)
}

pub(super) fn read(
    vault: &Vault,
    item_id: &str,
    revision: Option<u64>,
) -> Result<Observation, VaultError> {
    let record_json: String = vault
        .database()?
        .query_row(
            "SELECT record_json FROM observations WHERE id = ?1",
            [item_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)?
        .ok_or_else(|| VaultError::MissingItem {
            item_id: item_id.into(),
        })?;
    let item: Observation = serde_json::from_str(&record_json).map_err(storage_error)?;
    if let Some(revision) = revision
        && revision != item.revision
    {
        return Err(VaultError::MissingRevision {
            item_id: item_id.into(),
            revision,
        });
    }
    Ok(item)
}

pub(super) fn receipt(
    vault: &Vault,
    actor: &str,
    request_id: &str,
) -> Result<Option<Receipt>, VaultError> {
    let Some(stored) = find_receipt(&*vault.database()?, actor, request_id)? else {
        return Ok(None);
    };
    Ok(Some(Receipt {
        actor: actor.into(),
        request_id: request_id.into(),
        operation: stored.operation,
        payload_hash: stored.payload_hash,
        committed_at: stored.committed_at,
        result: serde_json::from_str(&stored.result_json).map_err(storage_error)?,
    }))
}

fn validate(args: &AddObservation) -> Result<(), VaultError> {
    for (field, value) in [
        ("request_id", &args.request_id),
        ("source.service", &args.source.service),
        ("source.namespace", &args.source.namespace),
        ("source.object_type", &args.source.object_type),
        ("source.object_id", &args.source.object_id),
        ("capture_selector", &args.capture_selector),
        ("title", &args.title),
    ] {
        if value.is_empty() {
            return Err(VaultError::ValidationError { field });
        }
    }
    Ok(())
}

fn hash_arguments(args: &AddObservation) -> Result<String, VaultError> {
    let mut arguments = json!({
        "title": args.title,
        "body": args.body,
        "source": args.source,
        "source_version": args.source_version,
        "capture_selector": args.capture_selector,
        "captured_at": args.captured_at,
        "source_occurred_at": args.source_occurred_at,
        "source_url": args.source_url,
        "is_partial": args.is_partial,
    });
    arguments.sort_all_objects();
    let encoded = serde_json::to_vec(&arguments).map_err(storage_error)?;
    Ok(sha256(&encoded))
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

struct StoredReceipt {
    operation: String,
    payload_hash: String,
    committed_at: String,
    result_json: String,
}

fn find_receipt(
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

fn capture(
    transaction: &Transaction<'_>,
    actor: &str,
    args: AddObservation,
    content_hash: String,
    timestamp: &str,
) -> Result<ObservationResult, VaultError> {
    let source = args.source;
    let source_version = args.source_version.unwrap_or_else(|| content_hash.clone());
    let existing: Option<String> = transaction
        .query_row(
            "SELECT record_json FROM observations
             WHERE service = ?1 AND namespace = ?2 AND object_type = ?3 AND object_id = ?4
               AND source_version = ?5 AND capture_selector = ?6",
            params![
                source.service,
                source.namespace,
                source.object_type,
                source.object_id,
                source_version,
                args.capture_selector,
            ],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)?;
    if let Some(record_json) = existing {
        let item: Observation = serde_json::from_str(&record_json).map_err(storage_error)?;
        if item.body != args.body {
            return Err(VaultError::SourceVersionConflict { item_id: item.id });
        }
        return Ok(ObservationResult {
            item,
            created: false,
        });
    }

    let id = transaction
        .query_row("SELECT 'obs_' || lower(hex(randomblob(16)))", [], |row| {
            row.get(0)
        })
        .map_err(storage_error)?;
    let item = Observation {
        id,
        kind: RecordKind::Observation,
        title: args.title,
        summary: String::new(),
        body: args.body,
        tags: Vec::new(),
        state: ObservationState::Recorded,
        revision: 1,
        content_revision: 1,
        created_at: timestamp.into(),
        created_by: actor.into(),
        updated_at: timestamp.into(),
        updated_by: actor.into(),
        content_updated_at: timestamp.into(),
        content_updated_by: actor.into(),
        payload: ObservationPayload {
            source,
            source_version,
            capture_selector: args.capture_selector,
            content_hash,
            captured_at: args.captured_at,
            source_occurred_at: args.source_occurred_at,
            source_url: args.source_url,
            is_partial: args.is_partial,
        },
        links: Vec::new(),
    };
    let source = &item.payload.source;
    let record_json = serde_json::to_string(&item).map_err(storage_error)?;
    transaction
        .execute(
            "INSERT INTO observations
                (id, service, namespace, object_type, object_id, source_version, capture_selector, record_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                item.id,
                source.service,
                source.namespace,
                source.object_type,
                source.object_id,
                item.payload.source_version,
                item.payload.capture_selector,
                record_json,
            ],
        )
        .map_err(storage_error)?;
    Ok(ObservationResult {
        item,
        created: true,
    })
}
