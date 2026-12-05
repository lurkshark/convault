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

mod internal;
#[path = "internal/limits.rs"]
mod limits;
#[path = "internal/operations.rs"]
mod operations;
#[path = "internal/session.rs"]
mod session;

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
