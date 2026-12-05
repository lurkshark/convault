use rusqlite::{Connection, OptionalExtension, Rows, Transaction, params};
use serde::{Serialize, de::DeserializeOwned};

use crate::{
    Change, ItemSummary, ListItems, Observation, Record, RecordKind, SearchText, VaultError,
};

use super::{requests::Write, storage_error, time::compare_utc};

pub(crate) fn insert(
    database: &Transaction<'_>,
    item_id: &str,
    kind: RecordKind,
    business_key: Option<&str>,
    item: &impl Serialize,
) -> Result<(), VaultError> {
    append(database, item_id, kind, 1, item)?;
    insert_head(database, item_id, kind, business_key, 1)
}

pub(crate) fn insert_head(
    database: &Transaction<'_>,
    item_id: &str,
    kind: RecordKind,
    business_key: Option<&str>,
    revision: i64,
) -> Result<(), VaultError> {
    database
        .execute(
            "INSERT INTO record_heads (item_id, kind, business_key, revision)
             VALUES (?1, ?2, ?3, ?4)",
            params![item_id, kind_name(kind), business_key, revision],
        )
        .map_err(storage_error)?;
    Ok(())
}

pub(crate) fn update(
    database: &Transaction<'_>,
    item_id: &str,
    kind: RecordKind,
    revision: u64,
    item: &impl Serialize,
) -> Result<(), VaultError> {
    let revision = i64::try_from(revision).map_err(storage_error)?;
    append(database, item_id, kind, revision, item)?;
    advance_head(database, item_id, revision)
}

pub(crate) fn advance_head(
    database: &Transaction<'_>,
    item_id: &str,
    revision: i64,
) -> Result<(), VaultError> {
    database
        .execute(
            "UPDATE record_heads SET revision = ?2 WHERE item_id = ?1",
            params![item_id, revision],
        )
        .map_err(storage_error)?;
    Ok(())
}

pub(crate) fn append(
    database: &Transaction<'_>,
    item_id: &str,
    kind: RecordKind,
    revision: i64,
    item: &impl Serialize,
) -> Result<(), VaultError> {
    let record_json = serde_json::to_string(item).map_err(storage_error)?;
    database
        .execute(
            "INSERT INTO record_versions (item_id, kind, revision, record_json)
             VALUES (?1, ?2, ?3, ?4)",
            params![item_id, kind_name(kind), revision, record_json],
        )
        .map_err(storage_error)?;
    Ok(())
}

pub(crate) fn read(
    database: &Connection,
    item_id: &str,
    revision: Option<u64>,
) -> Result<Record, VaultError> {
    read_version(database, item_id, revision, None)
}

pub(crate) fn read_observation(
    database: &Connection,
    item_id: &str,
    revision: Option<u64>,
) -> Result<Observation, VaultError> {
    read_version(database, item_id, revision, Some(RecordKind::Observation))
}

pub(crate) fn require_content_revision(
    database: &Connection,
    item_id: &str,
    content_revision: u64,
) -> Result<i64, VaultError> {
    let selected = i64::try_from(content_revision).unwrap_or(-1);
    let exists = database
        .query_row(
            "SELECT EXISTS (
                SELECT 1 FROM record_versions
                WHERE item_id = h.item_id AND json_extract(record_json, '$.content_revision') = ?2
             )
             FROM record_heads h WHERE h.item_id = ?1",
            params![item_id, selected],
            |row| row.get::<_, bool>(0),
        )
        .optional()
        .map_err(storage_error)?;
    match exists {
        Some(true) => Ok(selected),
        Some(false) => Err(VaultError::MissingRevision {
            item_id: item_id.into(),
            revision: content_revision,
        }),
        None => Err(VaultError::MissingItem {
            item_id: item_id.into(),
        }),
    }
}

fn read_version<T: DeserializeOwned>(
    database: &Connection,
    item_id: &str,
    revision: Option<u64>,
    kind: Option<RecordKind>,
) -> Result<T, VaultError> {
    // SQLite uses signed integers. Any larger requested revision is necessarily absent.
    let selected = revision.map(|value| i64::try_from(value).unwrap_or(-1));
    let record_json: Option<String> = database
        .query_row(
            "SELECT v.record_json FROM record_heads h
             LEFT JOIN record_versions v
               ON v.item_id = h.item_id AND v.revision = coalesce(?2, h.revision)
             WHERE h.item_id = ?1 AND (?3 IS NULL OR h.kind = ?3)",
            params![item_id, selected, kind.map(kind_name)],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)?
        .ok_or_else(|| VaultError::MissingItem {
            item_id: item_id.into(),
        })?;
    match (record_json, revision) {
        (Some(json), _) => serde_json::from_str(&json).map_err(storage_error),
        (None, Some(revision)) => Err(VaultError::MissingRevision {
            item_id: item_id.into(),
            revision,
        }),
        (None, None) => Err(storage_error(std::io::Error::other(
            "missing current record",
        ))),
    }
}

pub(crate) fn by_key(
    database: &Connection,
    kind: RecordKind,
    business_key: &str,
) -> Result<Option<Record>, VaultError> {
    let record_json: Option<String> = database
        .query_row(
            "SELECT v.record_json FROM record_heads h JOIN record_versions v
               ON v.item_id = h.item_id AND v.revision = h.revision
             WHERE h.kind = ?1 AND h.business_key = ?2",
            params![kind_name(kind), business_key],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)?;
    record_json
        .map(|json| serde_json::from_str(&json).map_err(storage_error))
        .transpose()
}

pub(crate) fn summaries(
    database: &Connection,
    args: &ListItems,
    after: &str,
) -> Result<Vec<ItemSummary>, VaultError> {
    let state = serde_json::to_string(&args.state).map_err(storage_error)?;
    let tags =
        serde_json::to_string(args.tags.as_deref().unwrap_or_default()).map_err(storage_error)?;
    let mut statement = database
        .prepare(
            "SELECT v.record_json
             FROM record_heads h JOIN record_versions v
               ON v.item_id = h.item_id AND v.revision = h.revision
             WHERE h.item_id > ?1 AND (?2 IS NULL OR h.kind = ?2)
               AND (json_type(?3) = 'null' OR json_extract(v.record_json, '$.state') = json_extract(?3, '$'))
               AND (?4 IS NULL OR json_extract(v.record_json, '$.payload.goal_id') = ?4)
               AND NOT EXISTS (
                   SELECT 1 FROM json_each(?5) requested
                   WHERE NOT EXISTS (
                       SELECT 1 FROM json_each(v.record_json, '$.tags') stored
                       WHERE stored.value = requested.value
                   )
               )
             ORDER BY h.item_id LIMIT ?6",
        )
        .map_err(storage_error)?;
    let rows = statement
        .query(params![
            after,
            args.kind.map(kind_name),
            state,
            args.goal_id,
            tags,
            (args.limit + 1) as i64,
        ])
        .map_err(storage_error)?;
    read_summaries(rows)
}

pub(crate) fn search_summaries(
    database: &Connection,
    args: &SearchText,
    after: &str,
    phrase: &str,
) -> Result<Vec<ItemSummary>, VaultError> {
    let mut statement = database
        .prepare(
            "SELECT v.record_json
             FROM record_search
             JOIN record_versions v ON v.sequence = record_search.rowid
             JOIN record_heads h ON (h.item_id, h.revision) = (v.item_id, v.revision)
             WHERE record_search MATCH ?1
               AND h.item_id > ?2 AND (?3 IS NULL OR h.kind = ?3)
               AND (?4 IS NULL OR json_extract(v.record_json, '$.payload.goal_id') = ?4)
             ORDER BY h.item_id LIMIT ?5",
        )
        .map_err(storage_error)?;
    let rows = statement
        .query(params![
            phrase,
            after,
            args.kind.map(kind_name),
            args.goal_id,
            (args.limit + 1) as i64,
        ])
        .map_err(storage_error)?;
    read_summaries(rows)
}

fn read_summaries(mut rows: Rows<'_>) -> Result<Vec<ItemSummary>, VaultError> {
    let mut summaries = Vec::new();
    while let Some(row) = rows.next().map_err(storage_error)? {
        let json: String = row.get(0).map_err(storage_error)?;
        summaries.push(serde_json::from_str(&json).map_err(storage_error)?);
    }
    Ok(summaries)
}

pub(crate) fn latest_sequence(database: &Connection) -> Result<i64, VaultError> {
    database
        .query_row(
            "SELECT coalesce(max(sequence), 0) FROM record_versions",
            [],
            |row| row.get(0),
        )
        .map_err(storage_error)
}

pub(crate) fn scan_changes(
    database: &Connection,
    after: i64,
    through: i64,
    limit: usize,
) -> Result<Vec<(i64, Change)>, VaultError> {
    let mut statement = database
        .prepare(
            "SELECT sequence, item_id, kind, revision FROM record_versions
             WHERE sequence > ?1 AND sequence <= ?2 ORDER BY sequence LIMIT ?3",
        )
        .map_err(storage_error)?;
    let mut rows = statement
        .query(params![after, through, limit as i64])
        .map_err(storage_error)?;
    let mut changes = Vec::new();
    while let Some(row) = rows.next().map_err(storage_error)? {
        let kind: String = row.get(2).map_err(storage_error)?;
        changes.push((
            row.get(0).map_err(storage_error)?,
            Change {
                item_id: row.get(1).map_err(storage_error)?,
                kind: serde_json::from_value(serde_json::Value::String(kind))
                    .map_err(storage_error)?,
                revision: u64::try_from(row.get::<_, i64>(3).map_err(storage_error)?)
                    .map_err(storage_error)?,
            },
        ));
    }
    Ok(changes)
}

pub(crate) fn new_id(database: &Connection, prefix: &str) -> Result<String, VaultError> {
    database
        .query_row(
            "SELECT ?1 || '_' || lower(hex(randomblob(16)))",
            [prefix],
            |row| row.get(0),
        )
        .map_err(storage_error)
}

pub(crate) fn revision_timestamp(
    write: &Write<'_, '_>,
    previous: &str,
) -> Result<String, VaultError> {
    if compare_utc(write.timestamp, previous).is_gt() {
        return Ok(write.timestamp.into());
    }
    // Independent writes can share the same clock tick.
    write
        .database
        .query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', ?1, '+0.001 seconds')",
            [previous],
            |row| row.get(0),
        )
        .map_err(storage_error)
}

pub(crate) fn kind_name(kind: RecordKind) -> &'static str {
    match kind {
        RecordKind::Observation => "observation",
        RecordKind::Trigger => "trigger",
        RecordKind::Assessment => "assessment",
        RecordKind::Concern => "concern",
        RecordKind::Guardrail => "guardrail",
        RecordKind::Goal => "goal",
        RecordKind::Task => "task",
    }
}

pub(crate) fn revisions(
    database: &Connection,
    item_id: &str,
    before: Option<i64>,
    limit: usize,
) -> Result<Vec<ItemSummary>, VaultError> {
    if !database
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM record_heads WHERE item_id = ?1)",
            [item_id],
            |row| row.get::<_, bool>(0),
        )
        .map_err(storage_error)?
    {
        return Err(VaultError::MissingItem {
            item_id: item_id.into(),
        });
    }
    let mut statement = database
        .prepare(
            "SELECT record_json FROM record_versions
         WHERE item_id = ?1 AND (?2 IS NULL OR revision < ?2)
         ORDER BY revision DESC LIMIT ?3",
        )
        .map_err(storage_error)?;
    let mut rows = statement
        .query(params![item_id, before, limit as i64])
        .map_err(storage_error)?;
    let mut summaries = Vec::new();
    while let Some(row) = rows.next().map_err(storage_error)? {
        let json: String = row.get(0).map_err(storage_error)?;
        summaries.push(serde_json::from_str(&json).map_err(storage_error)?);
    }
    Ok(summaries)
}

pub(crate) fn deferred_triggers(
    database: &Connection,
    after: &str,
    due_at: &str,
    limit: usize,
) -> Result<Vec<ItemSummary>, VaultError> {
    let mut statement = database
        .prepare(
            "SELECT json_extract(v.record_json, '$.payload.triage.review_after'), v.record_json
         FROM record_heads h JOIN record_versions v
           ON v.item_id = h.item_id AND v.revision = h.revision
         WHERE h.item_id > ?1 AND h.kind = 'trigger'
           AND json_extract(v.record_json, '$.state') = 'deferred'
           AND json_type(v.record_json, '$.payload.triage.review_after') = 'text'
         ORDER BY h.item_id",
        )
        .map_err(storage_error)?;
    let mut rows = statement.query([after]).map_err(storage_error)?;
    let mut summaries = Vec::new();
    while let Some(row) = rows.next().map_err(storage_error)? {
        let review_after: String = row.get(0).map_err(storage_error)?;
        if !compare_utc(&review_after, due_at).is_gt() {
            let json: String = row.get(1).map_err(storage_error)?;
            summaries.push(serde_json::from_str(&json).map_err(storage_error)?);
            if summaries.len() == limit {
                break;
            }
        }
    }
    Ok(summaries)
}

pub(crate) fn save_state_reason(
    database: &Transaction<'_>,
    item_id: &str,
    revision: u64,
    reason: &str,
) -> Result<(), VaultError> {
    database
        .execute(
            "INSERT INTO state_reasons (item_id, revision, reason) VALUES (?1, ?2, ?3)",
            params![
                item_id,
                i64::try_from(revision).map_err(storage_error)?,
                reason
            ],
        )
        .map_err(storage_error)?;
    Ok(())
}

pub(crate) fn state_reason(
    database: &Connection,
    item_id: &str,
    revision: u64,
) -> Result<Option<String>, VaultError> {
    database
        .query_row(
            "SELECT reason FROM state_reasons WHERE item_id = ?1 AND revision = ?2",
            params![item_id, i64::try_from(revision).map_err(storage_error)?],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)
}
