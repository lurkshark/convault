use rusqlite::{OptionalExtension, params};
use serde_json::json;

use crate::internal::requests::Write;
use crate::internal::{Vault, record_store, requests, storage_error};
use crate::{
    AddObservation, Mode, Observation, ObservationPayload, ObservationResult, ObservationState,
    Receipt, RecordKind, VaultError, VaultSession,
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
    let arguments = json!({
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
    let session = VaultSession { vault, actor, mode };
    let request_id = args.request_id.clone();
    requests::commit(&session, OPERATION, &request_id, arguments, |write| {
        capture(write, args)
    })
}

pub(super) fn read(
    vault: &Vault,
    item_id: &str,
    revision: Option<u64>,
) -> Result<Observation, VaultError> {
    record_store::read_observation(&*vault.database()?, item_id, revision)
}

pub(super) fn receipt(
    vault: &Vault,
    actor: &str,
    request_id: &str,
) -> Result<Option<Receipt>, VaultError> {
    let Some(stored) = requests::find(&*vault.database()?, actor, request_id)?
        .filter(|stored| stored.operation == OPERATION)
    else {
        return Ok(None);
    };
    let result = stored.decode()?;
    Ok(Some(Receipt {
        actor: actor.into(),
        request_id: request_id.into(),
        operation: stored.operation,
        payload_hash: stored.payload_hash,
        committed_at: stored.committed_at,
        result,
    }))
}

pub(super) fn validate(args: &AddObservation) -> Result<(), VaultError> {
    if args.body.len() > 1024 * 1024 {
        return Err(VaultError::ValidationError { field: "body" });
    }
    crate::planner::validate_date("captured_at", args.captured_at.as_deref())?;
    crate::planner::validate_date("source_occurred_at", args.source_occurred_at.as_deref())?;
    for (field, value) in [
        ("source.service", &args.source.service),
        ("source.namespace", &args.source.namespace),
        ("source.object_type", &args.source.object_type),
        ("source.object_id", &args.source.object_id),
        ("capture_selector", &args.capture_selector),
        ("title", &args.title),
    ] {
        crate::planner::required(field, value)?;
    }
    Ok(())
}

pub(super) fn capture(
    write: &Write<'_, '_>,
    args: AddObservation,
) -> Result<ObservationResult, VaultError> {
    let transaction = write.database;
    let actor = write.actor;
    let timestamp = write.timestamp;
    let content_hash = requests::sha256(args.body.as_bytes());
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

    let id = record_store::new_id(transaction, "obs")?;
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
    record_store::insert(transaction, &item.id, item.kind, None, &item)?;
    Ok(ObservationResult {
        item,
        created: true,
    })
}

pub(crate) fn decode_capture(
    mut fields: serde_json::Map<String, serde_json::Value>,
    field: &'static str,
) -> Result<AddObservation, VaultError> {
    const CAPTURE_FIELDS: &[&str] = &[
        "title",
        "body",
        "source",
        "source_version",
        "capture_selector",
        "captured_at",
        "source_occurred_at",
        "source_url",
        "is_partial",
    ];
    const SOURCE_FIELDS: &[&str] = &["service", "namespace", "object_type", "object_id"];
    if fields
        .keys()
        .any(|key| !CAPTURE_FIELDS.contains(&key.as_str()))
    {
        return Err(VaultError::ValidationError { field });
    }
    if let Some(source) = fields.get("source").and_then(serde_json::Value::as_object)
        && source
            .keys()
            .any(|key| !SOURCE_FIELDS.contains(&key.as_str()))
    {
        return Err(VaultError::ValidationError { field: "source" });
    }
    fields.insert(
        "request_id".into(),
        serde_json::Value::String(String::new()),
    );
    serde_json::from_value(serde_json::Value::Object(fields))
        .map_err(|_| VaultError::ValidationError { field })
}

pub(crate) fn apply_capture(
    write: &Write<'_, '_>,
    args: AddObservation,
) -> Result<ObservationResult, VaultError> {
    validate(&args)?;
    capture(write, args)
}

pub(crate) fn revise_metadata(
    write: &Write<'_, '_>,
    item: &mut Observation,
) -> Result<(), VaultError> {
    item.revision += 1;
    item.updated_at = record_store::revision_timestamp(write, &item.updated_at)?;
    item.updated_by = write.actor.into();
    record_store::update(write.database, &item.id, item.kind, item.revision, item)
}
