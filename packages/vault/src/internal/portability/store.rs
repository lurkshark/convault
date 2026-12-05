use std::collections::{BTreeMap, VecDeque};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::internal::{record_store, storage_error, work_store};
use crate::planner::metadata;
use crate::*;

use super::{VersionKey, bounded_json, validate::links};

pub(crate) fn create_schema(database: &Transaction<'_>) -> Result<(), VaultError> {
    database
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS portable_versions (
                subject TEXT NOT NULL,
                is_procedure INTEGER NOT NULL,
                revision INTEGER NOT NULL,
                origin_vault TEXT,
                origin_epoch TEXT,
                origin_revision INTEGER,
                origin_digest TEXT,
                reconciled INTEGER NOT NULL,
                metadata_json TEXT NOT NULL,
                PRIMARY KEY (subject, is_procedure, revision)
            );
            CREATE UNIQUE INDEX IF NOT EXISTS portable_origin_version ON portable_versions
                (subject, is_procedure, origin_vault, origin_epoch, origin_revision);",
        )
        .map_err(storage_error)
}

pub(super) fn identity(database: &Connection) -> Result<SnapshotIdentity, VaultError> {
    database
        .query_row(
            "SELECT vault_id, change_log_epoch FROM vault_meta WHERE singleton = 1",
            [],
            |row| {
                Ok(SnapshotIdentity {
                    vault_id: row.get(0)?,
                    change_log_epoch: row.get(1)?,
                })
            },
        )
        .map_err(storage_error)
}

pub(super) fn snapshot(
    database: &Connection,
    origin: SnapshotIdentity,
    limits: SnapshotLimits,
) -> Result<VaultSnapshot, VaultError> {
    let mut result = VaultSnapshot {
        origin,
        records: Vec::new(),
        procedures: Vec::new(),
    };
    let mut bytes = bounded_json(&result, limits.max_bytes, "max_bytes")?.len();
    let mut heads = database
        .prepare("SELECT item_id, revision FROM record_heads ORDER BY item_id LIMIT ?1")
        .map_err(storage_error)?;
    let mut rows = heads
        .query([limits.max_versions as i64 + 1])
        .map_err(storage_error)?;
    let mut pending = VecDeque::new();
    let mut versions = BTreeMap::new();
    while let Some(row) = rows.next().map_err(storage_error)? {
        enqueue(
            &mut pending,
            &mut versions,
            (
                row.get(0).map_err(storage_error)?,
                u64::try_from(row.get::<_, i64>(1).map_err(storage_error)?)
                    .map_err(storage_error)?,
            ),
            true,
            limits.max_versions,
        )?;
    }
    let mut read_version = database
        .prepare(
            "SELECT CASE WHEN length(CAST(record_json AS BLOB)) <= ?3 THEN record_json END
         FROM record_versions WHERE item_id = ?1 AND revision = ?2",
        )
        .map_err(storage_error)?;
    while let Some((id, revision)) = pending.pop_front() {
        let current = versions[&(id.clone(), revision)];
        let json: Option<String> = read_version
            .query_row(
                params![
                    id,
                    i64::try_from(revision).map_err(storage_error)?,
                    (limits.max_bytes - bytes) as i64
                ],
                |row| row.get(0),
            )
            .map_err(storage_error)?;
        let json = json.ok_or(VaultError::ValidationError { field: "max_bytes" })?;
        let record = serde_json::from_str(&json).map_err(storage_error)?;
        let entry = portable_record(database, &record, current)?;
        count_entry(
            &mut bytes,
            &entry,
            result.records.is_empty(),
            limits.max_bytes,
        )?;
        for link in links(&record) {
            enqueue(
                &mut pending,
                &mut versions,
                (link.target_id.clone(), link.target_revision),
                false,
                limits.max_versions,
            )?;
        }
        result.records.push(entry);
    }

    let mut procedures = database
        .prepare("SELECT alias FROM procedure_heads ORDER BY alias LIMIT ?1")
        .map_err(storage_error)?;
    let mut rows = procedures
        .query([limits.max_procedures as i64 + 1])
        .map_err(storage_error)?;
    while let Some(row) = rows.next().map_err(storage_error)? {
        if result.procedures.len() == limits.max_procedures {
            return Err(VaultError::ValidationError {
                field: "max_procedures",
            });
        }
        let alias: String = row.get(0).map_err(storage_error)?;
        let definition = procedures::read_revision(database, &alias, None)?;
        let metadata = version_metadata(database, &alias, true, definition.summary.revision)?;
        let entry = PortableProcedure {
            definition,
            extensions: metadata.extensions,
            provenance: metadata.provenance,
        };
        count_entry(
            &mut bytes,
            &entry,
            result.procedures.is_empty(),
            limits.max_bytes,
        )?;
        result.procedures.push(entry);
    }
    Ok(result)
}

fn count_entry(
    used: &mut usize,
    entry: &impl Serialize,
    first: bool,
    limit: usize,
) -> Result<(), VaultError> {
    // The empty envelope already accounts for brackets. Each later entry adds a comma.
    *used += usize::from(!first);
    let available = limit
        .checked_sub(*used)
        .ok_or(VaultError::ValidationError { field: "max_bytes" })?;
    *used += bounded_json(entry, available, "max_bytes")?.len();
    Ok(())
}

fn enqueue(
    pending: &mut VecDeque<VersionKey>,
    versions: &mut BTreeMap<VersionKey, bool>,
    key: VersionKey,
    current: bool,
    limit: usize,
) -> Result<(), VaultError> {
    if versions.contains_key(&key) {
        return Ok(());
    }
    if versions.len() == limit {
        return Err(VaultError::ValidationError {
            field: "max_versions",
        });
    }
    pending.push_back(key.clone());
    versions.insert(key, current);
    Ok(())
}

pub(super) fn portable_record(
    database: &Connection,
    record: &Record,
    current: bool,
) -> Result<PortableRecord, VaultError> {
    let (id, _, revision) = metadata(record);
    let stored = version_metadata(database, id, false, revision)?;
    let task = match record {
        Record::Task(task) if task.state == TaskState::Claimed => Some(PortableTaskDetails {
            import_requires_review: true,
            ..Default::default()
        }),
        Record::Task(task) if task.state == TaskState::Done => {
            #[derive(Default, Deserialize)]
            struct Completion {
                result: Option<Map<String, Value>>,
                external_refs: Option<Vec<Map<String, Value>>>,
            }
            let completion: Completion =
                work_store::read_details(database, id, revision)?.unwrap_or_default();
            Some(PortableTaskDetails {
                import_requires_review: false,
                result: completion.result,
                external_refs: match completion.external_refs {
                    Some(refs) => refs,
                    None => work_store::completed_artifacts(database, id)?,
                },
            })
        }
        _ => None,
    };
    let goal_resolution = match record {
        Record::Goal(goal) if matches!(goal.state, GoalState::Achieved | GoalState::Abandoned) => {
            work_store::read_details(database, id, revision)?
        }
        _ => None,
    };
    Ok(PortableRecord {
        record: serde_json::to_value(record).map_err(storage_error)?,
        current,
        extensions: stored.extensions,
        provenance: stored.provenance,
        state_reason: record_store::state_reason(database, id, revision)?,
        task,
        goal_resolution,
    })
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub(super) struct VersionMetadata {
    pub(super) extensions: Map<String, Value>,
    pub(super) provenance: Vec<VersionProvenance>,
}

pub(super) fn version_metadata(
    database: &Connection,
    id: &str,
    is_procedure: bool,
    revision: u64,
) -> Result<VersionMetadata, VaultError> {
    let mut result = VersionMetadata::default();
    let mut statement = database
        .prepare(
            "SELECT revision, metadata_json FROM portable_versions
         WHERE subject = ?1 AND is_procedure = ?2 AND revision <= ?3
         ORDER BY revision DESC LIMIT 1",
        )
        .map_err(storage_error)?;
    let number = i64::try_from(revision).map_err(storage_error)?;
    let json: Option<(i64, String)> = statement
        .query_row(params![id, is_procedure, number], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()
        .map_err(storage_error)?;
    if let Some((stored_revision, json)) = json {
        result = serde_json::from_str(&json).map_err(storage_error)?;
        if stored_revision != number {
            result.provenance.clear();
        }
    }
    Ok(result)
}

pub(super) fn save_metadata(
    database: &Transaction<'_>,
    id: &str,
    is_procedure: bool,
    revision: u64,
    metadata: VersionMetadata,
    source: Option<(&SnapshotIdentity, u64, &str, bool)>,
) -> Result<(), VaultError> {
    let (vault, epoch, source_revision, digest, reconciled) = match source {
        Some((identity, revision, digest, reconciled)) => (
            Some(identity.vault_id.as_str()),
            Some(identity.change_log_epoch.as_str()),
            Some(i64::try_from(revision).map_err(storage_error)?),
            Some(digest),
            reconciled,
        ),
        None => (None, None, None, None, false),
    };
    database.execute(
        "INSERT INTO portable_versions
         (subject, is_procedure, revision, origin_vault, origin_epoch, origin_revision, origin_digest, reconciled, metadata_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![id, is_procedure, i64::try_from(revision).map_err(storage_error)?, vault, epoch, source_revision, digest, reconciled,
            serde_json::to_string(&metadata).map_err(storage_error)?],
    ).map_err(storage_error)?;
    Ok(())
}

pub(super) struct SourceVersion {
    pub(super) local: u64,
    pub(super) source: u64,
    pub(super) digest: String,
    pub(super) reconciled: bool,
}

impl SourceVersion {
    pub(super) fn head(&self) -> u64 {
        self.local + u64::from(self.reconciled)
    }
}

pub(super) fn source_version(
    database: &Connection,
    id: &str,
    is_procedure: bool,
    origin: &SnapshotIdentity,
    revision: Option<u64>,
) -> Result<Option<SourceVersion>, VaultError> {
    source_version_where(database, id, is_procedure, origin, revision, false)
}

pub(super) fn previous_source_version(
    database: &Connection,
    id: &str,
    origin: &SnapshotIdentity,
    revision: u64,
) -> Result<Option<SourceVersion>, VaultError> {
    source_version_where(database, id, false, origin, Some(revision), true)
}

fn source_version_where(
    database: &Connection,
    id: &str,
    is_procedure: bool,
    origin: &SnapshotIdentity,
    revision: Option<u64>,
    before: bool,
) -> Result<Option<SourceVersion>, VaultError> {
    let number = revision
        .map(i64::try_from)
        .transpose()
        .map_err(storage_error)?;
    let stored: Option<(i64, i64, String, bool)> = database
        .query_row(
            "SELECT revision, origin_revision, origin_digest, reconciled FROM portable_versions
             WHERE subject = ?1 AND is_procedure = ?2 AND origin_vault = ?3 AND origin_epoch = ?4
               AND (?5 IS NULL OR (?6 AND origin_revision < ?5) OR (NOT ?6 AND origin_revision = ?5))
             ORDER BY origin_revision DESC LIMIT 1",
            params![id, is_procedure, origin.vault_id, origin.change_log_epoch, number, before],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(storage_error)?;
    stored
        .map(|(local, source, digest, reconciled)| {
            Ok(SourceVersion {
                local: u64::try_from(local).map_err(storage_error)?,
                source: u64::try_from(source).map_err(storage_error)?,
                digest,
                reconciled,
            })
        })
        .transpose()
}

pub(super) fn optional<T>(result: Result<T, VaultError>) -> Result<Option<T>, VaultError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(VaultError::MissingItem { .. } | VaultError::MissingRevision { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}
