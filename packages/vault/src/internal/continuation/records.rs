use rusqlite::Connection;

use crate::internal::{record_store as store, requests::Write, time};
use crate::planner::{
    current_for_edit, cursor_prefix, cursor_value, link, metadata, mutate, required, revise,
    summary_page, validate_limit,
};
use crate::*;

pub(crate) fn list_revisions(
    session: &VaultSession<'_>,
    args: ListRevisions,
) -> Result<ItemPage, VaultError> {
    required("item_id", &args.item_id)?;
    validate_limit(args.limit)?;
    let prefix = format!("{}{}:", cursor_prefix(session, "revisions"), args.item_id);
    let before = cursor_value(args.cursor.as_deref(), &prefix, "cursor")?
        .map(|value| {
            value
                .parse::<i64>()
                .ok()
                .filter(|revision| *revision > 0 && revision.to_string() == value)
                .ok_or(VaultError::ValidationError { field: "cursor" })
        })
        .transpose()?;
    let items = store::revisions(
        &*session.vault.database()?,
        &args.item_id,
        before,
        args.limit + 1,
    )?;
    Ok(summary_page(items, args.limit, |item| {
        format!("{prefix}{}", item.revision)
    }))
}

pub(crate) fn list_deferred_triggers(
    session: &VaultSession<'_>,
    args: ListDeferredTriggers,
) -> Result<ItemPage, VaultError> {
    validate_limit(args.limit)?;
    let database = session.vault.database()?;
    let due_at = time::utc_timestamp(&database, args.due_at)?;
    let prefix = format!("{}{due_at}:", cursor_prefix(session, "deferred"));
    let after = cursor_value(args.cursor.as_deref(), &prefix, "cursor")?.unwrap_or_default();
    let items = store::deferred_triggers(&database, after, &due_at, args.limit + 1)?;
    Ok(summary_page(items, args.limit, |item| {
        format!("{prefix}{}", item.id)
    }))
}

pub(crate) fn read_state_reason(
    session: &VaultSession<'_>,
    args: ReadItem,
) -> Result<Option<String>, VaultError> {
    required("item_id", &args.item_id)?;
    let database = session.vault.database()?;
    let item = store::read(&database, &args.item_id, args.revision)?;
    let (id, _, revision) = metadata(&item);
    store::state_reason(&database, id, revision)
}

pub(crate) fn set_observation_state(
    session: &VaultSession<'_>,
    args: SetObservationState,
) -> Result<EditResult<Observation>, VaultError> {
    mutate(
        session,
        "set_observation_state",
        &args.request_id,
        &args,
        |write| apply_set_observation_state(write, &args),
    )
}

pub(super) fn apply_set_observation_state(
    write: &Write<'_, '_>,
    args: &SetObservationState,
) -> Result<EditResult<Observation>, VaultError> {
    let Record::Observation(mut item) =
        current_for_edit(write.database, &args.item_id, args.expected_revision)?
    else {
        return Err(VaultError::ValidationError { field: "item_id" });
    };
    if item.state != args.state {
        item.state = args.state;
        observation::revise_metadata(write, &mut item)?;
    }
    Ok(EditResult { item })
}

pub(crate) fn set_assessment_state(
    session: &VaultSession<'_>,
    args: SetAssessmentState,
) -> Result<AssessmentStateResult, VaultError> {
    mutate(
        session,
        "set_assessment_state",
        &args.request_id,
        &args,
        |write| apply_set_assessment_state(write, &args),
    )
}

pub(super) fn apply_set_assessment_state(
    write: &Write<'_, '_>,
    args: &SetAssessmentState,
) -> Result<AssessmentStateResult, VaultError> {
    let mut item = active_assessment(
        write.database,
        &args.assessment_id,
        args.expected_revision,
        "assessment_id",
    )?;
    required("reason", &args.reason)?;
    let mut replacement = match args.state {
        AssessmentDecision::Retracted => {
            if args.replacement_id.is_some() {
                return Err(VaultError::ValidationError {
                    field: "replacement_id",
                });
            }
            if args.expected_replacement_revision.is_some() {
                return Err(VaultError::ValidationError {
                    field: "expected_replacement_revision",
                });
            }
            item.state = AssessmentState::Retracted;
            None
        }
        AssessmentDecision::Superseded => {
            let replacement_id = args
                .replacement_id
                .as_deref()
                .filter(|id| !id.trim().is_empty() && *id != item.id)
                .ok_or(VaultError::ValidationError {
                    field: "replacement_id",
                })?;
            let revision = args
                .expected_replacement_revision
                .filter(|revision| *revision > 0)
                .ok_or(VaultError::ValidationError {
                    field: "expected_replacement_revision",
                })?;
            let successor =
                active_assessment(write.database, replacement_id, revision, "replacement_id")?;
            item.state = AssessmentState::Superseded;
            Some(successor)
        }
    };
    revise(write, &mut item, false)?;
    store::save_state_reason(write.database, &item.id, item.revision, &args.reason)?;
    if let Some(successor) = &mut replacement {
        successor
            .links
            .push(link("supersedes", &item.id, item.revision));
        revise(write, successor, false)?;
    }
    Ok(AssessmentStateResult { item, replacement })
}

fn active_assessment(
    database: &Connection,
    id: &str,
    revision: u64,
    field: &'static str,
) -> Result<Assessment, VaultError> {
    required(field, id)?;
    match current_for_edit(database, id, revision)? {
        Record::Assessment(item) if item.state == AssessmentState::Active => Ok(item),
        _ => Err(VaultError::ValidationError { field }),
    }
}

pub(crate) fn link_items(
    session: &VaultSession<'_>,
    args: LinkItems,
) -> Result<EditResult<Record>, VaultError> {
    mutate(session, "link_items", &args.request_id, &args, |write| {
        apply_link_items(write, &args)
    })
}

pub(super) fn apply_link_items(
    write: &Write<'_, '_>,
    args: &LinkItems,
) -> Result<EditResult<Record>, VaultError> {
    let mut item = current_for_edit(write.database, &args.source_id, args.expected_revision)?;
    let (_, source_kind, _) = metadata(&item);
    let relation = args.relation.as_str();
    let target_kind = match relation {
        "based_on" if source_kind == RecordKind::Assessment => None,
        "informed_by" => Some(RecordKind::Assessment),
        "motivated_by" if source_kind == RecordKind::Goal => Some(RecordKind::Concern),
        "triggered_by" if source_kind == RecordKind::Goal => Some(RecordKind::Trigger),
        "evidenced_by" if matches!(source_kind, RecordKind::Goal | RecordKind::Task) => {
            Some(RecordKind::Observation)
        }
        "related_to" => None,
        _ => return Err(VaultError::ValidationError { field: "relation" }),
    };
    if args.target_revision == Some(0)
        || (matches!(relation, "based_on" | "informed_by") && args.target_revision.is_none())
    {
        return Err(VaultError::ValidationError {
            field: "target_revision",
        });
    }
    required("target_id", &args.target_id)?;
    let target = store::read(write.database, &args.target_id, args.target_revision)?;
    let (target_id, actual_kind, target_revision) = metadata(&target);
    if target_kind.is_some_and(|kind| actual_kind != kind) {
        return Err(VaultError::ValidationError { field: "target_id" });
    }
    let relationship = link(relation, target_id, target_revision);
    match &mut item {
        Record::Assessment(item) if item.state == AssessmentState::Active => {
            add_link(write, item, relationship)?;
        }
        Record::Goal(item) if matches!(item.state, GoalState::Active | GoalState::Paused) => {
            add_link(write, item, relationship)?;
        }
        Record::Task(item) if matches!(item.state, TaskState::Ready | TaskState::Blocked) => {
            add_link(write, item, relationship)?;
        }
        Record::Trigger(item) => add_link(write, item, relationship)?,
        Record::Observation(item) => {
            if !item.links.contains(&relationship) {
                item.links.push(relationship);
                observation::revise_metadata(write, item)?;
            }
        }
        _ => return Err(VaultError::ValidationError { field: "source_id" }),
    }
    Ok(EditResult { item })
}

fn add_link<S: serde::Serialize, P: serde::Serialize>(
    write: &Write<'_, '_>,
    item: &mut PlannerRecord<S, P>,
    relationship: RecordLink,
) -> Result<(), VaultError> {
    if !item.links.contains(&relationship) {
        let authored = relationship.relation == "based_on";
        item.links.push(relationship);
        revise(write, item, authored)?;
    }
    Ok(())
}
