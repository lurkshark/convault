use serde_json::Value;
use vault::VaultSession;

use crate::ViewError;

pub(super) fn deliver(
    _session: &VaultSession<'_>,
    _invocation_id: &str,
    _operation: &str,
    brief: Value,
) -> Result<Value, ViewError> {
    Ok(brief)
}
