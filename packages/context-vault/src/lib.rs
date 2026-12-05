//! Public API for context-vault.

use std::{
    collections::BTreeMap,
    error::Error,
    fmt, io,
    path::{Path, PathBuf},
};

mod internal;

/// Failure to select a compatible worker or execute a fixture program.
#[derive(Debug)]
pub enum FixtureError {
    /// The requested worker could not be used.
    Worker { path: PathBuf, source: io::Error },
    /// The fixture invocation failed.
    Execution(Box<dyn Error + Send + Sync>),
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

/// Execute Python with a fresh fixture, binding `args` as a string-valued dictionary.
///
/// `worker` must be an absolute path to a compatible Monty worker executable.
/// Returns the guest's final value as plain JSON.
pub async fn run_fixture(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
) -> Result<serde_json::Value, FixtureError> {
    internal::run_fixture(worker, source, args, type_check).await
}
