use serde_json::Value;
use vault::VaultSession;

use crate::ViewError;

pub(super) fn get_task_context(
    _session: &VaultSession<'_>,
    _task_id: &str,
    _max_bytes: usize,
) -> Result<Value, ViewError> {
    todo!("assemble the task brief from retained vault reads")
}

pub(super) fn get_goal_context(
    _session: &VaultSession<'_>,
    _goal_id: &str,
    _max_bytes: usize,
) -> Result<Value, ViewError> {
    todo!("assemble the goal brief from retained vault reads")
}

pub(super) fn get_assessment_context(
    _session: &VaultSession<'_>,
    _assessment_id: &str,
    _max_bytes: usize,
) -> Result<Value, ViewError> {
    todo!("assemble the Assessment brief from retained vault reads")
}
