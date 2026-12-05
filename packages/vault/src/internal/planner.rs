use std::collections::{BTreeSet, HashSet};
use std::io;
use std::time::SystemTime;

use rusqlite::Connection;
use serde::Serialize;

use crate::internal::requests::Write;
use crate::internal::{record_store as store, requests, storage_error};
use crate::*;

#[path = "planner_edits.rs"]
mod edits;

pub(super) use edits::{apply_update_item, update_item, update_policy_item};

pub(super) fn ingest_trigger(
    session: &VaultSession<'_>,
    args: IngestTrigger,
) -> Result<IngestResult, VaultError> {
    mutate(
        session,
        "ingest_trigger",
        &args.request_id,
        &args,
        |write| {
            required("episode_key", &args.episode_key)?;
            let capture = AddObservation {
                title: args.title.clone(),
                body: args.body.clone(),
                source: args.source.clone(),
                source_version: args.source_version.clone(),
                capture_selector: args.capture_selector.clone(),
                captured_at: args.captured_at.clone(),
                source_occurred_at: args.source_occurred_at.clone(),
                source_url: args.source_url.clone(),
                is_partial: args.is_partial,
                request_id: args.request_id.clone(),
            };
            let key = compound_key(&(&args.source, &args.episode_key))?;
            let capture = observation::apply_capture(write, capture)?;
            let observation = capture.item;
            let evidence = link("evidenced_by", &observation.id, observation.revision);
            let (trigger, created) = match store::by_key(write.database, RecordKind::Trigger, &key)?
            {
                Some(Record::Trigger(mut trigger)) => {
                    if !trigger.payload.observation_ids.contains(&observation.id) {
                        trigger.payload.observation_ids.push(observation.id.clone());
                        trigger.links.push(evidence);
                        revise(write, &mut trigger, false)?;
                    }
                    (trigger, false)
                }
                Some(_) => return Err(invalid_stored_kind()),
                None => {
                    let mut trigger = new_record(
                        write,
                        RecordKind::Trigger,
                        "trg",
                        args.title.clone(),
                        TriggerState::Open,
                        TriggerPayload {
                            source: args.source.clone(),
                            episode_key: args.episode_key.clone(),
                            observation_ids: vec![observation.id.clone()],
                            triage: None,
                        },
                    )?;
                    trigger.links.push(evidence);
                    insert(write, Some(&key), &trigger)?;
                    (trigger, true)
                }
            };
            Ok(IngestResult {
                trigger,
                observation,
                created: IngestCreated {
                    trigger: created,
                    observation: capture.created,
                },
            })
        },
    )
}

pub(super) fn create_assessment(
    session: &VaultSession<'_>,
    mut args: CreateAssessment,
) -> Result<CreateResult<Assessment>, VaultError> {
    args.tags.get_or_insert_with(Vec::new);
    mutate(
        session,
        "create_assessment",
        &args.request_id,
        &args,
        |write| apply_create_assessment(write, &args),
    )
}

pub(crate) fn apply_create_assessment(
    write: &Write<'_, '_>,
    args: &CreateAssessment,
) -> Result<CreateResult<Assessment>, VaultError> {
    required("title", &args.title)?;
    required("conclusion", &args.conclusion)?;
    required("body", &args.body)?;
    let links = assessment_basis(write.database, &args.basis, &args.basis_note)?;
    let mut item = new_record(
        write,
        RecordKind::Assessment,
        "asm",
        args.title.clone(),
        AssessmentState::Active,
        AssessmentPayload {
            conclusion: args.conclusion.clone(),
            scope: args.scope.clone(),
            uncertainty: args.uncertainty.clone(),
            basis_note: args.basis_note.clone(),
        },
    )?;
    item.body.clone_from(&args.body);
    item.tags = normalized_strings("tags", args.tags.clone().unwrap_or_default())?;
    item.links = links;
    insert(write, None, &item)?;
    Ok(CreateResult {
        item,
        created: true,
    })
}

pub(super) fn create_policy_item(
    session: &VaultSession<'_>,
    mut args: CreatePolicyItem,
) -> Result<CreateResult<PolicyItem>, VaultError> {
    let scope = args.scope.get_or_insert_with(Default::default).clone();
    mutate_policy(
        session,
        "create_policy_item",
        &args.request_id,
        &args,
        |write| {
            required("title", &args.title)?;
            required("instruction", &args.instruction)?;
            let (kind, prefix) = match args.kind {
                PolicyKind::Concern => (RecordKind::Concern, "con"),
                PolicyKind::Guardrail => (RecordKind::Guardrail, "grd"),
            };
            let item = new_record(
                write,
                kind,
                prefix,
                args.title.clone(),
                PolicyState::Active,
                PolicyPayload {
                    instruction: args.instruction.clone(),
                    scope,
                },
            )?;
            insert(write, None, &item)?;
            Ok(CreateResult {
                item,
                created: true,
            })
        },
    )
}

pub(super) fn ensure_goal(
    session: &VaultSession<'_>,
    mut args: EnsureGoal,
) -> Result<EnsureResult<Goal>, VaultError> {
    args.trigger_ids.get_or_insert_with(Vec::new);
    args.concern_ids.get_or_insert_with(Vec::new);
    args.observation_ids.get_or_insert_with(Vec::new);
    args.assessment_refs.get_or_insert_with(Vec::new);

    mutate(session, "ensure_goal", &args.request_id, &args, |write| {
        apply_ensure_goal(write, &args)
    })
}

pub(crate) fn apply_ensure_goal(
    write: &Write<'_, '_>,
    args: &EnsureGoal,
) -> Result<EnsureResult<Goal>, VaultError> {
    required("title", &args.title)?;
    required("dedupe_key", &args.dedupe_key)?;
    required("outcome", &args.outcome)?;
    validate_criteria(&args.acceptance_criteria)?;

    let mut links = Vec::new();
    for (field, relation, kind, ids) in [
        (
            "trigger_ids",
            "triggered_by",
            RecordKind::Trigger,
            args.trigger_ids.as_deref(),
        ),
        (
            "concern_ids",
            "motivated_by",
            RecordKind::Concern,
            args.concern_ids.as_deref(),
        ),
        (
            "observation_ids",
            "evidenced_by",
            RecordKind::Observation,
            args.observation_ids.as_deref(),
        ),
    ] {
        for id in normalized_strings(field, ids.unwrap_or_default().to_vec())? {
            let (_, _, revision) = metadata(&require_kind(write.database, &id, kind, field)?);
            links.push(link(relation, &id, revision));
        }
    }
    links.extend(pinned_links(
        write.database,
        args.assessment_refs.as_deref().unwrap_or_default(),
        "informed_by",
        Some(RecordKind::Assessment),
        "assessment_refs",
    )?);
    let payload = GoalPayload {
        dedupe_key: args.dedupe_key.clone(),
        outcome: args.outcome.clone(),
        acceptance_criteria: args.acceptance_criteria.clone(),
        rationale: args.rationale.clone(),
    };
    match store::by_key(write.database, RecordKind::Goal, &args.dedupe_key)? {
        Some(Record::Goal(item)) => {
            // ID-only inputs compare by ID even after their targets acquire later revisions.
            // An Assessment input explicitly includes its revision.
            let definition_matches = item.title == args.title
                && item.payload == payload
                && goal_inputs(&item.links) == goal_inputs(&links);
            Ok(EnsureResult {
                item,
                created: false,
                definition_matches,
            })
        }
        Some(_) => Err(invalid_stored_kind()),
        None => {
            let mut item = new_record(
                write,
                RecordKind::Goal,
                "gol",
                args.title.clone(),
                GoalState::Active,
                payload,
            )?;
            item.links = links;
            insert(write, Some(&args.dedupe_key), &item)?;
            Ok(EnsureResult {
                item,
                created: true,
                definition_matches: true,
            })
        }
    }
}

pub(super) fn ensure_task(
    session: &VaultSession<'_>,
    mut args: EnsureTask,
) -> Result<EnsureResult<Task>, VaultError> {
    args.depends_on.get_or_insert_with(Vec::new);
    args.required_capabilities.get_or_insert_with(Vec::new);
    mutate(session, "ensure_task", &args.request_id, &args, |write| {
        apply_ensure_task(write, &args)
    })
}

pub(crate) fn apply_ensure_task(
    write: &Write<'_, '_>,
    args: &EnsureTask,
) -> Result<EnsureResult<Task>, VaultError> {
    required("title", &args.title)?;
    required("dedupe_key", &args.dedupe_key)?;
    required("action", &args.action)?;
    required("expected_result", &args.expected_result)?;
    validate_date("not_before", args.not_before.as_deref())?;
    let Record::Goal(goal) =
        require_kind(write.database, &args.goal_id, RecordKind::Goal, "goal_id")?
    else {
        return Err(invalid_stored_kind());
    };
    let key = compound_key(&(&args.goal_id, &args.dedupe_key))?;
    let existing = store::by_key(write.database, RecordKind::Task, &key)?;
    let payload = TaskPayload {
        goal_id: args.goal_id.clone(),
        dedupe_key: args.dedupe_key.clone(),
        action: args.action.clone(),
        expected_result: args.expected_result.clone(),
        depends_on: normalized_strings("depends_on", args.depends_on.clone().unwrap_or_default())?,
        required_capabilities: normalized_strings(
            "required_capabilities",
            args.required_capabilities.clone().unwrap_or_default(),
        )?,
        priority: args.priority,
        not_before: args.not_before.clone(),
    };
    let mut links = vec![link("part_of", &goal.id, goal.revision)];
    links.extend(dependency_links(
        write.database,
        &goal.id,
        &payload.depends_on,
    )?);
    match existing {
        Some(Record::Task(item)) => {
            validate_dependency_edit(write.database, &item, &payload.depends_on)?;
            let definition_matches = item.title == args.title && item.payload == payload;
            Ok(EnsureResult {
                item,
                created: false,
                definition_matches,
            })
        }
        Some(_) => Err(invalid_stored_kind()),
        None => {
            if matches!(goal.state, GoalState::Achieved | GoalState::Abandoned) {
                return Err(VaultError::ValidationError { field: "goal_id" });
            }
            let mut item = new_record(
                write,
                RecordKind::Task,
                "tsk",
                args.title.clone(),
                TaskState::Ready,
                payload,
            )?;
            item.links = links;
            insert(write, Some(&key), &item)?;
            Ok(EnsureResult {
                item,
                created: true,
                definition_matches: true,
            })
        }
    }
}

pub(super) fn record_triage(
    session: &VaultSession<'_>,
    mut args: RecordTriage,
) -> Result<EditResult<Trigger>, VaultError> {
    args.goal_ids.get_or_insert_with(Vec::new);
    mutate(session, "record_triage", &args.request_id, &args, |write| {
        apply_record_triage(write, &args)
    })
}

pub(crate) fn apply_record_triage(
    write: &Write<'_, '_>,
    args: &RecordTriage,
) -> Result<EditResult<Trigger>, VaultError> {
    let goal_ids = args.goal_ids.clone().unwrap_or_default();
    let record = current_for_edit(write.database, &args.trigger_id, args.expected_revision)?;
    let Record::Trigger(mut item) = record else {
        return Err(VaultError::ValidationError {
            field: "trigger_id",
        });
    };
    required("rationale", &args.rationale)?;
    validate_date("review_after", args.review_after.as_deref())?;
    if args
        .reviewed_observation_ids
        .iter()
        .any(|id| !item.payload.observation_ids.contains(id))
    {
        return Err(VaultError::ValidationError {
            field: "reviewed_observation_ids",
        });
    }
    for id in &goal_ids {
        require_kind(write.database, id, RecordKind::Goal, "goal_ids")?;
    }
    item.state = match args.disposition {
        TriageDisposition::Linked => item.state,
        TriageDisposition::Reopen => TriggerState::Open,
        TriageDisposition::Deferred => TriggerState::Deferred,
        TriageDisposition::Addressed => TriggerState::Addressed,
        TriageDisposition::Dismissed => TriggerState::Dismissed,
    };
    item.payload.triage = Some(TriageDecision {
        disposition: args.disposition,
        rationale: args.rationale.clone(),
        reviewed_observation_ids: args.reviewed_observation_ids.clone(),
        goal_ids,
        review_after: args.review_after.clone(),
    });
    revise(write, &mut item, false)?;
    Ok(EditResult { item })
}

pub(super) fn read_item(session: &VaultSession<'_>, args: ReadItem) -> Result<Record, VaultError> {
    required("item_id", &args.item_id)?;
    session.with_read(|db| store::read(db, &args.item_id, args.revision))
}

pub(super) fn list_items(
    session: &VaultSession<'_>,
    args: ListItems,
) -> Result<ItemPage, VaultError> {
    validate_limit(args.limit)?;
    let prefix = cursor_prefix(session, "items");
    let after = cursor_value(args.cursor.as_deref(), &prefix, "cursor")?.unwrap_or("");
    let items = session.with_read(|db| store::summaries(db, &args, after))?;
    Ok(summary_page(items, args.limit, |item| {
        format!("{prefix}{}", item.id)
    }))
}

pub(super) fn summary_page(
    mut items: Vec<ItemSummary>,
    limit: usize,
    cursor: impl FnOnce(&ItemSummary) -> String,
) -> ItemPage {
    let has_more = items.len() > limit;
    items.truncate(limit);
    let next_cursor = items.last().filter(|_| has_more).map(cursor);
    ItemPage {
        items,
        next_cursor,
        has_more,
    }
}

pub(super) fn changes(session: &VaultSession<'_>, args: Changes) -> Result<ChangePage, VaultError> {
    validate_limit(args.limit)?;
    let prefix = cursor_prefix(session, "changes");
    let after = args
        .after
        .as_deref()
        .map(|cursor| change_sequence(cursor, &prefix, "after"))
        .transpose()?
        .unwrap_or(0);
    session.with_read(|database| {
        let latest = store::latest_sequence(database)?;
        let through = args
            .through
            .as_deref()
            .map(|cursor| change_sequence(cursor, &prefix, "through"))
            .transpose()?
            .unwrap_or(latest);
        if through > latest || through < after {
            return Err(VaultError::ValidationError {
                field: if args.through.is_some() {
                    "through"
                } else {
                    "after"
                },
            });
        }
        let mut scanned = store::scan_changes(database, after, through, args.limit + 1)?;
        let has_more = scanned.len() > args.limit;
        scanned.truncate(args.limit);
        let next = if has_more {
            scanned.last().map_or(after, |(seq, _)| *seq)
        } else {
            through
        };
        let changes = scanned
            .into_iter()
            .map(|(_, change)| change)
            .filter(|change| {
                args.kinds
                    .as_ref()
                    .is_none_or(|kinds| kinds.contains(&change.kind))
            })
            .collect();
        Ok(ChangePage {
            changes,
            next_cursor: format!("{prefix}{next}"),
            through: format!("{prefix}{through}"),
            has_more,
        })
    })
}

pub(super) fn change_sequence(
    cursor: &str,
    prefix: &str,
    field: &'static str,
) -> Result<i64, VaultError> {
    let value = cursor_value(Some(cursor), prefix, field)?.unwrap_or_default();
    value
        .parse::<i64>()
        .ok()
        .filter(|sequence| *sequence >= 0 && sequence.to_string() == value)
        .ok_or(VaultError::ValidationError { field })
}

pub(super) fn get_receipt(
    session: &VaultSession<'_>,
    request_id: &str,
) -> Result<Option<RequestReceipt>, VaultError> {
    required("request_id", request_id)?;
    session
        .with_read(|db| requests::find(db, session.actor, request_id))?
        .map(|stored| stored.into_receipt(session.actor, request_id))
        .transpose()
}

pub(super) fn mutate<T: Serialize + serde::de::DeserializeOwned>(
    session: &VaultSession<'_>,
    operation: &'static str,
    request_id: &str,
    args: &impl Serialize,
    apply: impl FnOnce(&Write<'_, '_>) -> Result<T, VaultError>,
) -> Result<T, VaultError> {
    mutate_with_clock(
        session,
        operation,
        request_id,
        args,
        &SystemTime::now,
        apply,
    )
}

pub(super) fn mutate_with_clock<T: Serialize + serde::de::DeserializeOwned>(
    session: &VaultSession<'_>,
    operation: &'static str,
    request_id: &str,
    args: &impl Serialize,
    clock: &dyn Fn() -> SystemTime,
    apply: impl FnOnce(&Write<'_, '_>) -> Result<T, VaultError>,
) -> Result<T, VaultError> {
    if session.mode == Mode::Read {
        return Err(VaultError::CapabilityDenied { operation });
    }
    let mut arguments = serde_json::to_value(args).map_err(storage_error)?;
    if let Some(fields) = arguments.as_object_mut() {
        fields.remove("request_id");
    }
    requests::commit_with_clock(session, operation, request_id, arguments, clock, apply)
}

fn mutate_policy<T: Serialize + serde::de::DeserializeOwned>(
    session: &VaultSession<'_>,
    operation: &'static str,
    request_id: &str,
    args: &impl Serialize,
    apply: impl FnOnce(&Write<'_, '_>) -> Result<T, VaultError>,
) -> Result<T, VaultError> {
    if session.mode != Mode::Policy {
        return Err(VaultError::CapabilityDenied { operation });
    }
    mutate(session, operation, request_id, args, apply)
}

fn new_record<S, P>(
    write: &Write<'_, '_>,
    kind: RecordKind,
    prefix: &str,
    title: String,
    state: S,
    payload: P,
) -> Result<PlannerRecord<S, P>, VaultError> {
    Ok(PlannerRecord {
        id: store::new_id(write.database, prefix)?,
        kind,
        title,
        summary: String::new(),
        body: String::new(),
        tags: Vec::new(),
        state,
        revision: 1,
        content_revision: 1,
        created_at: write.timestamp.into(),
        created_by: write.actor.into(),
        updated_at: write.timestamp.into(),
        updated_by: write.actor.into(),
        content_updated_at: write.timestamp.into(),
        content_updated_by: write.actor.into(),
        payload,
        links: Vec::new(),
    })
}

fn insert<S: Serialize, P: Serialize>(
    write: &Write<'_, '_>,
    business_key: Option<&str>,
    item: &PlannerRecord<S, P>,
) -> Result<(), VaultError> {
    store::insert(write.database, &item.id, item.kind, business_key, item)
}

pub(super) fn revise<S: Serialize, P: Serialize>(
    write: &Write<'_, '_>,
    item: &mut PlannerRecord<S, P>,
    authored: bool,
) -> Result<(), VaultError> {
    item.revision += 1;
    item.updated_at = store::revision_timestamp(write, &item.updated_at)?;
    item.updated_by = write.actor.into();
    if authored {
        item.content_revision += 1;
        item.content_updated_at.clone_from(&item.updated_at);
        item.content_updated_by.clone_from(&item.updated_by);
    }
    store::update(write.database, &item.id, item.kind, item.revision, item)
}

pub(super) fn metadata(record: &Record) -> (&str, RecordKind, u64) {
    match record {
        Record::Observation(item) => (&item.id, item.kind, item.revision),
        Record::Trigger(item) => (&item.id, item.kind, item.revision),
        Record::Assessment(item) => (&item.id, item.kind, item.revision),
        Record::Policy(item) => (&item.id, item.kind, item.revision),
        Record::Goal(item) => (&item.id, item.kind, item.revision),
        Record::Task(item) => (&item.id, item.kind, item.revision),
    }
}

pub(super) fn current_for_edit(
    database: &Connection,
    item_id: &str,
    expected_revision: u64,
) -> Result<Record, VaultError> {
    required("item_id", item_id)?;
    if expected_revision == 0 {
        return Err(VaultError::ValidationError {
            field: "expected_revision",
        });
    }
    let item = store::read(database, item_id, None)?;
    let (_, _, current_revision) = metadata(&item);
    if current_revision != expected_revision {
        return Err(VaultError::RevisionConflict {
            item_id: item_id.into(),
            expected_revision,
            current_revision,
        });
    }
    Ok(item)
}

pub(super) fn require_kind(
    database: &Connection,
    id: &str,
    kind: RecordKind,
    field: &'static str,
) -> Result<Record, VaultError> {
    required(field, id)?;
    let item = store::read(database, id, None)?;
    if metadata(&item).1 != kind {
        return Err(VaultError::ValidationError { field });
    }
    Ok(item)
}

pub(super) fn pinned_links(
    database: &Connection,
    refs: &[BasisRef],
    relation: &str,
    kind: Option<RecordKind>,
    field: &'static str,
) -> Result<Vec<RecordLink>, VaultError> {
    let mut links = Vec::new();
    let refs: BTreeSet<_> = refs
        .iter()
        .map(|basis| (basis.item_id.as_str(), basis.revision))
        .collect();
    for (id, revision) in refs {
        required(field, id)?;
        if revision == 0 {
            return Err(VaultError::ValidationError { field });
        }
        let record = store::read(database, id, Some(revision))?;
        if kind.is_some_and(|kind| kind != metadata(&record).1) {
            return Err(VaultError::ValidationError { field });
        }
        links.push(link(relation, id, revision));
    }
    Ok(links)
}

fn assessment_basis(
    database: &Connection,
    refs: &[BasisRef],
    note: &str,
) -> Result<Vec<RecordLink>, VaultError> {
    if refs.is_empty() {
        required("basis_note", note)?;
    }
    pinned_links(database, refs, "based_on", None, "basis")
}

fn dependency_links(
    database: &Connection,
    goal_id: &str,
    dependencies: &[String],
) -> Result<Vec<RecordLink>, VaultError> {
    let mut links = Vec::new();
    for id in dependencies {
        let item = read_dependency(database, goal_id, id)?;
        links.push(link("depends_on", id, item.revision));
    }
    Ok(links)
}

fn read_dependency(database: &Connection, goal_id: &str, id: &str) -> Result<Task, VaultError> {
    match require_kind(database, id, RecordKind::Task, "depends_on")? {
        Record::Task(item) if item.payload.goal_id == goal_id => Ok(item),
        _ => Err(VaultError::ValidationError {
            field: "depends_on",
        }),
    }
}

fn validate_dependency_edit(
    database: &Connection,
    task: &Task,
    dependencies: &[String],
) -> Result<(), VaultError> {
    let mut pending = dependencies.to_vec();
    let mut visited = HashSet::new();
    while let Some(id) = pending.pop() {
        if id == task.id {
            return Err(VaultError::ValidationError {
                field: "depends_on",
            });
        }
        if visited.insert(id.clone()) {
            pending.extend(
                read_dependency(database, &task.payload.goal_id, &id)?
                    .payload
                    .depends_on,
            );
        }
    }
    Ok(())
}

fn goal_inputs(links: &[RecordLink]) -> BTreeSet<(&str, &str, Option<u64>)> {
    links
        .iter()
        .filter_map(|link| {
            let revision = match link.relation.as_str() {
                "informed_by" => Some(link.target_revision),
                "triggered_by" | "motivated_by" | "evidenced_by" => None,
                _ => return None,
            };
            Some((link.relation.as_str(), link.target_id.as_str(), revision))
        })
        .collect()
}

pub(super) fn required(field: &'static str, value: &str) -> Result<(), VaultError> {
    if value.trim().is_empty() {
        return Err(VaultError::ValidationError { field });
    }
    Ok(())
}

pub(super) fn validate_criteria(criteria: &[String]) -> Result<(), VaultError> {
    if criteria.is_empty() {
        return Err(VaultError::ValidationError {
            field: "acceptance_criteria",
        });
    }
    criteria
        .iter()
        .try_for_each(|entry| required("acceptance_criteria", entry))
}

pub(super) fn normalized_strings(
    field: &'static str,
    mut values: Vec<String>,
) -> Result<Vec<String>, VaultError> {
    values.iter().try_for_each(|value| required(field, value))?;
    values.sort_unstable();
    values.dedup();
    Ok(values)
}

pub(super) fn validate_limit(limit: usize) -> Result<(), VaultError> {
    if !(1..=200).contains(&limit) {
        return Err(VaultError::ValidationError { field: "limit" });
    }
    Ok(())
}

pub(super) fn validate_date(field: &'static str, value: Option<&str>) -> Result<(), VaultError> {
    if value.is_some_and(|value| !valid_utc_timestamp(value)) {
        return Err(VaultError::ValidationError { field });
    }
    Ok(())
}

fn valid_utc_timestamp(value: &str) -> bool {
    let Some(value) = value
        .strip_suffix(['Z', 'z'])
        .or_else(|| value.strip_suffix("+00:00"))
        .or_else(|| value.strip_suffix("-00:00"))
    else {
        return false;
    };
    let (main, fraction) = value.split_once('.').unwrap_or((value, "0"));
    let [
        y1,
        y2,
        y3,
        y4,
        b'-',
        m1,
        m2,
        b'-',
        d1,
        d2,
        b'T' | b't',
        h1,
        h2,
        b':',
        min1,
        min2,
        b':',
        s1,
        s2,
    ] = main.as_bytes()
    else {
        return false;
    };
    if ![y1, y2, y3, y4, m1, m2, d1, d2, h1, h2, min1, min2, s1, s2]
        .into_iter()
        .all(u8::is_ascii_digit)
        || fraction.is_empty()
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    let pair = |tens: &u8, ones: &u8| (tens - b'0') * 10 + (ones - b'0');
    let year = u16::from(pair(y1, y2)) * 100 + u16::from(pair(y3, y4));
    let month = pair(m1, m2);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&pair(d1, d2))
        && pair(h1, h2) < 24
        && pair(min1, min2) < 60
        && pair(s1, s2) <= 60
}

pub(super) fn compound_key(parts: &impl Serialize) -> Result<String, VaultError> {
    serde_json::to_string(parts).map_err(storage_error)
}

pub(super) fn cursor_prefix(session: &VaultSession<'_>, kind: &str) -> String {
    format!(
        "{kind}:{}:{}:",
        session.vault.id.as_str(),
        session.vault.change_log_epoch.as_str()
    )
}

pub(super) fn cursor_value<'a>(
    cursor: Option<&'a str>,
    prefix: &str,
    field: &'static str,
) -> Result<Option<&'a str>, VaultError> {
    cursor
        .map(|value| {
            value
                .strip_prefix(prefix)
                .filter(|value| !value.is_empty())
                .ok_or(VaultError::ValidationError { field })
        })
        .transpose()
}

pub(super) fn link(relation: &str, target_id: &str, target_revision: u64) -> RecordLink {
    RecordLink {
        relation: relation.into(),
        target_id: target_id.into(),
        target_revision,
    }
}

pub(super) fn invalid_stored_kind() -> VaultError {
    storage_error(io::Error::other(
        "stored record kind does not match its index",
    ))
}
