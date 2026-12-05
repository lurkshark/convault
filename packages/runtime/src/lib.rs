//! Public API for runtime.

use std::fmt;
use std::time::Duration;

use serde_json::{Map, Value};
use vault::{CommitReceipt, VaultSession};

#[path = "internal/execution_report.rs"]
mod execution_report;
mod internal;
#[path = "internal/invocation.rs"]
mod invocation;

/// Subprocess pool for executing fresh Python sessions.
pub struct Runtime {
    inner: internal::Runtime,
}

impl Runtime {
    /// Opens the pool using `MONTY_BINARY` when set, or `monty` on `PATH`.
    ///
    /// Returns `WORKER_MISSING` when the selected executable is unavailable and
    /// `WORKER_VERSION_MISMATCH` when it reports an incompatible version.
    pub fn new() -> Result<Self, ExecutionError> {
        internal::Runtime::new().map(|inner| Self { inner })
    }

    /// Executes source with fresh globals, the injected `args` object and the
    /// vault, actor and capabilities already bound to `session`.
    pub fn execute(
        &mut self,
        session: &VaultSession<'_>,
        source: &str,
        args: Map<String, Value>,
        limits: Limits,
    ) -> Result<Execution, ExecutionError> {
        self.inner.execute(session, source, args, limits)
    }

    /// Executes with the same inputs and budgets as `execute` and returns
    /// commit references even when guest execution fails.
    pub fn execute_with_receipts(
        &mut self,
        session: &VaultSession<'_>,
        source: &str,
        args: Map<String, Value>,
        limits: Limits,
    ) -> ExecutionReport {
        execution_report::execute(self, session, source, args, limits)
    }

    /// Executes source and reports metadata for it and any procedures it invokes.
    pub fn execute_with_metadata(
        &mut self,
        session: &VaultSession<'_>,
        source: &str,
        args: Map<String, Value>,
        limits: Limits,
    ) -> InvocationReport {
        invocation::execute(self, session, source, args, limits)
    }

    /// Runs the current revision of an alias against the selected session.
    /// An expected revision guards against running a changed definition.
    pub fn run(
        &mut self,
        session: &VaultSession<'_>,
        alias: &str,
        args: Map<String, Value>,
        expected_revision: Option<u64>,
        limits: Limits,
    ) -> InvocationReport {
        invocation::run(self, session, alias, args, expected_revision, limits)
    }

    /// Returns the guest module stub and the declaration of injected globals.
    pub fn guest_stubs() -> GuestStubs {
        invocation::guest_stubs()
    }
}

/// Outcome and accounting from the same invocation, including on failure.
#[derive(Debug)]
pub struct InvocationReport {
    pub execution: ExecutionReport,
    pub metadata: InvocationMetadata,
}

#[derive(Debug)]
pub struct InvocationMetadata {
    pub invocation_id: String,
    /// Resolved procedure definitions in invocation order.
    pub procedures: Vec<ResolvedProcedure>,
    /// Dispatched guest host operations, including virtual OS reads.
    pub host_calls: usize,
    /// UTF-8 bytes of delivered text and compact JSON bytes of delivered structured reads.
    pub returned_bytes: usize,
    /// Compact JSON size of the final value, or zero on failure.
    pub result_bytes: usize,
}

#[derive(Debug, Eq, PartialEq)]
pub struct ResolvedProcedure {
    pub alias: String,
    pub revision: u64,
    pub source_hash: String,
}

#[derive(Debug)]
pub struct GuestStubs {
    /// The contents of `context.pyi`.
    pub context: String,
    /// Python type declarations for injected globals in guest source.
    pub prelude: String,
}

/// Whether the invocation recovered or committed any mutations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommitStatus {
    None,
    Committed,
    Partial,
}

/// The guest outcome and ordered references to successful mutations.
#[derive(Debug)]
pub struct ExecutionReport {
    pub result: Result<Execution, ExecutionError>,
    pub commit_status: CommitStatus,
    pub receipts: Vec<CommitReceipt>,
}

/// Host-selected budgets for one invocation.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_memory_bytes: usize,
    pub max_host_calls: usize,
    pub max_guest_time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_memory_bytes: 64 * 1024 * 1024,
            max_host_calls: 1_000,
            max_guest_time: Duration::from_secs(5),
        }
    }
}

/// Captured stdout and the guest's final JSON value.
#[derive(Debug)]
pub struct Execution {
    pub stdout: String,
    pub value: Value,
}

/// An invocation or worker failure with a stable code and structured details.
#[derive(Debug)]
pub struct ExecutionError {
    pub code: &'static str,
    pub message: String,
    pub details: Map<String, Value>,
    pub stdout: String,
}

impl fmt::Display for ExecutionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ExecutionError {}
