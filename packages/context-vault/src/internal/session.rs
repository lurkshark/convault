use std::{collections::BTreeMap, future::Future, path::Path, time::Duration};

use crate::{FixtureError, FixtureLimits, internal};

pub(super) async fn run_fixture(
    worker: &Path,
    source: &str,
    args: &BTreeMap<String, String>,
    type_check: bool,
    limits: FixtureLimits,
    invocation_timeout: Duration,
    interrupt: impl Future<Output = ()> + Send,
) -> Result<serde_json::Value, FixtureError> {
    internal::run_fixture(
        worker,
        source,
        args,
        type_check,
        limits,
        Some(invocation_timeout),
        interrupt,
    )
    .await
}
