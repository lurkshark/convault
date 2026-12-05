use rusqlite::Connection;

use crate::internal::{record_store, requests::Write};
use crate::planner::{current_for_edit, mutate, required, revise};
use crate::{
    EditResult, Goal, GoalState, OpenGoalState, Record, SetGoalState, VaultError, VaultSession,
};

pub(super) fn set_goal_state(
    session: &VaultSession<'_>,
    args: SetGoalState,
) -> Result<EditResult<Goal>, VaultError> {
    mutate(
        session,
        "set_goal_state",
        &args.request_id,
        &args,
        |write| apply_set_goal_state(write, &args),
    )
}

pub(crate) fn apply_set_goal_state(
    write: &Write<'_, '_>,
    args: &SetGoalState,
) -> Result<EditResult<Goal>, VaultError> {
    let mut item = goal_for_transition(write.database, &args.goal_id, args.expected_revision)?;
    required("reason", &args.reason)?;
    item.state = match args.state {
        OpenGoalState::Active => GoalState::Active,
        OpenGoalState::Paused => GoalState::Paused,
    };
    revise(write, &mut item, false)?;
    record_store::save_state_reason(write.database, &item.id, item.revision, &args.reason)?;
    Ok(EditResult { item })
}

pub(super) fn goal_for_transition(
    database: &Connection,
    goal_id: &str,
    expected_revision: u64,
) -> Result<Goal, VaultError> {
    required("goal_id", goal_id)?;
    match current_for_edit(database, goal_id, expected_revision)? {
        Record::Goal(item) if matches!(item.state, GoalState::Active | GoalState::Paused) => {
            Ok(item)
        }
        Record::Goal(_) => Err(VaultError::ValidationError { field: "state" }),
        _ => Err(VaultError::ValidationError { field: "goal_id" }),
    }
}
