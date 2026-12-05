use std::collections::HashSet;

use serde_json::{Map, Value, json};
use vault::{
    ItemState, ListItems, PolicyState, ReadItem, Record, RecordKind, RecordLink, VaultError,
    VaultSession,
};

use crate::ViewError;

pub(super) fn get_task_context(
    session: &VaultSession<'_>,
    task_id: &str,
    max_bytes: usize,
) -> Result<Value, ViewError> {
    let Record::Task(task) = read_record(session, task_id, None)? else {
        return Err(wrong_kind());
    };
    let Record::Goal(goal) = read_record(session, &task.payload.goal_id, None)? else {
        return Err(wrong_kind());
    };

    let mut concerns = Vec::new();
    for link in goal
        .links
        .iter()
        .filter(|link| link.relation == "motivated_by")
    {
        let Record::Policy(concern) = read_record(session, &link.target_id, None)? else {
            return Err(wrong_kind());
        };
        if concern.state == PolicyState::Active {
            concerns.push(concern);
        }
    }
    let guardrails = list_records(
        session,
        ListItems {
            kind: Some(RecordKind::Guardrail),
            state: Some(ItemState::Active),
            ..ListItems::default()
        },
    )?;
    let attempts = session.list_task_attempts(task_id)?;
    let links = goal
        .links
        .iter()
        .chain(&task.links)
        .chain(attempts.iter().flat_map(|attempt| &attempt.links));
    let evidence = linked_records(session, links.clone(), "evidenced_by")?;
    let assessments = linked_records(session, links, "informed_by")?;

    fit_brief(
        json!({
            "task": task,
            "goal": goal,
            "concerns": concerns,
            "guardrails": guardrails,
            "evidence": evidence,
            "assessments": assessments,
            "attempts": attempts,
        }),
        task_id,
        max_bytes,
    )
}

pub(super) fn get_goal_context(
    session: &VaultSession<'_>,
    goal_id: &str,
    max_bytes: usize,
) -> Result<Value, ViewError> {
    let Record::Goal(goal) = read_record(session, goal_id, None)? else {
        return Err(wrong_kind());
    };
    let resolution = session.read_goal_resolution(ReadItem {
        item_id: goal.id.clone(),
        revision: Some(goal.revision),
    })?;
    let assessments = linked_records(session, &goal.links, "informed_by")?;
    let tasks = list_records(
        session,
        ListItems {
            kind: Some(RecordKind::Task),
            goal_id: Some(goal.id.clone()),
            ..ListItems::default()
        },
    )?;

    let mut progress = Vec::with_capacity(tasks.len());
    for record in tasks {
        let Record::Task(task) = record else {
            return Err(wrong_kind());
        };
        let execution = session.read_task_execution(ReadItem {
            item_id: task.id.clone(),
            revision: Some(task.revision),
        })?;
        let evidence = linked_records(session, &task.links, "evidenced_by")?;
        let assessments = linked_records(session, &task.links, "informed_by")?;
        progress.push(json!({
            "task": task,
            "result": execution.result,
            "evidence": evidence,
            "assessments": assessments,
        }));
    }

    fit_brief(
        json!({
            "goal": goal,
            "resolution": resolution,
            "assessments": assessments,
            "tasks": progress,
        }),
        goal_id,
        max_bytes,
    )
}

pub(super) fn get_assessment_context(
    session: &VaultSession<'_>,
    assessment_id: &str,
    max_bytes: usize,
) -> Result<Value, ViewError> {
    let Record::Assessment(assessment) = read_record(session, assessment_id, None)? else {
        return Err(wrong_kind());
    };
    let mut basis = Vec::new();
    for link in assessment
        .links
        .iter()
        .filter(|link| link.relation == "based_on")
    {
        let pinned = read_record(session, &link.target_id, Some(link.target_revision))?;
        let current = json!(read_record(session, &link.target_id, None)?);
        let mut entry = json!({ "link": link, "record": pinned });
        let mut review = Map::new();
        for field in ["content_revision", "state"] {
            if entry["record"][field] != current[field] {
                review.insert(field.into(), current[field].clone());
            }
        }
        if !review.is_empty() {
            entry["review"] = Value::Object(review);
        }
        basis.push(entry);
    }

    fit_brief(
        json!({ "assessment": assessment, "basis": basis }),
        assessment_id,
        max_bytes,
    )
}

fn wrong_kind() -> ViewError {
    VaultError::ValidationError { field: "item_id" }.into()
}

fn read_record(
    session: &VaultSession<'_>,
    item_id: &str,
    revision: Option<u64>,
) -> Result<Record, ViewError> {
    Ok(session.read_record(ReadItem {
        item_id: item_id.into(),
        revision,
    })?)
}

fn list_records(
    session: &VaultSession<'_>,
    mut query: ListItems,
) -> Result<Vec<Record>, ViewError> {
    let mut records = Vec::new();
    loop {
        let page = session.list_items(query.clone())?;
        for item in page.items {
            records.push(read_record(session, &item.id, Some(item.revision))?);
        }
        if page.next_cursor.is_none() {
            return Ok(records);
        }
        query.cursor = page.next_cursor;
    }
}

fn linked_records<'a>(
    session: &VaultSession<'_>,
    links: impl IntoIterator<Item = &'a RecordLink>,
    relation: &str,
) -> Result<Vec<Record>, ViewError> {
    let mut seen = HashSet::new();
    let mut records = Vec::new();
    for link in links {
        if link.relation == relation && seen.insert((link.target_id.as_str(), link.target_revision))
        {
            records.push(read_record(
                session,
                &link.target_id,
                Some(link.target_revision),
            )?);
        }
    }
    Ok(records)
}

fn fit_brief(mut brief: Value, item_id: &str, max_bytes: usize) -> Result<Value, ViewError> {
    if brief.to_string().len() <= max_bytes {
        return Ok(brief);
    }

    if let Some(tasks) = brief.get_mut("tasks").and_then(Value::as_array_mut) {
        for task in tasks {
            omit_evidence_bodies(task);
        }
    } else {
        omit_evidence_bodies(&mut brief);
    }

    let minimum_required_bytes = brief.to_string().len();
    if minimum_required_bytes > max_bytes {
        return Err(ViewError::BudgetExceeded {
            item_id: item_id.into(),
            max_bytes,
            minimum_required_bytes,
        });
    }
    Ok(brief)
}

fn omit_evidence_bodies(section: &mut Value) {
    if let Some(evidence) = section.get_mut("evidence").and_then(Value::as_array_mut) {
        for observation in evidence.iter_mut().filter_map(Value::as_object_mut) {
            observation.remove("body");
        }
    }
}
