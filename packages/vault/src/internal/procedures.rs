use serde_json::Value;

use crate::{Mode, ProcedureRevision, ProcedureSummary, SaveProcedure, VaultError, VaultSession};

pub(super) fn save(
    _session: &VaultSession<'_>,
    _args: SaveProcedure,
) -> Result<ProcedureRevision, VaultError> {
    todo!("save a procedure revision")
}

pub(super) fn read(
    _session: &VaultSession<'_>,
    _alias: &str,
    _revision: Option<u64>,
) -> Result<ProcedureRevision, VaultError> {
    todo!("read a procedure revision")
}

pub(super) fn list(_session: &VaultSession<'_>) -> Result<Vec<ProcedureSummary>, VaultError> {
    todo!("list procedure summaries")
}

pub(super) fn validate_args(_parameters: &Value, _args: &Value) -> Result<(), VaultError> {
    todo!("validate procedure arguments")
}

pub(super) fn narrow<'invocation>(
    session: &'invocation VaultSession<'_>,
    _mode: Mode,
) -> VaultSession<'invocation> {
    // Temporary pass-through for fail-first evals.
    match &session.invocation {
        Some(invocation) => session.with_invocation(invocation.deadline, invocation.on_commit),
        None => crate::invocation::session(session.vault, session.actor, session.mode),
    }
}
