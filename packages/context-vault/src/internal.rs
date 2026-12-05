use std::{collections::BTreeMap, io, path::Path};

use crate::FixtureError;

pub(super) async fn run_fixture(
    _worker: &Path,
    _source: &str,
    _args: &BTreeMap<String, String>,
    _type_check: bool,
) -> Result<serde_json::Value, FixtureError> {
    Err(FixtureError::Execution(
        io::Error::other("fixture execution is pending implementation").into(),
    ))
}
