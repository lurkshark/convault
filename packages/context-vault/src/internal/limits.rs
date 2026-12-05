use std::{collections::BTreeMap, error::Error, path::Path};

use serde_json::Value;

use crate::{FixtureError, FixtureErrorKind, FixtureLimits, internal};

// Run the baseline host through the new interface for fail-first evals.
pub(super) async fn run_fixture(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
    _limits: FixtureLimits,
) -> Result<Value, FixtureError> {
    internal::run_fixture(worker, source, args, type_check).await
}

pub(super) fn execution_error_kind(_error: &(dyn Error + Send + Sync)) -> FixtureErrorKind {
    FixtureErrorKind::Execution
}
