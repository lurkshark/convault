//! Disposable fail-first stubs for filesystem interchange.

use super::*;

pub(super) fn export(
    _session: &VaultSession<'_>,
    _directory: &Path,
    _limits: SnapshotLimits,
) -> Result<(), InterchangeError> {
    unimplemented!("OKF export")
}

pub(super) fn plan_import(
    _session: &VaultSession<'_>,
    _directory: &Path,
    _adopt_policy: bool,
) -> Result<OkfImportPlan, InterchangeError> {
    unimplemented!("OKF import planning")
}

pub(super) fn apply_import(
    _session: &VaultSession<'_>,
    _directory: &Path,
    _plan: &OkfImportPlan,
    _request_id: &str,
) -> Result<ImportResult, InterchangeError> {
    unimplemented!("OKF verified apply")
}
