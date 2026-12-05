//! Public API for vault.

use std::error::Error;
use std::fmt;
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};

#[path = "internal/continuation.rs"]
mod continuation;
#[path = "internal/evidence.rs"]
mod evidence;
#[path = "internal/goal_state.rs"]
mod goal_state;
mod internal;
#[path = "internal/invocation.rs"]
mod invocation;
#[path = "internal/observation.rs"]
mod observation;
#[path = "internal/planner.rs"]
mod planner;
mod planning;
mod portability;
#[path = "internal/portability.rs"]
mod portability_service;
#[path = "internal/procedures.rs"]
mod procedures;
mod records;
#[path = "internal/recovery.rs"]
mod recovery;
mod work;
#[path = "internal/work.rs"]
mod work_service;

pub use invocation::VaultSession;
pub use planning::*;
pub use portability::*;
pub use records::*;
pub use work::*;

/// An opaque identity assigned by the host when a vault is initialized.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultId(String);

impl VaultId {
    /// Returns the opaque value for use across process boundaries.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An opaque epoch identifying the vault's change log.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChangeLogEpoch(String);

impl ChangeLogEpoch {
    /// Returns the opaque value for use across process boundaries.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A handle bound to an explicitly selected local vault.
#[derive(Debug)]
pub struct Vault {
    inner: internal::Vault,
}

impl Vault {
    /// Initializes a local vault at the supplied directory.
    pub fn initialize(directory: &Path) -> Result<Self, VaultError> {
        internal::initialize(directory).map(|inner| Self { inner })
    }

    /// Opens the vault at the supplied directory.
    pub fn open(directory: &Path) -> Result<Self, VaultError> {
        internal::open(directory).map(|inner| Self { inner })
    }

    /// Opens a selected vault with a host-supplied SQLite writer lock wait budget.
    pub fn open_with_lock_wait(
        directory: &Path,
        lock_wait: std::time::Duration,
    ) -> Result<Self, VaultError> {
        continuation::open_with_lock_wait(directory, lock_wait)
    }

    /// Publishes a consistent SQLite snapshot at a new file path.
    /// The snapshot includes committed WAL data and can be read independently.
    pub fn backup(&self, destination: &Path) -> Result<(), VaultError> {
        recovery::backup(&self.inner, destination)
    }

    /// Restores a SQLite snapshot into a new vault directory and opens it.
    /// The restored vault keeps its ID and history, starts a new change-log epoch,
    /// and requires reconciliation of previously claimed tasks.
    pub fn restore(backup: &Path, directory: &Path) -> Result<Self, VaultError> {
        recovery::restore(backup, directory).map(|inner| Self { inner })
    }

    /// Returns the selected vault's ID.
    pub fn id(&self) -> &VaultId {
        &self.inner.id
    }

    /// Returns the selected vault's change-log epoch.
    pub fn change_log_epoch(&self) -> &ChangeLogEpoch {
        &self.inner.change_log_epoch
    }

    /// Binds an invocation's actor and capabilities to this vault.
    pub fn session<'vault>(&'vault self, actor: &'vault str, mode: Mode) -> VaultSession<'vault> {
        invocation::session(&self.inner, actor, mode)
    }
}

/// Capabilities the host grants to a caller.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Read,
    Work,
    Policy,
}

/// Host API version stamped on each saved procedure revision.
pub const PROCEDURE_API_VERSION: &str = "context-vault/0.2";

/// Caller-supplied definition of a procedure revision.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SaveProcedure {
    pub alias: String,
    pub description: String,
    pub parameters: serde_json::Value,
    pub code: String,
    pub mode: Mode,
    /// Zero creates an alias. A replacement must name the current revision.
    pub expected_revision: u64,
    pub request_id: String,
}

/// Metadata for one procedure revision, suitable for source-free discovery.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ProcedureSummary {
    pub alias: String,
    pub description: String,
    pub parameters: serde_json::Value,
    pub mode: Mode,
    pub api_version: String,
    pub revision: u64,
    pub source_hash: String,
    pub created_by: String,
    pub created_at: String,
    pub updated_by: String,
    pub updated_at: String,
}

/// An immutable procedure definition including the exact source bytes as UTF-8.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ProcedureRevision {
    #[serde(flatten)]
    pub summary: ProcedureSummary,
    pub code: String,
}

/// Validates argument data using the resolved schema of a saved or bundled procedure.
pub fn validate_procedure_args(
    parameters: &serde_json::Value,
    args: &serde_json::Value,
) -> Result<(), VaultError> {
    procedures::validate_args(parameters, args)
}

/// The compact outcome of an invocation's successful mutation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommitReceipt {
    pub operation: &'static str,
    pub request_id: String,
    /// Whether the request recovered an existing committed result.
    pub replayed: bool,
}

impl VaultSession<'_> {
    /// Binds an absolute monotonic deadline and a receipt observer to this invocation.
    ///
    /// The returned session uses the same vault, actor and mode. The observer runs
    /// synchronously after durable commit or confirmed replay and before returning
    /// the operation result. A batch reports its outer request once.
    pub fn with_invocation<'invocation>(
        &'invocation self,
        deadline: Instant,
        on_commit: &'invocation (dyn Fn(CommitReceipt) + Sync),
    ) -> VaultSession<'invocation> {
        invocation::bind(self, deadline, on_commit)
    }

    /// Uses the lesser of the caller and procedure modes with the same invocation binding.
    pub fn with_procedure_mode(&self, mode: Mode) -> VaultSession<'_> {
        procedures::narrow(self, mode)
    }

    /// Saves a user procedure revision or returns the original result on request replay.
    /// Revision conflicts identify the procedure by alias in `item_id`.
    pub fn save_procedure(&self, args: SaveProcedure) -> Result<ProcedureRevision, VaultError> {
        procedures::save(self, args)
    }

    /// Reads the current or exact revision of a user procedure in this vault.
    /// Missing-item and missing-revision errors carry the alias in `item_id`.
    pub fn read_procedure(
        &self,
        alias: &str,
        revision: Option<u64>,
    ) -> Result<ProcedureRevision, VaultError> {
        procedures::read(self, alias, revision)
    }

    /// Lists current user procedure metadata from this vault.
    pub fn list_procedures(&self) -> Result<Vec<ProcedureSummary>, VaultError> {
        procedures::list(self)
    }

    /// Saves a capture or recovers its original result on request replay.
    pub fn add_observation(&self, args: AddObservation) -> Result<ObservationResult, VaultError> {
        invocation::add_observation(self, args)
    }

    /// Reads the current Observation or its exact requested revision.
    pub fn read_item(
        &self,
        item_id: &str,
        revision: Option<u64>,
    ) -> Result<Observation, VaultError> {
        invocation::read_item(self, item_id, revision)
    }

    /// Retrieves a successful Observation receipt in this actor's request namespace.
    pub fn get_receipt(&self, request_id: &str) -> Result<Option<Receipt>, VaultError> {
        invocation::get_receipt(self, request_id)
    }
}

/// The four-part provider identity of a capture.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SourceRef {
    pub service: String,
    pub namespace: String,
    pub object_type: String,
    pub object_id: String,
}

/// Caller-supplied observation arguments.
#[derive(Clone, Debug, Deserialize)]
pub struct AddObservation {
    pub title: String,
    pub body: String,
    pub source: SourceRef,
    pub source_version: Option<String>,
    #[serde(default = "full_capture")]
    pub capture_selector: String,
    pub captured_at: Option<String>,
    pub source_occurred_at: Option<String>,
    pub source_url: Option<String>,
    #[serde(default)]
    pub is_partial: bool,
    pub request_id: String,
}

fn full_capture() -> String {
    String::from("full")
}

/// The type of the stored record.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    Observation,
    Trigger,
    Assessment,
    Concern,
    Guardrail,
    Goal,
    Task,
}

/// Lifecycle state of an observation.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationState {
    Recorded,
    Archived,
}

/// Recorded provider metadata and the hash of the immutable body.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ObservationPayload {
    pub source: SourceRef,
    pub source_version: String,
    pub capture_selector: String,
    pub content_hash: String,
    pub captured_at: Option<String>,
    pub source_occurred_at: Option<String>,
    pub source_url: Option<String>,
    pub is_partial: bool,
}

/// A relationship pinned to a specific target revision.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RecordLink {
    pub relation: String,
    pub target_id: String,
    pub target_revision: u64,
}

/// An immutable observation in the v0.2 record envelope.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Observation {
    pub id: String,
    pub kind: RecordKind,
    pub title: String,
    pub summary: String,
    pub body: String,
    pub tags: Vec<String>,
    pub state: ObservationState,
    pub revision: u64,
    pub content_revision: u64,
    pub created_at: String,
    pub created_by: String,
    pub updated_at: String,
    pub updated_by: String,
    pub content_updated_at: String,
    pub content_updated_by: String,
    pub payload: ObservationPayload,
    pub links: Vec<RecordLink>,
}

/// The original result of a successful observation mutation.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ObservationResult {
    pub item: Observation,
    pub created: bool,
}

/// A durable receipt for a successful request.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Receipt {
    pub request_id: String,
    pub actor: String,
    pub operation: String,
    /// SHA-256 of the validated arguments with defaults in compact UTF-8 JSON.
    /// Object keys are sorted recursively and arrays retain their order.
    /// The operation and request ID are stored separately.
    pub payload_hash: String,
    pub committed_at: String,
    pub result: ObservationResult,
}

/// A failure to select or operate on a vault.
#[derive(Debug)]
#[non_exhaustive]
pub enum VaultError {
    /// The supplied directory has no initialized vault.
    MissingVault,
    /// The selected vault has no item with this ID.
    MissingItem { item_id: String },
    /// The selected vault has the item but lacks this revision.
    MissingRevision { item_id: String, revision: u64 },
    /// An optimistic write expected a different current revision.
    RevisionConflict {
        item_id: String,
        expected_revision: u64,
        current_revision: u64,
    },
    /// The matching claim passed its host deadline.
    LeaseExpired { task_id: String },
    /// The presented claim or attempt does not authorize this caller.
    ClaimReplaced { task_id: String },
    /// The goal still owns at least one nonterminal task.
    GoalHasOpenTasks { goal_id: String },
    /// An argument did not meet the operation's validation requirements.
    ValidationError { field: &'static str },
    /// The bound mode does not permit the operation.
    CapabilityDenied { operation: &'static str },
    /// The capture key is already associated with different content.
    SourceVersionConflict { item_id: String },
    /// A successful request with this key had a different operation or arguments.
    IdempotencyConflict { request_id: String },
    /// The writer could not obtain the storage lock within the host's wait budget.
    Busy,
    /// The invocation ran out of time to start or commit a new mutation.
    DeadlineExceeded,
    /// The consumer position did not match the expected cursor.
    CheckpointConflict {
        consumer_id: String,
        expected_cursor: Option<String>,
        current_cursor: Option<String>,
    },
    /// The import could not be applied because one or more checks failed.
    ImportRejected { conflicts: Vec<ImportConflict> },
    /// The database uses an unrecognized SQLite user schema version.
    UnsupportedSchemaVersion { version: i64 },
    /// The vault operation failed in the storage layer.
    Storage(Box<dyn Error + Send + Sync>),
}

impl fmt::Display for VaultError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingVault => {
                formatter.write_str("no initialized vault at the supplied directory")
            }
            Self::MissingItem { item_id } => write!(formatter, "no item with ID {item_id}"),
            Self::MissingRevision { item_id, revision } => {
                write!(formatter, "no revision {revision} for item {item_id}")
            }
            Self::RevisionConflict {
                item_id,
                expected_revision,
                current_revision,
            } => write!(
                formatter,
                "item {item_id} has revision {current_revision}, expected {expected_revision}"
            ),
            Self::LeaseExpired { task_id } => write!(formatter, "claim for task {task_id} expired"),
            Self::ClaimReplaced { task_id } => {
                write!(formatter, "claim for task {task_id} does not match")
            }
            Self::GoalHasOpenTasks { goal_id } => {
                write!(formatter, "goal {goal_id} has open tasks")
            }
            Self::ValidationError { field } => write!(formatter, "invalid argument: {field}"),
            Self::CapabilityDenied { operation } => {
                write!(formatter, "operation not permitted: {operation}")
            }
            Self::SourceVersionConflict { item_id } => {
                write!(formatter, "capture body conflicts with item {item_id}")
            }
            Self::IdempotencyConflict { request_id } => {
                write!(formatter, "request key already used: {request_id}")
            }
            Self::Busy => formatter.write_str("vault writer lock wait expired"),
            Self::DeadlineExceeded => formatter.write_str("vault invocation deadline exceeded"),
            Self::CheckpointConflict { consumer_id, .. } => {
                write!(formatter, "checkpoint changed for consumer {consumer_id}")
            }
            Self::ImportRejected { conflicts } => {
                write!(
                    formatter,
                    "import has {} blocking conflicts",
                    conflicts.len()
                )
            }
            Self::UnsupportedSchemaVersion { version } => {
                write!(formatter, "unsupported vault schema version {version}")
            }
            Self::Storage(error) => write!(formatter, "vault storage error: {error}"),
        }
    }
}

impl Error for VaultError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}
