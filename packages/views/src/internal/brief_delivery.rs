use serde_json::Value;
use vault::{Materialization, VaultSession};

use crate::{ViewError, internal::record_projections};

pub(super) fn deliver(
    session: &VaultSession<'_>,
    invocation_id: &str,
    operation: &str,
    brief: Value,
) -> Result<Value, ViewError> {
    for (item_id, revision, projection) in record_projections(&brief) {
        session.register_materialization(
            invocation_id,
            Materialization {
                item_id: item_id.into(),
                revision,
                operation: operation.into(),
                bytes: projection.to_string().len(),
                line_range: None,
            },
        )?;
    }
    Ok(brief)
}
