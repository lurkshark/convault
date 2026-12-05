use std::{collections::BTreeMap, future::pending, path::Path};

use crate::{FixtureError, FixtureLimits, FixtureOperations, internal};

pub(super) async fn run_fixture(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
    limits: FixtureLimits,
    operations: &mut dyn FixtureOperations,
) -> Result<serde_json::Value, FixtureError> {
    internal::run_with_operations(
        worker,
        source,
        args,
        type_check,
        limits,
        operations,
        (None, pending()),
    )
    .await
}
