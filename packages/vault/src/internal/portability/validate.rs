use std::collections::HashSet;

use serde::Deserialize;
use serde_json::Value;

use crate::internal::{requests::sha256, time::compare_utc};
use crate::planner::{metadata, validate_criteria, validate_date};
use crate::*;

use ImportConflictCode::*;

fn nonblank(value: &str) -> bool {
    !value.trim().is_empty()
}

pub(super) fn revision(value: u64) -> bool {
    value > 0 && value < i64::MAX as u64
}

pub(super) fn identity(value: &SnapshotIdentity) -> bool {
    nonblank(&value.vault_id) && nonblank(&value.change_log_epoch)
}

fn utc(value: &str) -> bool {
    date(Some(value))
}

fn date(value: Option<&str>) -> bool {
    validate_date("timestamp", value).is_ok()
}

fn source_valid(source: &SourceRef) -> bool {
    [
        &source.service,
        &source.namespace,
        &source.object_type,
        &source.object_id,
    ]
    .into_iter()
    .all(|part| nonblank(part))
}

fn normalized(values: &[String]) -> bool {
    values.iter().all(|value| nonblank(value)) && values.windows(2).all(|pair| pair[0] < pair[1])
}

fn provenance_valid(entries: &[VersionProvenance], is_procedure: bool) -> bool {
    let mut seen = HashSet::new();
    entries.iter().all(|entry| {
        identity(&entry.vault)
            && revision(entry.revision)
            && utc(&entry.created_at)
            && utc(&entry.updated_at)
            && if is_procedure {
                entry.content_revision.is_none()
                    && entry.content_updated_by.is_none()
                    && entry.content_updated_at.is_none()
            } else {
                entry
                    .content_revision
                    .is_some_and(|value| revision(value) && value <= entry.revision)
                    && entry.content_updated_by.is_some()
                    && entry.content_updated_at.as_deref().is_some_and(utc)
            }
            && seen.insert((
                &entry.vault.vault_id,
                &entry.vault.change_log_epoch,
                entry.revision,
            ))
    })
}

fn safe_extensions(fields: &serde_json::Map<String, Value>) -> bool {
    let mut pending: Vec<_> = fields
        .iter()
        .map(|(key, value)| (Some(key.as_str()), value, 2))
        .collect();
    while let Some((name, value, depth)) = pending.pop() {
        if name.is_some_and(|name| {
            !nonblank(name)
                || matches!(
                    name,
                    "claim_token"
                        | "token_hash"
                        | "claim_summary"
                        | "live_claim"
                        | "task_attempts"
                        | "request_receipts"
                        | "materialization_events"
                        | "consumer_checkpoints"
                )
        }) {
            return false;
        }
        match value {
            Value::Array(items) if depth < 126 => {
                pending.extend(items.iter().map(|item| (None, item, depth + 1)))
            }
            Value::Object(fields) if depth < 126 => pending.extend(
                fields
                    .iter()
                    .map(|(key, item)| (Some(key.as_str()), item, depth + 1)),
            ),
            Value::Array(_) | Value::Object(_) => return false,
            _ => (),
        }
    }
    true
}

fn valid_depth(value: &Value, parent_depth: usize) -> bool {
    // Rust callers can construct JSON values without using the bounded parser.
    let mut pending = vec![(value, parent_depth + 1)];
    while let Some((value, depth)) = pending.pop() {
        match value {
            Value::Array(items) if depth < 127 => {
                pending.extend(items.iter().map(|item| (item, depth + 1)))
            }
            Value::Object(fields) if depth < 127 => {
                pending.extend(fields.values().map(|value| (value, depth + 1)))
            }
            Value::Array(_) | Value::Object(_) => return false,
            _ => (),
        }
    }
    true
}

pub(super) fn batch_depth(batch: &ImportBatch) -> bool {
    let map = |fields: &serde_json::Map<String, Value>| {
        fields.values().all(|value| valid_depth(value, 2))
    };
    batch.snapshot.records.iter().all(|entry| {
        valid_depth(&entry.record, 0)
            && map(&entry.extensions)
            && entry.task.as_ref().is_none_or(|task| {
                task.result.as_ref().is_none_or(map) && task.external_refs.iter().all(map)
            })
            && entry
                .goal_resolution
                .as_ref()
                .is_none_or(|goal| goal.external_refs.iter().all(map))
    }) && batch
        .snapshot
        .procedures
        .iter()
        .all(|entry| map(&entry.extensions) && valid_depth(&entry.definition.summary.parameters, 0))
}

pub(super) fn record(entry: &PortableRecord) -> Result<Record, ImportConflictCode> {
    let value = &entry.record;
    let kind = RecordKind::deserialize(&value["kind"]).map_err(|_| InvalidRecord)?;
    let record = match kind {
        RecordKind::Observation => Observation::deserialize(value).map(Record::Observation),
        RecordKind::Trigger => Trigger::deserialize(value).map(Record::Trigger),
        RecordKind::Assessment => Assessment::deserialize(value).map(Record::Assessment),
        RecordKind::Concern | RecordKind::Guardrail => {
            PolicyItem::deserialize(value).map(Record::Policy)
        }
        RecordKind::Goal => Goal::deserialize(value).map(Record::Goal),
        RecordKind::Task => Task::deserialize(value).map(Record::Task),
    }
    .map_err(|_| InvalidRecord)?;

    let (id, _, rev) = metadata(&record);
    let content_rev = value["content_revision"].as_u64().ok_or(InvalidRecord)?;
    let created = value["created_at"].as_str().ok_or(InvalidRecord)?;
    let updated = value["updated_at"].as_str().ok_or(InvalidRecord)?;
    let content_updated = value["content_updated_at"].as_str().ok_or(InvalidRecord)?;
    if !nonblank(id)
        || id.contains('\0')
        || !revision(rev)
        || !revision(content_rev)
        || content_rev > rev
        || ![created, updated, content_updated].into_iter().all(utc)
        || compare_utc(created, content_updated).is_gt()
        || compare_utc(content_updated, updated).is_gt()
        || !value["title"].as_str().is_some_and(nonblank)
        || !safe_extensions(&entry.extensions)
        || !provenance_valid(&entry.provenance, false)
    {
        return Err(InvalidRecord);
    }
    // Typed deserialization permits absent optional fields. Reject extra fields
    // which would be discarded, including ownership fields in otherwise valid payloads.
    let mut canonical = serde_json::to_value(&record).map_err(|_| InvalidRecord)?;
    // The record schema also allows null placeholders for the guest work fields.
    // Actual portable results and resolutions are carried by their typed fields.
    match kind {
        RecordKind::Task => {
            canonical["payload"]["claim_summary"] = Value::Null;
            canonical["payload"]["result"] = Value::Null;
        }
        RecordKind::Goal => canonical["payload"]["resolution"] = Value::Null,
        _ => (),
    }
    if !matches_schema(value, &canonical) {
        return Err(ProtectedField);
    }
    let mut pinned = HashSet::new();
    for link in links(&record) {
        if !nonblank(&link.target_id)
            || !revision(link.target_revision)
            || !pinned.insert((&link.relation, &link.target_id, link.target_revision))
        {
            return Err(InvalidRecord);
        }
        relation(kind, &link.relation)?;
    }
    if entry
        .state_reason
        .as_deref()
        .is_some_and(|reason| !nonblank(reason))
    {
        return Err(InvalidRecord);
    }
    validate_payload(&record, entry)?;
    Ok(record)
}

fn matches_schema(value: &Value, canonical: &Value) -> bool {
    match (value, canonical) {
        (Value::Object(fields), Value::Object(known)) => fields.iter().all(|(key, value)| {
            known
                .get(key)
                .is_some_and(|canonical| matches_schema(value, canonical))
        }),
        (Value::Array(items), Value::Array(known)) => {
            items.len() == known.len()
                && items
                    .iter()
                    .zip(known)
                    .all(|(value, known)| matches_schema(value, known))
        }
        _ => value == canonical,
    }
}

fn validate_payload(record: &Record, entry: &PortableRecord) -> Result<(), ImportConflictCode> {
    let valid = match record {
        Record::Observation(item) => {
            let p = &item.payload;
            source_valid(&p.source)
                && nonblank(&p.capture_selector)
                && item.body.len() <= 1024 * 1024
                && p.content_hash == sha256(item.body.as_bytes())
                && date(p.captured_at.as_deref())
                && date(p.source_occurred_at.as_deref())
                && item.content_revision == 1
        }
        Record::Trigger(item) => {
            let p = &item.payload;
            let observations: HashSet<_> = p.observation_ids.iter().map(String::as_str).collect();
            source_valid(&p.source)
                && nonblank(&p.episode_key)
                && !observations.is_empty()
                && observations.len() == p.observation_ids.len()
                && observations.iter().all(|id| nonblank(id))
                && observations == link_ids(&item.links, "evidenced_by")
                && match &p.triage {
                    None => item.state == TriggerState::Open,
                    Some(triage) => {
                        nonblank(&triage.rationale)
                            && date(triage.review_after.as_deref())
                            && triage
                                .reviewed_observation_ids
                                .iter()
                                .all(|id| observations.contains(id.as_str()))
                            && triage.goal_ids.iter().all(|id| nonblank(id))
                            && match triage.disposition {
                                TriageDisposition::Linked => true,
                                TriageDisposition::Deferred => item.state == TriggerState::Deferred,
                                TriageDisposition::Addressed => {
                                    item.state == TriggerState::Addressed
                                }
                                TriageDisposition::Dismissed => {
                                    item.state == TriggerState::Dismissed
                                }
                                TriageDisposition::Reopen => item.state == TriggerState::Open,
                            }
                    }
                }
        }
        Record::Assessment(item) => {
            nonblank(&item.payload.conclusion)
                && nonblank(&item.body)
                && (nonblank(&item.payload.basis_note)
                    || item.links.iter().any(|link| link.relation == "based_on"))
                && (item.state == AssessmentState::Active || entry.state_reason.is_some())
        }
        Record::Policy(item) => {
            nonblank(&item.payload.instruction)
                && !(item.kind == RecordKind::Guardrail && item.state == PolicyState::Paused)
        }
        Record::Goal(item) => {
            nonblank(&item.payload.dedupe_key)
                && nonblank(&item.payload.outcome)
                && validate_criteria(&item.payload.acceptance_criteria).is_ok()
        }
        Record::Task(item) => {
            let p = &item.payload;
            nonblank(&p.goal_id)
                && nonblank(&p.dedupe_key)
                && nonblank(&p.action)
                && nonblank(&p.expected_result)
                && normalized(&p.depends_on)
                && normalized(&p.required_capabilities)
                && date(p.not_before.as_deref())
        }
    };
    if !valid || !valid_tags(record) {
        return Err(InvalidRecord);
    }
    if let Record::Task(task) = record {
        let detail = entry.task.as_ref();
        let needs_review = detail.is_some_and(|task| task.import_requires_review);
        let has_result = detail.is_some_and(|task| task.result.is_some());
        if needs_review != (task.state == TaskState::Claimed)
            || has_result != (task.state == TaskState::Done)
            || detail.is_some_and(|task| !task.external_refs.is_empty() && !has_result)
        {
            return Err(DomainInvariant);
        }
        if task
            .links
            .iter()
            .filter(|link| link.relation == "part_of")
            .count()
            != 1
            || link_ids(&task.links, "part_of") != HashSet::from([task.payload.goal_id.as_str()])
            || link_ids(&task.links, "depends_on")
                != task.payload.depends_on.iter().map(String::as_str).collect()
            || task
                .links
                .iter()
                .filter(|link| link.relation == "depends_on")
                .count()
                != task.payload.depends_on.len()
        {
            return Err(DomainInvariant);
        }
    } else if entry.task.is_some() {
        return Err(InvalidRecord);
    }
    let has_reason = entry.state_reason.is_some();
    let reason_valid = match record {
        Record::Assessment(item) => has_reason == (item.state != AssessmentState::Active),
        Record::Goal(item) => !has_reason || !terminal(item),
        Record::Task(item) => match item.state {
            TaskState::Done | TaskState::Claimed => !has_reason,
            TaskState::Cancelled => has_reason,
            TaskState::Ready | TaskState::Blocked => true,
        },
        _ => !has_reason,
    };
    let terminal_goal = matches!(record, Record::Goal(goal) if terminal(goal));
    if !reason_valid || terminal_goal != entry.goal_resolution.is_some() {
        return Err(DomainInvariant);
    }
    if entry
        .goal_resolution
        .as_ref()
        .is_some_and(|resolution| !nonblank(&resolution.evaluation))
    {
        return Err(InvalidRecord);
    }
    Ok(())
}

fn valid_tags(record: &Record) -> bool {
    let tags = match record {
        Record::Observation(item) => &item.tags,
        Record::Trigger(item) => &item.tags,
        Record::Assessment(item) => &item.tags,
        Record::Policy(item) => &item.tags,
        Record::Goal(item) => &item.tags,
        Record::Task(item) => &item.tags,
    };
    let mut seen = HashSet::new();
    tags.iter().all(|tag| nonblank(tag) && seen.insert(tag))
}

fn link_ids<'a>(links: &'a [RecordLink], relation: &str) -> HashSet<&'a str> {
    links
        .iter()
        .filter(|link| link.relation == relation)
        .map(|link| link.target_id.as_str())
        .collect()
}

pub(super) fn links(record: &Record) -> &[RecordLink] {
    match record {
        Record::Observation(item) => &item.links,
        Record::Trigger(item) => &item.links,
        Record::Assessment(item) => &item.links,
        Record::Policy(item) => &item.links,
        Record::Goal(item) => &item.links,
        Record::Task(item) => &item.links,
    }
}

pub(super) fn relation(
    source: RecordKind,
    relation: &str,
) -> Result<Option<RecordKind>, ImportConflictCode> {
    use RecordKind::*;
    let target = match relation {
        "based_on" if source == Assessment => None,
        "informed_by" if !matches!(source, Concern | Guardrail) => Some(Assessment),
        "related_to" if !matches!(source, Concern | Guardrail) => None,
        "triggered_by" if source == Goal => Some(Trigger),
        "motivated_by" if source == Goal => Some(Concern),
        "evidenced_by" if matches!(source, Goal | Task | Trigger) => Some(Observation),
        "part_of" if source == Task => Some(Goal),
        "depends_on" if source == Task => Some(Task),
        "supersedes" if source == Assessment => Some(Assessment),
        _ => return Err(DomainInvariant),
    };
    Ok(target)
}

pub(super) fn linked_records(
    source: &Record,
    link: &RecordLink,
    target: &Record,
) -> Result<(), ImportConflictCode> {
    let (source_id, source_kind, _) = metadata(source);
    let (target_id, target_kind, _) = metadata(target);
    if relation(source_kind, &link.relation)?.is_some_and(|kind| kind != target_kind) {
        return Err(WrongKind);
    }
    let valid = match (source, link.relation.as_str(), target) {
        (Record::Task(task), "depends_on", Record::Task(prior)) => {
            source_id != target_id && task.payload.goal_id == prior.payload.goal_id
        }
        (Record::Task(_), "part_of", Record::Goal(owner)) => !terminal(owner),
        (Record::Assessment(_), "supersedes", Record::Assessment(prior)) => {
            source_id != target_id && prior.state == AssessmentState::Superseded
        }
        (Record::Trigger(trigger), "evidenced_by", Record::Observation(evidence)) => {
            trigger.payload.source == evidence.payload.source
        }
        _ => true,
    };
    if valid { Ok(()) } else { Err(DomainInvariant) }
}

pub(super) fn sealed(record: &Record) -> bool {
    match record {
        Record::Assessment(item) => item.state != AssessmentState::Active,
        Record::Goal(item) => terminal(item),
        Record::Task(item) => !open(item),
        _ => false,
    }
}

pub(super) fn terminal(goal: &Goal) -> bool {
    matches!(goal.state, GoalState::Achieved | GoalState::Abandoned)
}

pub(super) fn open(task: &Task) -> bool {
    !matches!(task.state, TaskState::Done | TaskState::Cancelled)
}

pub(super) fn procedure(entry: &PortableProcedure) -> bool {
    let definition = &entry.definition;
    let summary = &definition.summary;
    summary.api_version == PROCEDURE_API_VERSION
        && revision(summary.revision)
        && utc(&summary.created_at)
        && utc(&summary.updated_at)
        && safe_extensions(&entry.extensions)
        && provenance_valid(&entry.provenance, true)
        && procedures::validate_definition(
            &summary.alias,
            &summary.description,
            &summary.parameters,
            &definition.code,
        )
        .is_ok()
}

pub(super) fn edit(
    prior: &PortableRecord,
    draft: &PortableRecord,
    record: &Record,
) -> Result<bool, ImportConflictCode> {
    if prior == draft {
        return Ok(false);
    }
    if draft
        .state_reason
        .as_ref()
        .is_some_and(|reason| Some(reason) != prior.state_reason.as_ref())
        || draft
            .task
            .as_ref()
            .is_some_and(|task| Some(task) != prior.task.as_ref())
        || draft
            .goal_resolution
            .as_ref()
            .is_some_and(|goal| Some(goal) != prior.goal_resolution.as_ref())
        || (!draft.provenance.is_empty() && draft.provenance != prior.provenance)
    {
        return Err(ProtectedField);
    }
    let mut expected = prior.record.clone();
    let proposed = &draft.record;
    let data_changed = expected != *proposed;
    let extensions_changed = draft
        .extensions
        .iter()
        .any(|(key, value)| prior.extensions.get(key) != Some(value));
    if !data_changed && !extensions_changed {
        return Ok(false);
    }

    let (payload_fields, editable_relation): (&[&str], Option<&str>) = match record {
        Record::Trigger(_) => (&[], None),
        Record::Assessment(item) if item.state == AssessmentState::Active => (
            &["conclusion", "scope", "uncertainty", "basis_note"],
            Some("based_on"),
        ),
        Record::Goal(item) if !terminal(item) => {
            (&["outcome", "acceptance_criteria", "rationale"], None)
        }
        Record::Task(item) if matches!(item.state, TaskState::Ready | TaskState::Blocked) => (
            &[
                "action",
                "expected_result",
                "priority",
                "not_before",
                "depends_on",
                "required_capabilities",
            ],
            Some("depends_on"),
        ),
        Record::Policy(_) => (&["instruction", "scope"], None),
        _ => return Err(ProtectedField),
    };
    for field in ["title", "summary", "body", "tags"] {
        expected[field] = proposed[field].clone();
    }
    for field in payload_fields {
        expected["payload"][field] = proposed["payload"][field].clone();
    }
    if let Some(relation) = editable_relation {
        let protected = |value: &Value| -> Vec<Value> {
            value["links"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|link| link["relation"] != relation)
                .cloned()
                .collect()
        };
        if protected(&expected) != protected(proposed) {
            return Err(ProtectedField);
        }
        if relation == "depends_on" {
            // Existing dependencies keep their pins when their definitions change.
            let old = expected["links"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|link| link["relation"] == relation)
                .map(|link| (&link["target_id"], &link["target_revision"]));
            for (id, revision) in old {
                if proposed["links"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|link| {
                        link["relation"] == relation
                            && link["target_id"] == *id
                            && link["target_revision"] != *revision
                    })
                {
                    return Err(ProtectedField);
                }
            }
        }
        expected["links"] = proposed["links"].clone();
    }
    if expected != *proposed {
        return Err(ProtectedField);
    }
    Ok(true)
}
