//! Portable snapshots and revision-checked imports through a selected vault.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    BasisRef, GoalResolution, ProcedureRevision, VaultError, VaultSession, portability_service,
};

/// A vault and change-log epoch as opaque transport values.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SnapshotIdentity {
    pub vault_id: String,
    pub change_log_epoch: String,
}

/// Caller-selected export limits, clamped to the default host ceilings.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SnapshotLimits {
    /// Current and historical records share this budget.
    pub max_versions: usize,
    pub max_procedures: usize,
    /// Maximum compact UTF-8 JSON size.
    pub max_bytes: usize,
}

impl Default for SnapshotLimits {
    fn default() -> Self {
        Self {
            max_versions: 1_000,
            max_procedures: 100,
            max_bytes: 8 * 1024 * 1024,
        }
    }
}

/// Current records and procedures plus the record versions required by pinned links.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct VaultSnapshot {
    pub origin: SnapshotIdentity,
    pub records: Vec<PortableRecord>,
    pub procedures: Vec<PortableProcedure>,
}

/// A version's attribution in an earlier vault.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct VersionProvenance {
    pub vault: SnapshotIdentity,
    pub revision: u64,
    pub content_revision: Option<u64>,
    pub created_by: String,
    pub created_at: String,
    pub updated_by: String,
    pub updated_at: String,
    pub content_updated_by: Option<String>,
    pub content_updated_at: Option<String>,
}

/// Revision-specific task data that carries no claim authority.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct PortableTaskDetails {
    pub import_requires_review: bool,
    pub result: Option<Map<String, Value>>,
    pub external_refs: Vec<Map<String, Value>>,
}

/// The v0.2 record envelope and its portable version-specific data.
///
/// The revision in a current envelope is also the base revision for edits
/// imported back into the originating vault.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PortableRecord {
    /// Validated against the envelope and the payload for its declared kind on import.
    pub record: Value,
    pub current: bool,
    #[serde(default)]
    pub extensions: Map<String, Value>,
    #[serde(default)]
    pub provenance: Vec<VersionProvenance>,
    pub state_reason: Option<String>,
    pub task: Option<PortableTaskDetails>,
    pub goal_resolution: Option<GoalResolution>,
}

/// The current saved source and definition for an alias.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PortableProcedure {
    pub definition: ProcedureRevision,
    #[serde(default)]
    pub extensions: Map<String, Value>,
    #[serde(default)]
    pub provenance: Vec<VersionProvenance>,
}

/// One bounded unit of import. The default snapshot limits are the host ceilings.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ImportBatch {
    pub snapshot: VaultSnapshot,
    /// Foreign policies and policy procedures require explicit adoption by policy mode.
    pub adopt_policy: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportSubject {
    Batch,
    Record(String),
    Procedure(String),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportAction {
    Create,
    Update,
    Unchanged,
    /// A policy entry awaiting explicit adoption.
    Staged,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ImportEntry {
    pub subject: ImportSubject,
    pub action: ImportAction,
    /// Current destination revision at planning time, or none for an absent entry.
    pub expected_revision: Option<u64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportConflictCode {
    DestinationMismatch,
    BatchChanged,
    StaleRevision,
    InvalidVersionMapping,
    CapabilityDenied,
    DuplicateIdentity,
    UnresolvedReference,
    WrongKind,
    InvalidRecord,
    InvalidProcedure,
    /// A capture, episode, goal or task key already identifies another record.
    BusinessKeyConflict,
    DomainInvariant,
    ProtectedField,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ImportConflict {
    pub subject: ImportSubject,
    pub code: ImportConflictCode,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct VersionMapping {
    pub source: BasisRef,
    pub destination: BasisRef,
}

/// Reviewable import operations bound to the destination and the supplied batch.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ImportPlan {
    pub destination: SnapshotIdentity,
    /// Digest binding the plan to its import batch.
    pub batch_hash: String,
    pub entries: Vec<ImportEntry>,
    pub versions: Vec<VersionMapping>,
    pub conflicts: Vec<ImportConflict>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ImportResult {
    pub entries: Vec<ImportEntry>,
    pub versions: Vec<VersionMapping>,
}

impl VaultSession<'_> {
    /// Reads a consistent snapshot from the bound vault. Exceeding a limit
    /// returns `ValidationError` with the name of the limit as its field.
    pub fn export_snapshot(&self, limits: SnapshotLimits) -> Result<VaultSnapshot, VaultError> {
        portability_service::export(self, limits)
    }

    /// Inspects the proposed batch without changing the selected vault.
    /// Oversize input returns `ValidationError { field: "batch" }`.
    pub fn plan_import(&self, batch: &ImportBatch) -> Result<ImportPlan, VaultError> {
        portability_service::plan(self, batch)
    }

    /// Revalidates the planned batch and atomically applies it under the bound authority.
    /// The caller's request ID is used for the durable outer receipt. The
    /// session must have write capability. A plan with blocking conflicts
    /// fails with `ImportRejected`.
    pub fn apply_import(
        &self,
        batch: &ImportBatch,
        plan: &ImportPlan,
        request_id: &str,
    ) -> Result<ImportResult, VaultError> {
        portability_service::apply(self, batch, plan, request_id)
    }
}
