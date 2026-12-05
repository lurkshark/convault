use std::{collections::BTreeMap, path::Path};

use crate::{FixtureError, FixtureLimits, FixtureOperations};

// Fail-first adapter. The baseline always dispatches to its in-memory fixture.
pub(super) async fn run_fixture(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
    limits: FixtureLimits,
    _operations: &mut dyn FixtureOperations,
) -> Result<serde_json::Value, FixtureError> {
    crate::run_fixture_with_limits(worker, source, args, type_check, limits).await
}
