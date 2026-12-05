//! Public API for interchange.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vault::{ImportPlan, ImportResult, SnapshotLimits, VaultError, VaultSession};

mod internal;

/// A serializable review of an OKF import into a particular vault and epoch.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct OkfImportPlan {
    pub version: u32,
    /// SHA-256 of each actual input, keyed by bundle-relative path, including manifest.json.
    pub input_hashes: BTreeMap<String, String>,
    /// Current source revisions declared in the bundle manifest.
    pub base_revisions: BTreeMap<String, u64>,
    pub adopt_policy: bool,
    /// Destination identity, actions, expected revisions, version mappings and conflicts.
    pub vault_plan: ImportPlan,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum InterchangeError {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    InvalidInput {
        path: PathBuf,
        reason: String,
    },
    UnsafePath {
        path: PathBuf,
    },
    UnsupportedPlanVersion {
        version: u32,
    },
    InputChanged {
        path: PathBuf,
    },
    Vault(VaultError),
}

/// Writes the selected vault's bounded OKF snapshot into a directory.
pub fn export(
    session: &VaultSession<'_>,
    directory: &Path,
    limits: SnapshotLimits,
) -> Result<(), InterchangeError> {
    internal::export(session, directory, limits)
}

/// Reads a bundle and reviews its proposed import without writing to the vault.
pub fn plan_import(
    session: &VaultSession<'_>,
    directory: &Path,
    adopt_policy: bool,
) -> Result<OkfImportPlan, InterchangeError> {
    internal::plan_import(session, directory, adopt_policy)
}

/// Verifies the bundle and plan again, then applies one bounded vault batch.
pub fn apply_import(
    session: &VaultSession<'_>,
    directory: &Path,
    plan: &OkfImportPlan,
    request_id: &str,
) -> Result<ImportResult, InterchangeError> {
    internal::apply_import(session, directory, plan, request_id)
}
