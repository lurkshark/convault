use serde_json::json;
use vault::{PROCEDURE_API_VERSION, ProcedureRevision, ProcedureSummary, VaultError, VaultSession};

use super::{builtins, context};
use crate::ExecutionError;

pub(super) fn read(
    session: &VaultSession<'_>,
    alias: &str,
    revision: Option<u64>,
) -> Result<ProcedureRevision, VaultError> {
    if let Some(definition) = builtins::definitions()
        .iter()
        .find(|item| item.summary.alias == alias)
    {
        if let Some(revision) = revision
            && revision != definition.summary.revision
        {
            return Err(VaultError::MissingRevision {
                item_id: alias.into(),
                revision,
            });
        }
        return Ok(definition.clone());
    }
    session.read_procedure(alias, revision)
}

pub(super) fn list(session: &VaultSession<'_>) -> Result<Vec<ProcedureSummary>, VaultError> {
    let mut entries = session.list_procedures()?;
    entries.extend(
        builtins::definitions()
            .iter()
            .map(|item| item.summary.clone()),
    );
    entries.sort_unstable_by(|left, right| left.alias.cmp(&right.alias));
    Ok(entries)
}

pub(super) fn resolve(
    session: &VaultSession<'_>,
    alias: &str,
    expected_revision: Option<u64>,
) -> Result<ProcedureRevision, ExecutionError> {
    let definition = read(session, alias, None).map_err(context::vault_error)?;
    let summary = &definition.summary;
    if let Some(expected_revision) = expected_revision
        && expected_revision != summary.revision
    {
        return Err(context::vault_error(VaultError::RevisionConflict {
            item_id: alias.into(),
            expected_revision,
            current_revision: summary.revision,
        }));
    }
    if summary.api_version != PROCEDURE_API_VERSION {
        return Err(context::structured_error(
            "API_VERSION_MISMATCH",
            format!("procedure {alias} requires an incompatible context API"),
            json!({
                "item_id": alias,
                "revision": summary.revision,
                "api_version": summary.api_version,
                "supported_api_version": PROCEDURE_API_VERSION,
            }),
        ));
    }
    Ok(definition)
}
