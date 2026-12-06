use std::path::Path;

use serde_json::Value;

use crate::{ExecutionFailure, ExecutionFailureStatus, VaultGrant, store::Store};

pub(super) fn export(
    _store: &Store,
    _selection: &Value,
    _output: &Path,
    _actor: &str,
    _grants: &[VaultGrant],
) -> Result<Value, ExecutionFailure> {
    Err(ExecutionFailure {
        status: ExecutionFailureStatus::Failed,
        code: "NOT_IMPLEMENTED".into(),
        message: "knowledge export is unavailable".into(),
    })
}
