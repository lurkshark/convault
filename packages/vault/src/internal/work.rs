use std::io;
use std::time::{Duration, SystemTime};

use rusqlite::Connection;

use crate::goal_state::goal_for_transition;
use crate::internal::{
    record_store,
    requests::{self, Write},
    storage_error, time, work_store,
};
use crate::planner::{
    current_for_edit, invalid_stored_kind, link, mutate, mutate_with_clock, normalized_strings,
    pinned_links, require_kind, required, revise, validate_date,
};
use crate::{
    AttemptEvidenceResult, AttemptOutcome, BasisRef, Claim, ClaimNextTask, ClaimResult,
    ClaimSummary, CompleteResult, CompleteTask, EditResult, FinishGoal, Goal, GoalDecision,
    GoalResolution, GoalState, OpenTaskState, PeekNextTask, ReadItem, Record, RecordKind,
    RecordLink, ReleaseClaim, ReleasedTaskState, RenewClaim, ReportAttemptEvidence, SetTaskState,
    Task, TaskAttempt, TaskExecution, TaskState, VaultError, VaultSession, observation,
};

pub(super) fn peek_next_task(
    session: &VaultSession<'_>,
    args: PeekNextTask,
    clock: &dyn Fn() -> SystemTime,
) -> Result<Option<Task>, VaultError> {
    let capabilities = args.capabilities.unwrap_or_default();
    validate_capabilities(&capabilities)?;
    session.with_read(|database| {
        let now = time::utc_timestamp(database, clock())?;
        Ok(work_store::next_task(database, &capabilities, &now)?.map(|(task, _)| task))
    })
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
            let expires_at = lease_deadline(write, args.lease_seconds)?;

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
                close_attempt(write, live.attempt, AttemptOutcome::Expired)?;
            }
            let previous_attempts = work_store::attempts(write.database, &task.id)?;
            let claim = Claim {
                attempt_id: record_store::new_id(write.database, "att")?,
                attempt: previous_attempts
                    .last()
                    .map_or(1, |previous| previous.attempt + 1),
                token: record_store::new_id(write.database, "lease")?,
                expires_at,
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
                claim_summary: Some(claim_summary(&attempt)),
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
        |write| apply_complete_task(write, &args),
    )
}

pub(crate) fn apply_complete_task(
    write: &Write<'_, '_>,
    args: &CompleteTask,
) -> Result<CompleteResult, VaultError> {
    let (mut task, live) = owned_claim(write, &args.task_id, &args.claim_token)?;
    let mut attempt = live.attempt;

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

    for evidence in evidence_links(
        write.database,
        args.observation_ids.as_deref().unwrap_or_default(),
        args.assessment_refs.as_deref().unwrap_or_default(),
    )? {
        if !attempt.links.contains(&evidence) {
            attempt.links.push(evidence);
        }
    }
    for evidence in &attempt.links {
        if evidence.relation != "late_evidence" && !task.links.contains(evidence) {
            task.links.push(evidence.clone());
        }
    }
    let attempt_id = attempt.id.clone();
    attempt.result = Some(args.result.clone());
    attempt.external_refs = args.external_refs.clone().unwrap_or_default();
    close_attempt(write, attempt, AttemptOutcome::Succeeded)?;

    task.state = TaskState::Done;
    revise(write, &mut task, true)?;
    work_store::save_details(
        write.database,
        &task.id,
        task.revision,
        &TaskExecution {
            claim_summary: None,
            result: Some(args.result.clone()),
        },
    )?;
    Ok(CompleteResult {
        task,
        attempt_id,
        goal_paused: goal.state == GoalState::Paused,
        needs_goal_reassessment: goal.content_revision != live.goal_content_revision,
    })
}

pub(super) fn finish_goal(
    session: &VaultSession<'_>,
    mut args: FinishGoal,
) -> Result<EditResult<Goal>, VaultError> {
    args.assessment_refs.get_or_insert_with(Vec::new);
    args.external_refs.get_or_insert_with(Vec::new);
    mutate(session, "finish_goal", &args.request_id, &args, |write| {
        apply_finish_goal(write, &args)
    })
}

pub(crate) fn apply_finish_goal(
    write: &Write<'_, '_>,
    args: &FinishGoal,
) -> Result<EditResult<Goal>, VaultError> {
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
}

pub(super) fn list_task_attempts(
    session: &VaultSession<'_>,
    task_id: &str,
) -> Result<Vec<TaskAttempt>, VaultError> {
    session.with_read(|database| {
        require_kind(database, task_id, RecordKind::Task, "task_id")?;
        work_store::attempts(database, task_id)
    })
}

pub(super) fn read_task_execution(
    session: &VaultSession<'_>,
    args: ReadItem,
) -> Result<TaskExecution, VaultError> {
    required("item_id", &args.item_id)?;
    session.with_read(|database| {
        let Record::Task(task) = record_store::read(database, &args.item_id, args.revision)? else {
            return Err(VaultError::ValidationError { field: "item_id" });
        };
        Ok(work_store::read_details(database, &task.id, task.revision)?.unwrap_or_default())
    })
}

pub(super) fn read_goal_resolution(
    session: &VaultSession<'_>,
    args: ReadItem,
) -> Result<Option<GoalResolution>, VaultError> {
    required("item_id", &args.item_id)?;
    session.with_read(|database| {
        let Record::Goal(goal) = record_store::read(database, &args.item_id, args.revision)? else {
            return Err(VaultError::ValidationError { field: "item_id" });
        };
        if matches!(goal.state, GoalState::Active | GoalState::Paused) {
            return Ok(None);
        }
        work_store::read_details(database, &goal.id, goal.revision)
    })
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

pub(crate) fn read_live_claim(
    session: &VaultSession<'_>,
    task_id: &str,
    clock: &dyn Fn() -> SystemTime,
) -> Result<Option<ClaimSummary>, VaultError> {
    session.with_read(|database| {
        require_kind(database, task_id, RecordKind::Task, "task_id")?;
        let now = time::utc_timestamp(database, clock())?;
        Ok(work_store::live_attempt(database, task_id)?
            .filter(|live| !lease_expired(&live.attempt, &now))
            .map(|live| claim_summary(&live.attempt)))
    })
}

pub(crate) fn renew_claim(
    session: &VaultSession<'_>,
    args: RenewClaim,
    clock: &dyn Fn() -> SystemTime,
) -> Result<ClaimSummary, VaultError> {
    mutate_with_clock(
        session,
        "renew_claim",
        &args.request_id,
        &args,
        clock,
        |write| {
            let (_, live) = owned_claim(write, &args.task_id, &args.claim_token)?;
            let mut attempt = live.attempt;
            attempt.expires_at = lease_deadline(write, args.lease_seconds)?;
            work_store::save_attempt(write.database, &attempt)?;
            Ok(claim_summary(&attempt))
        },
    )
}

pub(crate) fn release_claim(
    session: &VaultSession<'_>,
    args: ReleaseClaim,
    clock: &dyn Fn() -> SystemTime,
) -> Result<EditResult<Task>, VaultError> {
    mutate_with_clock(
        session,
        "release_claim",
        &args.request_id,
        &args,
        clock,
        |write| {
            let (mut task, live) = owned_claim(write, &args.task_id, &args.claim_token)?;
            required("reason", &args.reason)?;
            validate_date("not_before", args.not_before.as_deref())?;
            task.payload.not_before.clone_from(&args.not_before);
            task.state = match args.next_state {
                ReleasedTaskState::Ready => TaskState::Ready,
                ReleasedTaskState::Blocked => TaskState::Blocked,
            };
            close_attempt(write, live.attempt, AttemptOutcome::Released)?;
            save_task_transition(write, task, &args.reason)
        },
    )
}

pub(crate) fn report_attempt_evidence(
    session: &VaultSession<'_>,
    args: ReportAttemptEvidence,
    clock: &dyn Fn() -> SystemTime,
) -> Result<AttemptEvidenceResult, VaultError> {
    mutate_with_clock(
        session,
        "report_attempt_evidence",
        &args.request_id,
        &args,
        clock,
        |write| {
            require_kind(write.database, &args.task_id, RecordKind::Task, "task_id")?;
            let mut attempt =
                work_store::find_attempt(write.database, &args.task_id, &args.attempt_id)?
                    .filter(|attempt| attempt.actor == write.actor)
                    .ok_or_else(|| claim_replaced(&args.task_id))?;
            let late = attempt.outcome.is_some() || lease_expired(&attempt, write.timestamp);
            let capture = observation::decode_capture(args.observation.clone(), "observation")?;
            let observation = observation::apply_capture(write, capture)?.item;
            let evidence = link(
                if late {
                    "late_evidence"
                } else {
                    "evidenced_by"
                },
                &observation.id,
                observation.revision,
            );
            if !attempt.links.contains(&evidence) {
                attempt.links.push(evidence);
                work_store::save_attempt(write.database, &attempt)?;
            }
            Ok(AttemptEvidenceResult {
                observation,
                attempt,
                late,
            })
        },
    )
}

pub(crate) fn set_task_state(
    session: &VaultSession<'_>,
    args: SetTaskState,
) -> Result<EditResult<Task>, VaultError> {
    mutate(
        session,
        "set_task_state",
        &args.request_id,
        &args,
        |write| apply_set_task_state(write, &args),
    )
}

pub(crate) fn apply_set_task_state(
    write: &Write<'_, '_>,
    args: &SetTaskState,
) -> Result<EditResult<Task>, VaultError> {
    let Record::Task(mut task) =
        current_for_edit(write.database, &args.task_id, args.expected_revision)?
    else {
        return Err(VaultError::ValidationError { field: "task_id" });
    };
    required("reason", &args.reason)?;
    match task.state {
        TaskState::Done | TaskState::Cancelled => {
            return Err(VaultError::ValidationError { field: "state" });
        }
        TaskState::Claimed if !args.revoke_claim => {
            return Err(VaultError::ValidationError {
                field: "revoke_claim",
            });
        }
        TaskState::Claimed => revoke_claim(write, &task.id)?,
        TaskState::Ready | TaskState::Blocked => {}
    }
    task.state = match args.state {
        OpenTaskState::Ready => TaskState::Ready,
        OpenTaskState::Blocked => TaskState::Blocked,
        OpenTaskState::Cancelled => TaskState::Cancelled,
    };
    save_task_transition(write, task, &args.reason)
}

pub(super) fn block_restored_claims(write: &Write<'_, '_>) -> Result<(), VaultError> {
    let claimed = {
        let mut statement = write
            .database
            .prepare(
                "SELECT h.item_id FROM record_heads h
                 JOIN record_versions v USING (item_id, revision)
                 WHERE h.kind = 'task' AND json_extract(v.record_json, '$.state') = 'claimed'
                 ORDER BY h.item_id",
            )
            .map_err(storage_error)?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(storage_error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)?
    };
    for task_id in claimed {
        let Record::Task(mut task) = record_store::read(write.database, &task_id, None)? else {
            return Err(invalid_stored_kind());
        };
        validate_date("updated_at", Some(&task.updated_at))?;
        revoke_claim(write, &task.id)?;
        task.state = TaskState::Blocked;
        save_task_transition(write, task, "Restored work requires reconciliation")?;
    }
    Ok(())
}

fn revoke_claim(write: &Write<'_, '_>, task_id: &str) -> Result<(), VaultError> {
    let live = work_store::live_attempt(write.database, task_id)?
        .ok_or_else(|| claim_replaced(task_id))?;
    close_attempt(write, live.attempt, AttemptOutcome::Revoked)
}

fn owned_claim(
    write: &Write<'_, '_>,
    task_id: &str,
    token: &str,
) -> Result<(Task, work_store::LiveAttempt), VaultError> {
    let Record::Task(task) = require_kind(write.database, task_id, RecordKind::Task, "task_id")?
    else {
        return Err(invalid_stored_kind());
    };
    if task.state != TaskState::Claimed {
        return Err(claim_replaced(task_id));
    }
    let live = work_store::live_attempt(write.database, task_id)?
        .filter(|live| {
            live.attempt.actor == write.actor
                && live.token_hash == requests::sha256(token.as_bytes())
        })
        .ok_or_else(|| claim_replaced(task_id))?;
    if lease_expired(&live.attempt, write.timestamp) {
        return Err(VaultError::LeaseExpired {
            task_id: task_id.into(),
        });
    }
    Ok((task, live))
}

fn claim_replaced(task_id: &str) -> VaultError {
    VaultError::ClaimReplaced {
        task_id: task_id.into(),
    }
}

fn lease_deadline(write: &Write<'_, '_>, lease_seconds: u64) -> Result<String, VaultError> {
    if !(1..=3600).contains(&lease_seconds) {
        return Err(VaultError::ValidationError {
            field: "lease_seconds",
        });
    }
    let expires = write
        .now
        .checked_add(Duration::from_secs(lease_seconds))
        .ok_or_else(|| {
            storage_error(io::Error::other("claim deadline outside host clock range"))
        })?;
    time::utc_timestamp(write.database, expires)
}

fn lease_expired(attempt: &TaskAttempt, now: &str) -> bool {
    !time::compare_utc(&attempt.expires_at, now).is_gt()
}

fn claim_summary(attempt: &TaskAttempt) -> ClaimSummary {
    ClaimSummary {
        attempt_id: attempt.id.clone(),
        owner: attempt.actor.clone(),
        expires_at: attempt.expires_at.clone(),
    }
}

fn close_attempt(
    write: &Write<'_, '_>,
    mut attempt: TaskAttempt,
    outcome: AttemptOutcome,
) -> Result<(), VaultError> {
    attempt.finished_at = Some(write.timestamp.into());
    attempt.outcome = Some(outcome);
    work_store::save_attempt(write.database, &attempt)
}

fn save_task_transition(
    write: &Write<'_, '_>,
    mut task: Task,
    reason: &str,
) -> Result<EditResult<Task>, VaultError> {
    revise(write, &mut task, false)?;
    work_store::save_details(
        write.database,
        &task.id,
        task.revision,
        &TaskExecution::default(),
    )?;
    record_store::save_state_reason(write.database, &task.id, task.revision, reason)?;
    Ok(EditResult { item: task })
}
