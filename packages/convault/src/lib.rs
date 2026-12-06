//! Public API for context-vault.

use std::{
    collections::BTreeMap,
    error::Error,
    fmt,
    future::Future,
    io,
    path::{Path, PathBuf},
    time::Duration,
};

#[path = "internal/dispatch.rs"]
mod dispatch;
#[path = "internal/execute.rs"]
mod execute;
mod internal;
#[path = "internal/knowledge.rs"]
mod knowledge;
#[path = "internal/limits.rs"]
mod limits;
#[path = "internal/operations.rs"]
mod operations;
#[path = "internal/receipt.rs"]
mod receipt;
#[path = "internal/recovery_api.rs"]
mod recovery_api;
#[path = "internal/session.rs"]
mod session;
#[path = "internal/store.rs"]
mod store;
#[path = "internal/worker_check.rs"]
mod worker_check;

pub use receipt::MutationReceipt;

/// An open connection to a local context vault.
pub struct VaultStore(store::Store);

impl VaultStore {
    /// Create a local vault, or reopen an existing vault without changing its identity.
    /// Applies supported schema upgrades before returning.
    pub fn initialize(vault: &Path) -> Result<Self, VaultError> {
        store::Store::initialize(vault).map(Self)
    }

    /// Open an initialized local vault, applying supported schema upgrades.
    /// This entry point requires an existing vault database.
    pub fn open(vault: &Path) -> Result<Self, VaultError> {
        store::Store::open(vault).map(Self)
    }

    /// Read durable vault metadata and the verified settings of this connection.
    pub fn info(&self) -> Result<VaultInfo, VaultError> {
        self.0.info()
    }

    /// Back up the committed SQLite snapshot to a new file.
    pub fn backup(&self, output: &Path) -> Result<(), VaultError> {
        recovery_api::backup(&self.0, output)
    }

    /// Restore a snapshot to a new vault directory and rotate its epoch.
    pub fn restore(vault: &Path, input: &Path) -> Result<Self, VaultError> {
        recovery_api::restore(vault, input).map(Self)
    }

    /// Dispatch one named vault operation directly, with named plain JSON arguments.
    ///
    /// The actor and grants are host bindings. Domain outcomes use the same envelope
    /// as checked ctx calls. An execution failure reports a host or commit failure.
    pub fn dispatch(
        &mut self,
        operation: &str,
        arguments: &serde_json::Value,
        actor: &str,
        grants: &[VaultGrant],
    ) -> Result<serde_json::Value, ExecutionFailure> {
        dispatch::run(&mut self.0, operation, arguments, actor, grants)
    }

    /// Export a bounded selection of exact revisions as a new Markdown pack.
    pub fn export_knowledge(
        &self,
        selection: &serde_json::Value,
        output: &Path,
        actor: &str,
        grants: &[VaultGrant],
    ) -> Result<serde_json::Value, ExecutionFailure> {
        knowledge::export(&self.0, selection, output, actor, grants)
    }

    /// Execute a checked guest program with JSON args and host-bound authorization.
    pub async fn execute(
        &mut self,
        worker: &Path,
        source: &str,
        args: &serde_json::Value,
        options: ExecutionOptions<'_>,
    ) -> ExecutionReport {
        execute::run(&mut self.0, worker, source, args, options).await
    }
}

/// Independent capabilities granted by the host for one execution.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum VaultGrant {
    Read,
    Work,
    Policy,
}

/// Host bindings and limits for a checked vault execution.
#[derive(Clone, Copy, Debug)]
pub struct ExecutionOptions<'a> {
    pub actor: &'a str,
    pub grants: &'a [VaultGrant],
    pub limits: FixtureLimits,
    /// Optional fault at a matching mutation, selected by the host.
    pub fault: Option<ExecutionFault<'a>>,
}

/// Host-side fault injection for capture recovery evals.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ExecutionFault<'a> {
    /// Roll back after staging all writes and before committing.
    BeforeCommit { request_id: &'a str },
    /// Commit the mutation and stop execution before acknowledging it.
    AfterCommitBeforeReply { request_id: &'a str },
}

/// The bounded output and known mutation outcomes of a single execution.
#[derive(Debug)]
pub struct ExecutionReport {
    pub execution_id: String,
    pub prints: String,
    pub receipts: Vec<MutationReceipt>,
    pub unresolved_request_ids: Vec<String>,
    /// A domain error envelope can be the value of a completed execution.
    pub outcome: Result<serde_json::Value, ExecutionFailure>,
}

impl MutationReceipt {
    /// The inclusive event range of a batch that emitted events.
    pub fn seq_range(&self) -> Option<SequenceRange> {
        receipt::seq_range(self)
    }
}

/// The first and last event sequences affected by a batch, both inclusive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SequenceRange {
    pub first: u64,
    pub last: u64,
}

/// A checked execution that stopped without producing its final value.
#[derive(Debug)]
pub struct ExecutionFailure {
    pub status: ExecutionFailureStatus,
    pub code: String,
    pub message: String,
}

/// What the host knows at the point where an execution stopped.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ExecutionFailureStatus {
    /// The guest or execution host failed. Earlier receipts are still valid.
    Failed,
    /// The interrupted mutation is known to have made no commit.
    NotCommitted,
    /// The interrupted mutation was dispatched and needs recovery.
    Unknown,
}

/// The durable identity and effective SQLite configuration of an open vault.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultInfo {
    pub schema_version: u32,
    pub vault_id: String,
    pub instance_epoch: String,
    pub sqlite_version: String,
    pub connection: VaultConnectionSettings,
}

/// Verified settings read from the store's SQLite connection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultConnectionSettings {
    pub journal_mode: String,
    pub synchronous: String,
    pub foreign_keys: bool,
    pub busy_timeout_ms: u64,
}

/// A vault failure category suitable for matching without parsing a diagnostic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum VaultErrorKind {
    /// The vault has not been initialized.
    NotInitialized,
    /// The database belongs to another application or has no vault marker.
    UnrelatedDatabase,
    /// The marked vault's schema version is unsupported.
    UnsupportedSchema,
    /// SQLite could not acquire a lock within the contention budget.
    Busy,
    /// Another vault failure.
    Other,
}

/// Failure to create, open, or inspect a local vault.
#[derive(Debug)]
pub struct VaultError {
    kind: VaultErrorKind,
    source: Box<dyn Error + Send + Sync>,
}

impl VaultError {
    /// Return the category of this failure.
    pub fn kind(&self) -> VaultErrorKind {
        self.kind
    }
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.source.fmt(f)
    }
}

impl Error for VaultError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.source.as_ref())
    }
}

/// Failure to select a compatible worker or execute a fixture program.
#[derive(Debug)]
pub enum FixtureError {
    /// The requested worker could not be used.
    Worker { path: PathBuf, source: io::Error },
    /// The fixture invocation failed.
    Execution(Box<dyn Error + Send + Sync>),
}

/// A fixture failure category suitable for matching without parsing a diagnostic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FixtureErrorKind {
    /// The worker could not be selected or prepared.
    Worker,
    /// The type checker rejected the program.
    Typing,
    /// The host rejected the type or shape of a fixture callback's arguments.
    CallbackType,
    /// The guest requested an unavailable callback.
    UnknownCallback,
    /// The host denied an OS operation.
    HostAccessDenied,
    /// The invocation exceeded a budget.
    Limit(FixtureLimit),
    /// An active invocation was interrupted and its checkout was discarded.
    Interrupted {
        reason: FixtureInterruption,
        /// Whether cleanup observed the subprocess exit.
        worker_exit_confirmed: bool,
    },
    /// Another execution failure.
    Execution,
}

/// Why the host interrupted an active fixture invocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FixtureInterruption {
    /// The caller's interruption future resolved.
    Requested,
    /// The invocation deadline elapsed.
    Deadline,
}

/// The budget that caused a fixture invocation to fail.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FixtureLimit {
    SourceBytes,
    ArgsBytes,
    ResultBytes,
    ResultDepth,
    PrintBytes,
    FixtureCalls,
    GuestExecution,
}

impl FixtureError {
    /// Return the category of this failure.
    pub fn kind(&self) -> FixtureErrorKind {
        match self {
            Self::Worker { .. } => FixtureErrorKind::Worker,
            Self::Execution(source) => limits::execution_error_kind(source.as_ref()),
        }
    }
}

impl fmt::Display for FixtureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Worker { path, source } => write!(f, "worker {}: {source}", path.display()),
            Self::Execution(source) => write!(f, "fixture execution: {source}"),
        }
    }
}

impl Error for FixtureError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Worker { source, .. } => Some(source),
            Self::Execution(source) => Some(source.as_ref()),
        }
    }
}

/// Host-side budgets for one fixture invocation.
#[derive(Clone, Copy, Debug)]
pub struct FixtureLimits {
    /// UTF-8 bytes of source.
    pub max_source_bytes: usize,
    /// Total UTF-8 bytes in the keys and values of `args`.
    pub max_args_bytes: usize,
    /// UTF-8 bytes of the compact JSON result.
    pub max_result_bytes: usize,
    /// Maximum result nesting depth, with the root value at depth zero.
    pub max_result_depth: usize,
    /// Total UTF-8 bytes printed, including line endings, across the invocation.
    pub max_print_bytes: usize,
    /// Number of fixture callback attempts, excluding module and stub imports.
    pub max_fixture_calls: usize,
}

impl Default for FixtureLimits {
    fn default() -> Self {
        Self {
            max_source_bytes: 64 * 1024,
            max_args_bytes: 64 * 1024,
            max_result_bytes: 1024 * 1024,
            max_result_depth: 64,
            max_print_bytes: 64 * 1024,
            max_fixture_calls: 16,
        }
    }
}

/// Execute Python with a fresh fixture, binding `args` as a string-valued dictionary.
///
/// `worker` must be an absolute path to a compatible Monty worker executable.
/// Uses [`FixtureLimits::default`] and returns the guest's final value as plain JSON.
pub async fn run_fixture(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
) -> Result<serde_json::Value, FixtureError> {
    run_fixture_with_limits(worker, source, args, type_check, FixtureLimits::default()).await
}

/// Execute a fixture with explicit host budgets and finite worker safeguards.
///
/// Budget values are inclusive maxima. The worker path and result follow the same
/// contract as [`run_fixture`].
pub async fn run_fixture_with_limits(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
    limits: FixtureLimits,
) -> Result<serde_json::Value, FixtureError> {
    limits::run_fixture(worker, source, args, type_check, limits).await
}

/// Host operations available to the fixture program for one invocation.
pub trait FixtureOperations: Send {
    /// Add an observation with a validated body. An error message becomes a guest `ValueError`.
    fn add_observation(&mut self, body: &str) -> Result<serde_json::Value, String>;

    /// Read a record by ID. An error message becomes a guest `KeyError`.
    fn read_record(&mut self, record_id: &str) -> Result<serde_json::Value, String>;
}

/// Execute a fixture with caller-supplied operations and explicit host budgets.
///
/// Worker selection, bound `args`, and type checking follow [`run_fixture`].
/// Operation replies use the result byte and depth bounds in [`FixtureLimits::default`].
/// The supplied result limits apply to the guest's final value.
pub async fn run_fixture_with_operations(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
    limits: FixtureLimits,
    operations: &mut dyn FixtureOperations,
) -> Result<serde_json::Value, FixtureError> {
    operations::run_fixture(worker, source, args, type_check, limits, operations).await
}

/// Execute a fixture with explicit budgets, a deadline, and a caller interrupt.
///
/// Once the fresh checkout is acquired, `invocation_timeout` bounds program
/// execution and `interrupt` can request early termination by resolving to `()`.
/// An interruption discards the checkout and returns an execution error with
/// [`FixtureErrorKind::Interrupted`] after a bounded attempt to confirm worker exit.
/// Worker selection and the guest result follow the same contract as [`run_fixture`].
pub async fn run_fixture_interruptible(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
    limits: FixtureLimits,
    invocation_timeout: Duration,
    interrupt: impl Future<Output = ()> + Send,
) -> Result<serde_json::Value, FixtureError> {
    session::run_fixture(
        worker,
        source,
        args,
        type_check,
        limits,
        invocation_timeout,
        interrupt,
    )
    .await
}

/// Verify an absolute path to the compatible Monty worker and report its version.
pub async fn verify_worker(worker: &Path) -> io::Result<String> {
    worker_check::verify_worker(worker).await
}

/// Report the version of the linked SQLite engine.
pub fn linked_sqlite_version() -> &'static str {
    rusqlite::version()
}
