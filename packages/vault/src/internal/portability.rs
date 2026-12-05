//! Snapshot exchange through the same read and write transactions as the vault.

use rusqlite::{Connection, Transaction, TransactionBehavior};
use serde::Serialize;
use serde_json::json;

use crate::internal::{check_deadline, requests, requests::sha256, storage_error};
use crate::*;

#[path = "portability/import.rs"]
mod import;
#[path = "portability/store.rs"]
mod store;
#[path = "portability/validate.rs"]
mod validate;

type VersionKey = (String, u64);

const APPLY: &str = "apply_import";

pub(super) fn create_schema(database: &Transaction<'_>) -> Result<(), VaultError> {
    store::create_schema(database)
}

pub(crate) fn export(
    session: &VaultSession<'_>,
    limits: SnapshotLimits,
) -> Result<VaultSnapshot, VaultError> {
    let ceiling = SnapshotLimits::default();
    let limits = SnapshotLimits {
        max_versions: limits.max_versions.min(ceiling.max_versions),
        max_procedures: limits.max_procedures.min(ceiling.max_procedures),
        max_bytes: limits.max_bytes.min(ceiling.max_bytes),
    };
    consistent_read(session, |database| {
        store::snapshot(database, store::identity(database)?, limits)
    })
}

pub(crate) fn plan(
    session: &VaultSession<'_>,
    batch: &ImportBatch,
) -> Result<ImportPlan, VaultError> {
    let hash = batch_hash(session, batch)?;
    consistent_read(session, |database| {
        Ok(import::prepare(database, session.mode, batch, hash)?.plan)
    })
}

pub(crate) fn apply(
    session: &VaultSession<'_>,
    batch: &ImportBatch,
    plan: &ImportPlan,
    request_id: &str,
) -> Result<ImportResult, VaultError> {
    use ImportConflictCode::*;
    if session.mode == Mode::Read {
        return Err(VaultError::CapabilityDenied { operation: APPLY });
    }
    let hash = batch_hash(session, batch)?;
    let limits = SnapshotLimits::default();
    if plan.entries.len() > limits.max_versions + limits.max_procedures
        || plan.versions.len() > limits.max_versions
    {
        return Err(reject(InvalidVersionMapping));
    }
    let plan_digest = bounded_json(plan, limits.max_bytes * 4, "plan")?;
    // Include the reviewed plan in the receipt binding. The batch is already hashed.
    requests::commit_checked(
        session,
        APPLY,
        request_id,
        json!([hash, sha256(&plan_digest)]),
        &std::time::SystemTime::now,
        |database| authorize_replay(database, session.mode, batch, plan),
        |write| {
            check_destination(write.database, plan)?;
            if plan.batch_hash != hash {
                return Err(reject(BatchChanged));
            }
            let prepared = import::prepare(write.database, session.mode, batch, hash.clone())?;
            if !prepared.plan.conflicts.is_empty() {
                return Err(VaultError::ImportRejected {
                    conflicts: prepared.plan.conflicts,
                });
            }
            if !plan.conflicts.is_empty() {
                return Err(VaultError::ImportRejected {
                    conflicts: plan.conflicts.clone(),
                });
            }
            for entry in &prepared.plan.entries {
                if let Some(prior) = plan
                    .entries
                    .iter()
                    .find(|prior| prior.subject == entry.subject)
                    && prior.expected_revision != entry.expected_revision
                {
                    return Err(VaultError::ImportRejected {
                        conflicts: vec![ImportConflict {
                            subject: entry.subject.clone(),
                            code: StaleRevision,
                        }],
                    });
                }
            }
            if prepared.plan.versions != plan.versions {
                return Err(reject(InvalidVersionMapping));
            }
            if prepared.plan.entries != plan.entries {
                return Err(reject(BatchChanged));
            }
            prepared.apply(write, &batch.snapshot.origin)
        },
    )
}

fn authorize_replay(
    database: &Connection,
    mode: Mode,
    batch: &ImportBatch,
    plan: &ImportPlan,
) -> Result<(), VaultError> {
    check_destination(database, plan)?;
    if mode == Mode::Policy {
        return Ok(());
    }
    let mut conflicts = Vec::new();
    for entry in plan
        .entries
        .iter()
        .filter(|entry| matches!(entry.action, ImportAction::Create | ImportAction::Update))
    {
        let policy = match &entry.subject {
            ImportSubject::Record(id) => batch.snapshot.records.iter().any(|record| {
                record.record["id"] == *id
                    && matches!(
                        record.record["kind"].as_str(),
                        Some("concern" | "guardrail")
                    )
            }),
            ImportSubject::Procedure(alias) => {
                let proposed_policy = batch.snapshot.procedures.iter().any(|procedure| {
                    procedure.definition.summary.alias == *alias
                        && procedure.definition.summary.mode == Mode::Policy
                });
                proposed_policy
                    || match entry.expected_revision {
                        Some(revision) => {
                            procedures::read_revision(database, alias, Some(revision))?
                                .summary
                                .mode
                                == Mode::Policy
                        }
                        None => false,
                    }
            }
            ImportSubject::Batch => false,
        };
        if policy {
            conflicts.push(ImportConflict {
                subject: entry.subject.clone(),
                code: ImportConflictCode::CapabilityDenied,
            });
        }
    }
    if conflicts.is_empty() {
        Ok(())
    } else {
        Err(VaultError::ImportRejected { conflicts })
    }
}

fn check_destination(database: &Connection, plan: &ImportPlan) -> Result<(), VaultError> {
    if plan.destination != store::identity(database)? {
        return Err(reject(ImportConflictCode::DestinationMismatch));
    }
    Ok(())
}

fn reject(code: ImportConflictCode) -> VaultError {
    VaultError::ImportRejected {
        conflicts: vec![ImportConflict {
            subject: ImportSubject::Batch,
            code,
        }],
    }
}

fn consistent_read<T>(
    session: &VaultSession<'_>,
    read: impl FnOnce(&Connection) -> Result<T, VaultError>,
) -> Result<T, VaultError> {
    session.with_read(|database| {
        let transaction = Transaction::new_unchecked(database, TransactionBehavior::Deferred)
            .map_err(storage_error)?;
        let result = read(&transaction)?;
        transaction.commit().map_err(storage_error)?;
        Ok(result)
    })
}

fn batch_hash(session: &VaultSession<'_>, batch: &ImportBatch) -> Result<String, VaultError> {
    check_deadline(session.invocation.as_ref().map(|binding| binding.deadline))?;
    let limits = SnapshotLimits::default();
    if batch.snapshot.records.len() > limits.max_versions
        || batch.snapshot.procedures.len() > limits.max_procedures
        || !validate::batch_depth(batch)
    {
        return Err(VaultError::ValidationError { field: "batch" });
    }
    Ok(sha256(&bounded_json(batch, limits.max_bytes, "batch")?))
}

fn bounded_json(
    value: &impl Serialize,
    limit: usize,
    field: &'static str,
) -> Result<Vec<u8>, VaultError> {
    struct Buffer {
        bytes: Vec<u8>,
        limit: usize,
    }

    impl std::io::Write for Buffer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if bytes.len() > self.limit - self.bytes.len() {
                return Err(std::io::Error::other("portable JSON limit exceeded"));
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let mut buffer = Buffer {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer(&mut buffer, value).map_err(|error| {
        if error.is_io() {
            VaultError::ValidationError { field }
        } else {
            storage_error(error)
        }
    })?;
    Ok(buffer.bytes)
}
