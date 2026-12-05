use std::{collections::BTreeMap, future::Future, path::Path, time::Duration};

use crate::{FixtureError, FixtureLimits};

// Fail-first stub. Exercise the current runner without interruption controls.
pub(super) async fn run_fixture(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
    limits: FixtureLimits,
    _invocation_timeout: Duration,
    _interrupt: impl Future<Output = ()> + Send,
) -> Result<serde_json::Value, FixtureError> {
    crate::run_fixture_with_limits(worker, source, args, type_check, limits).await
}
