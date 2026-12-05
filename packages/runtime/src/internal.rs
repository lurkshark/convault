use serde_json::{Map, Value};
use vault::VaultSession;

use crate::{Execution, ExecutionError, Limits};

pub(super) struct Runtime;

impl Runtime {
    pub(super) fn new() -> Result<Self, ExecutionError> {
        Ok(Self)
    }

    pub(super) fn execute(
        &mut self,
        _session: &VaultSession<'_>,
        _source: &str,
        _args: Map<String, Value>,
        _limits: Limits,
    ) -> Result<Execution, ExecutionError> {
        Err(ExecutionError {
            code: "UNIMPLEMENTED",
            message: "runtime execution stub".into(),
            details: Map::new(),
            stdout: String::new(),
        })
    }
}
