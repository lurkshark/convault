use super::internal::storage_error;
use crate::{
    ClaimNextTask, ClaimResult, CompleteResult, CompleteTask, EditResult, FinishGoal, Goal,
    PeekNextTask, Task, TaskAttempt, VaultError, VaultSession,
};

pub(super) fn peek_next_task(
    _session: &VaultSession<'_>,
    _args: PeekNextTask,
    _clock: &dyn Fn() -> std::time::SystemTime,
) -> Result<Option<Task>, VaultError> {
    Err(unimplemented())
}

pub(super) fn claim_next_task(
    _session: &VaultSession<'_>,
    _args: ClaimNextTask,
    _clock: &dyn Fn() -> std::time::SystemTime,
) -> Result<Option<ClaimResult>, VaultError> {
    Err(unimplemented())
}

pub(super) fn complete_task(
    _session: &VaultSession<'_>,
    _args: CompleteTask,
    _clock: &dyn Fn() -> std::time::SystemTime,
) -> Result<CompleteResult, VaultError> {
    Err(unimplemented())
}

pub(super) fn finish_goal(
    _session: &VaultSession<'_>,
    _args: FinishGoal,
) -> Result<EditResult<Goal>, VaultError> {
    Err(unimplemented())
}

pub(super) fn list_task_attempts(
    _session: &VaultSession<'_>,
    _task_id: &str,
) -> Result<Vec<TaskAttempt>, VaultError> {
    Err(unimplemented())
}

pub(super) fn read_task_execution(
    _session: &VaultSession<'_>,
    _args: crate::ReadItem,
) -> Result<crate::TaskExecution, VaultError> {
    Err(unimplemented())
}

pub(super) fn read_goal_resolution(
    _session: &VaultSession<'_>,
    _args: crate::ReadItem,
) -> Result<Option<crate::GoalResolution>, VaultError> {
    Err(unimplemented())
}

fn unimplemented() -> VaultError {
    storage_error(std::io::Error::other(
        "worker operations are not implemented",
    ))
}
