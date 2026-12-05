//! Disposable stubs for the snapshot and import evals.

use crate::{
    ImportBatch, ImportPlan, ImportResult, SnapshotLimits, VaultError, VaultSession, VaultSnapshot,
};

pub(crate) fn export(
    _session: &VaultSession<'_>,
    _limits: SnapshotLimits,
) -> Result<VaultSnapshot, VaultError> {
    todo!("export a consistent portable snapshot")
}

pub(crate) fn plan(
    _session: &VaultSession<'_>,
    _batch: &ImportBatch,
) -> Result<ImportPlan, VaultError> {
    todo!("plan an import against the destination vault")
}

pub(crate) fn apply(
    _session: &VaultSession<'_>,
    _batch: &ImportBatch,
    _plan: &ImportPlan,
    _request_id: &str,
) -> Result<ImportResult, VaultError> {
    todo!("revalidate and apply an import atomically")
}
