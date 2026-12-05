use std::io;
use std::time::{Duration, SystemTime};

use rusqlite::Connection;

use crate::goal_state::goal_for_transition;
use crate::internal::{record_store, requests, storage_error, time, work_store};
use crate::planner::{
    invalid_stored_kind, link, mutate, mutate_with_clock, normalized_strings, pinned_links,
    require_kind, required, revise,
};
use crate::{
    AttemptOutcome, BasisRef, Claim, ClaimNextTask, ClaimResult, ClaimSummary, CompleteResult,
    CompleteTask, EditResult, FinishGoal, Goal, GoalDecision, GoalResolution, GoalState,
    PeekNextTask, ReadItem, Record, RecordKind, RecordLink, Task, TaskAttempt, TaskExecution,
    TaskState, VaultError, VaultSession,
};

pub(super) fn peek_next_task(
    session: &VaultSession<'_>,
    args: PeekNextTask,
    clock: &dyn Fn() -> SystemTime,
) -> Result<Option<Task>, VaultError> {
    let capabilities = args.capabilities.unwrap_or_default();
    validate_capabilities(&capabilities)?;
    let database = session.vault.database()?;
    let now = time::utc_timestamp(&database, clock())?;
    Ok(work_store::next_task(&database, &capabilities, &now)?.map(|(task, _)| task))
}

pub(super) fn claim_next_task(
    session: &VaultSession<'_>,
    mut args: ClaimNextTask,
    clock: &dyn Fn() -> SystemTime,
) -> Result<Option<ClaimResult>, VaultError> {
    args.capabilities.get_or_insert_with(Vec::new);
    mutate_with_clock(
        session,
        "claim_next_task",
        &args.request_id,
        &args,
        clock,
        |write| {
            let capabilities = args.capabilities.as_deref().unwrap_or_default();
            validate_capabilities(capabilities)?;
            if !(1..=3600).contains(&args.lease_seconds) {
                return Err(VaultError::ValidationError {
                    field: "lease_seconds",
                });
            }

            let Some((mut task, goal_content_revision)) =
                work_store::next_task(write.database, capabilities, write.timestamp)?
            else {
                return Ok(None);
            };
            if task.state == TaskState::Claimed {
                let Some(live) = work_store::live_attempt(write.database, &task.id)? else {
                    return Err(storage_error(io::Error::other(
                        "claimed task has no live attempt",
                    )));
                };
                let mut expired = live.attempt;
                expired.finished_at = Some(write.timestamp.into());
                expired.outcome = Some(AttemptOutcome::Expired);
                work_store::close_attempt(write.database, &expired)?;
            }
            let previous_attempts = work_store::attempts(write.database, &task.id)?;
            let expires = write
                .now
                .checked_add(Duration::from_secs(args.lease_seconds))
                .ok_or_else(|| {
                    storage_error(io::Error::other("claim deadline outside host clock range"))
                })?;
            let claim = Claim {
                attempt_id: record_store::new_id(write.database, "att")?,
                attempt: previous_attempts
                    .last()
                    .map_or(1, |previous| previous.attempt + 1),
                token: record_store::new_id(write.database, "lease")?,
                expires_at: time::utc_timestamp(write.database, expires)?,
            };
            let attempt = TaskAttempt {
                id: claim.attempt_id.clone(),
                task_id: task.id.clone(),
                attempt: claim.attempt,
                actor: write.actor.into(),
                started_at: write.timestamp.into(),
                expires_at: claim.expires_at.clone(),
                finished_at: None,
                outcome: None,
                result: None,
                external_refs: Vec::new(),
                links: Vec::new(),
            };
            let execution = TaskExecution {
                claim_summary: Some(ClaimSummary {
                    attempt_id: attempt.id.clone(),
                    owner: attempt.actor.clone(),
                    expires_at: attempt.expires_at.clone(),
                }),
                result: None,
            };
            work_store::insert_attempt(
                write.database,
                &work_store::LiveAttempt {
                    attempt,
                    token_hash: requests::sha256(claim.token.as_bytes()),
                    goal_content_revision,
                },
            )?;
            task.state = TaskState::Claimed;
            revise(write, &mut task, false)?;
            work_store::save_details(write.database, &task.id, task.revision, &execution)?;
            Ok(Some(ClaimResult {
                task,
                claim,
                previous_attempts,
            }))
        },
    )
}

pub(super) fn complete_task(
    session: &VaultSession<'_>,
    mut args: CompleteTask,
    clock: &dyn Fn() -> SystemTime,
) -> Result<CompleteResult, VaultError> {
    args.observation_ids.get_or_insert_with(Vec::new);
    args.assessment_refs.get_or_insert_with(Vec::new);
    args.external_refs.get_or_insert_with(Vec::new);
    mutate_with_clock(
        session,
        "complete_task",
        &args.request_id,
        &args,
        clock,
        |write| {
            let Record::Task(mut task) =
                require_kind(write.database, &args.task_id, RecordKind::Task, "task_id")?
            else {
                return Err(invalid_stored_kind());
            };
            let replaced = || VaultError::ClaimReplaced {
                task_id: task.id.clone(),
            };
            if task.state != TaskState::Claimed {
                return Err(replaced());
            }
            let live = work_store::live_attempt(write.database, &task.id)?.ok_or_else(replaced)?;
            let mut attempt = live.attempt;
            if attempt.actor != write.actor
                || live.token_hash != requests::sha256(args.claim_token.as_bytes())
            {
                return Err(replaced());
            }
            if attempt.expires_at.as_str() <= write.timestamp {
                return Err(VaultError::LeaseExpired { task_id: task.id });
            }

            let Record::Goal(goal) = require_kind(
                write.database,
                &task.payload.goal_id,
                RecordKind::Goal,
                "goal_id",
            )?
            else {
                return Err(invalid_stored_kind());
            };
            if matches!(goal.state, GoalState::Achieved | GoalState::Abandoned) {
                return Err(VaultError::ValidationError { field: "goal_id" });
            }

            attempt.links = evidence_links(
                write.database,
                args.observation_ids.as_deref().unwrap_or_default(),
                args.assessment_refs.as_deref().unwrap_or_default(),
            )?;
            task.links.extend(attempt.links.iter().cloned());
            attempt.finished_at = Some(write.timestamp.into());
            attempt.outcome = Some(AttemptOutcome::Succeeded);
            attempt.result = Some(args.result.clone());
            attempt.external_refs = args.external_refs.clone().unwrap_or_default();
            work_store::close_attempt(write.database, &attempt)?;

            task.state = TaskState::Done;
            revise(write, &mut task, true)?;
            work_store::save_details(
                write.database,
                &task.id,
                task.revision,
                &TaskExecution {
                    claim_summary: None,
                    result: attempt.result,
                },
            )?;
            Ok(CompleteResult {
                task,
                attempt_id: attempt.id,
                goal_paused: goal.state == GoalState::Paused,
                needs_goal_reassessment: goal.content_revision != live.goal_content_revision,
            })
        },
    )
}

pub(super) fn finish_goal(
    session: &VaultSession<'_>,
    mut args: FinishGoal,
) -> Result<EditResult<Goal>, VaultError> {
    args.assessment_refs.get_or_insert_with(Vec::new);
    args.external_refs.get_or_insert_with(Vec::new);
    mutate(session, "finish_goal", &args.request_id, &args, |write| {
        let mut item = goal_for_transition(write.database, &args.goal_id, args.expected_revision)?;
        required("evaluation", &args.evaluation)?;
        if work_store::has_open_tasks(write.database, &item.id)? {
            return Err(VaultError::GoalHasOpenTasks { goal_id: item.id });
        }
        for evidence in evidence_links(
            write.database,
            &args.observation_ids,
            args.assessment_refs.as_deref().unwrap_or_default(),
        )? {
            if !item.links.contains(&evidence) {
                item.links.push(evidence);
            }
        }
        item.state = match args.state {
            GoalDecision::Achieved => GoalState::Achieved,
            GoalDecision::Abandoned => GoalState::Abandoned,
        };
        revise(write, &mut item, true)?;
        work_store::save_details(
            write.database,
            &item.id,
            item.revision,
            &GoalResolution {
                evaluation: args.evaluation.clone(),
                external_refs: args.external_refs.clone().unwrap_or_default(),
            },
        )?;
        Ok(EditResult { item })
    })
}

pub(super) fn list_task_attempts(
    session: &VaultSession<'_>,
    task_id: &str,
) -> Result<Vec<TaskAttempt>, VaultError> {
    let database = session.vault.database()?;
    require_kind(&database, task_id, RecordKind::Task, "task_id")?;
    work_store::attempts(&database, task_id)
}

pub(super) fn read_task_execution(
    session: &VaultSession<'_>,
    args: ReadItem,
) -> Result<TaskExecution, VaultError> {
    required("item_id", &args.item_id)?;
    let database = session.vault.database()?;
    let Record::Task(task) = record_store::read(&database, &args.item_id, args.revision)? else {
        return Err(VaultError::ValidationError { field: "item_id" });
    };
    Ok(work_store::read_details(&database, &task.id, task.revision)?.unwrap_or_default())
}

pub(super) fn read_goal_resolution(
    session: &VaultSession<'_>,
    args: ReadItem,
) -> Result<Option<GoalResolution>, VaultError> {
    required("item_id", &args.item_id)?;
    let database = session.vault.database()?;
    let Record::Goal(goal) = record_store::read(&database, &args.item_id, args.revision)? else {
        return Err(VaultError::ValidationError { field: "item_id" });
    };
    if matches!(goal.state, GoalState::Active | GoalState::Paused) {
        return Ok(None);
    }
    work_store::read_details(&database, &goal.id, goal.revision)
}

fn validate_capabilities(capabilities: &[String]) -> Result<(), VaultError> {
    capabilities
        .iter()
        .try_for_each(|capability| required("capabilities", capability))
}

fn evidence_links(
    database: &Connection,
    observations: &[String],
    assessments: &[BasisRef],
) -> Result<Vec<RecordLink>, VaultError> {
    let mut links = Vec::new();
    for id in normalized_strings("observation_ids", observations.to_vec())? {
        let Record::Observation(item) =
            require_kind(database, &id, RecordKind::Observation, "observation_ids")?
        else {
            return Err(invalid_stored_kind());
        };
        links.push(link("evidenced_by", &id, item.revision));
    }
    links.extend(pinned_links(
        database,
        assessments,
        "informed_by",
        Some(RecordKind::Assessment),
        "assessment_refs",
    )?);
    Ok(links)
}
