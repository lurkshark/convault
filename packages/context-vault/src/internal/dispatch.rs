use serde_json::Value;

use crate::{ExecutionFailure, ExecutionFailureStatus, VaultGrant, store::Store};

pub(super) fn run(
    _store: &mut Store,
    _operation: &str,
    _arguments: &Value,
    _actor: &str,
    _grants: &[VaultGrant],
) -> Result<Value, ExecutionFailure> {
    Err(ExecutionFailure {
        status: ExecutionFailureStatus::Failed,
        code: "UNIMPLEMENTED".into(),
        message: "direct vault dispatch is not implemented".into(),
    })
}
