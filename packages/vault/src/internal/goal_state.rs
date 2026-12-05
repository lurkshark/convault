use crate::{EditResult, Goal, SetGoalState, VaultError, VaultSession};

pub(super) fn set_goal_state(
    _session: &VaultSession<'_>,
    _args: SetGoalState,
) -> Result<EditResult<Goal>, VaultError> {
    Err(crate::internal::storage_error(std::io::Error::other(
        "goal pause and resume are not implemented",
    )))
}
