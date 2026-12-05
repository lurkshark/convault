use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use monty_pool::ResumeValue;
use monty_types::unstable::{MontyNode, node};
use monty_types::{CallArgs, ExcType, MontyException, MontyObject, MontyUuid, ObjectRef};
use serde_json::{Map, Value, json};
use vault::{AddObservation, ListDeferredTriggers, ReadItem, SourceRef, VaultError, VaultSession};
use views::ViewError;

use super::{builtins, failure, limit_error, procedures, signatures, values};
use crate::ExecutionError;
use crate::execution_report::CommitLog;

type Handler = fn(&VaultSession<'_>, &CallArgs, usize, &Host<'_>) -> Result<Value, CallError>;

enum Operation {
    Read(Handler),
    Text(Handler),
    Write(Handler),
    RunProcedure,
}

pub(super) struct Host<'a> {
    pub id: &'a str,
    pub commits: &'a CommitLog,
}

impl Host<'_> {
    fn views<'a, 'vault>(
        &'a self,
        session: &'a VaultSession<'vault>,
    ) -> views::InvocationView<'a, 'vault> {
        views::InvocationView::new(session, self.id)
    }
}

// Use the retained vault request types for field validation and defaults.
macro_rules! vault_operation {
    (write $method:ident($input_type:ident), $positional:literal, [$($name:literal),* $(,)?]) => {
        (stringify!($method), Operation::Write(|session, args, budget, host| {
            let input = bind_json(args, [$($name),*], $positional, budget)?;
            let input: vault::$input_type = serde_json::from_value(input).map_err(|error| error.to_string())?;
            host.commits.before_mutation(stringify!($method), &input.request_id)?;
            Ok(serde_json::to_value(session.$method(input)?)?)
        }))
    };
    ($method:ident, $positional:literal, [$($name:literal),* $(,)?]) => {
        (stringify!($method), Operation::Read(|session, args, budget, _| {
            let input = bind_json(args, [$($name),*], $positional, budget)?;
            let input = serde_json::from_value(input).map_err(|error| error.to_string())?;
            Ok(serde_json::to_value(session.$method(input)?)?)
        }))
    };
}

const OPERATIONS: &[(&str, Operation)] = &[
    (
        "describe",
        Operation::Read(|session, args, _, _| {
            let [topic] = bind(args, ["topic"], 1)?;
            describe(session, optional_string(topic, "topic")?.as_deref())
        }),
    ),
    ("read_text", Operation::Text(read_text)),
    vault_operation!(
        search_text,
        1,
        ["query", "kind", "goal_id", "cursor", "limit"]
    ),
    vault_operation!(write record_check(RecordCheck), 1, [
        "item_id", "expected_content_revision", "outcome", "method", "scope",
        "evidence_ids", "note", "request_id"
    ]),
    vault_operation!(write save_procedure(SaveProcedure), 0, [
        "alias", "description", "parameters", "code", "mode", "expected_revision", "request_id"
    ]),
    (
        "list_procedures",
        Operation::Read(|session, _, _, _| Ok(serde_json::to_value(procedures::list(session)?)?)),
    ),
    (
        "read_procedure",
        Operation::Read(|session, args, _, _| {
            let [alias, revision] = bind(args, ["alias", "revision"], 2)?;
            Ok(serde_json::to_value(procedures::read(
                session,
                string(alias, "alias")?,
                optional_integer(revision, "revision")?,
            )?)?)
        }),
    ),
    ("run_procedure", Operation::RunProcedure),
    (
        "list_inbox",
        Operation::Read(|session, args, _, _| {
            let (cursor, limit) = inbox_args(args)?;
            builtins::inbox(session, cursor.as_deref(), limit)
        }),
    ),
    (
        "list_due_reviews",
        Operation::Read(|session, args, _, _| {
            let (due_at, cursor, limit) = due_args(args)?;
            builtins::review_due(session, due_at, cursor.as_deref(), limit)
        }),
    ),
    (
        "add_observation",
        Operation::Write(|session, args, _, host| {
            let input = add_observation(args)?;
            host.commits
                .before_mutation("add_observation", &input.request_id)?;
            Ok(serde_json::to_value(session.add_observation(input)?)?)
        }),
    ),
    (
        "read_item",
        Operation::Read(|session, args, _, _| {
            Ok(serde_json::to_value(
                session.read_record(read_item(args)?)?,
            )?)
        }),
    ),
    (
        "get_receipt",
        Operation::Read(|session, args, _, _| get_receipt(session, args)),
    ),
    (
        "was_replayed",
        Operation::Read(|_, args, _, host| {
            bind(args, [], 0)?;
            Ok(json!(host.commits.was_replayed()))
        }),
    ),
    (
        "read_live_claim",
        Operation::Read(|session, args, _, _| {
            let [id] = bind(args, ["task_id"], 1)?;
            Ok(serde_json::to_value(
                session.read_live_claim(string(id, "task_id")?)?,
            )?)
        }),
    ),
    (
        "read_state_reason",
        Operation::Read(|session, args, _, _| {
            Ok(serde_json::to_value(
                session.read_state_reason(read_item(args)?)?,
            )?)
        }),
    ),
    (
        "get_consumer_checkpoint",
        Operation::Read(|session, args, _, _| {
            let [id] = bind(args, ["consumer_id"], 1)?;
            Ok(serde_json::to_value(
                session.get_consumer_checkpoint(string(id, "consumer_id")?)?,
            )?)
        }),
    ),
    (
        "list_deferred_triggers",
        Operation::Read(|session, args, _, _| list_deferred_triggers(session, args)),
    ),
    vault_operation!(list_revisions, 1, ["item_id", "cursor", "limit"]),
    (
        "apply_batch",
        Operation::Write(|session, args, budget, host| {
            let input = bind_json(args, ["commands", "request_id"], 1, budget)?;
            let key = input["request_id"]
                .as_str()
                .ok_or("request_id must be a str")?;
            if !input["commands"].is_array() {
                return Err("commands must be a list".into());
            }
            host.commits.before_mutation("apply_batch", key)?;
            Ok(serde_json::to_value(session.apply_batch(input)?)?)
        }),
    ),
    vault_operation!(write checkpoint_consumer(CheckpointConsumer), 1, ["consumer_id", "cursor", "expected_cursor", "request_id"]),
    vault_operation!(
        write ingest_trigger(IngestTrigger),
        0,
        [
            "source",
            "episode_key",
            "title",
            "body",
            "source_version",
            "capture_selector",
            "captured_at",
            "source_occurred_at",
            "source_url",
            "is_partial",
            "request_id",
        ]
    ),
    vault_operation!(
        write create_assessment(CreateAssessment),
        0,
        [
            "title",
            "conclusion",
            "body",
            "basis",
            "scope",
            "uncertainty",
            "basis_note",
            "tags",
            "request_id",
        ]
    ),
    vault_operation!(
        write create_policy_item(CreatePolicyItem),
        0,
        ["kind", "title", "instruction", "scope", "request_id",]
    ),
    vault_operation!(
        write update_policy_item(UpdatePolicyItem),
        1,
        ["item_id", "expected_revision", "patch", "request_id",]
    ),
    vault_operation!(
        write ensure_goal(EnsureGoal),
        0,
        [
            "dedupe_key",
            "title",
            "outcome",
            "acceptance_criteria",
            "rationale",
            "trigger_ids",
            "concern_ids",
            "observation_ids",
            "assessment_refs",
            "request_id",
        ]
    ),
    vault_operation!(
        write ensure_task(EnsureTask),
        0,
        [
            "goal_id",
            "dedupe_key",
            "title",
            "action",
            "expected_result",
            "depends_on",
            "required_capabilities",
            "priority",
            "not_before",
            "request_id",
        ]
    ),
    vault_operation!(
        write record_triage(RecordTriage),
        1,
        [
            "trigger_id",
            "expected_revision",
            "disposition",
            "reviewed_observation_ids",
            "rationale",
            "goal_ids",
            "review_after",
            "request_id",
        ]
    ),
    vault_operation!(
        write update_item(UpdateItem),
        1,
        ["item_id", "expected_revision", "patch", "request_id",]
    ),
    vault_operation!(write set_observation_state(SetObservationState), 1, ["item_id", "expected_revision", "state", "request_id"]),
    vault_operation!(
        write set_assessment_state(SetAssessmentState),
        1,
        ["assessment_id", "expected_revision", "state", "reason", "replacement_id", "expected_replacement_revision", "request_id"]
    ),
    vault_operation!(
        write link_items(LinkItems),
        3,
        ["source_id", "relation", "target_id", "expected_revision", "target_revision", "request_id"]
    ),
    vault_operation!(
        list_items,
        0,
        ["kind", "state", "tags", "goal_id", "cursor", "limit",]
    ),
    vault_operation!(changes, 0, ["after", "through", "kinds", "limit"]),
    vault_operation!(peek_next_task, 1, ["capabilities"]),
    vault_operation!(
        write claim_next_task(ClaimNextTask),
        0,
        ["capabilities", "lease_seconds", "request_id",]
    ),
    vault_operation!(
        write complete_task(CompleteTask),
        2,
        [
            "task_id",
            "claim_token",
            "result",
            "observation_ids",
            "assessment_refs",
            "external_refs",
            "request_id",
        ]
    ),
    vault_operation!(write renew_claim(RenewClaim), 2, ["task_id", "claim_token", "lease_seconds", "request_id"]),
    vault_operation!(
        write release_claim(ReleaseClaim),
        2,
        ["task_id", "claim_token", "next_state", "reason", "not_before", "request_id"]
    ),
    vault_operation!(
        write report_attempt_evidence(ReportAttemptEvidence),
        2,
        ["task_id", "attempt_id", "observation", "request_id"]
    ),
    vault_operation!(
        write set_task_state(SetTaskState),
        1,
        ["task_id", "expected_revision", "state", "reason", "revoke_claim", "request_id"]
    ),
    vault_operation!(
        write set_goal_state(SetGoalState),
        1,
        [
            "goal_id",
            "expected_revision",
            "state",
            "reason",
            "request_id",
        ]
    ),
    vault_operation!(
        write finish_goal(FinishGoal),
        1,
        [
            "goal_id",
            "expected_revision",
            "state",
            "evaluation",
            "observation_ids",
            "external_refs",
            "assessment_refs",
            "request_id",
        ]
    ),
    (
        "get_task_context",
        Operation::Read(|session, args, _, host| {
            let (id, max_bytes) = brief_args(args, "task_id")?;
            Ok(host.views(session).get_task_context(id, max_bytes)?)
        }),
    ),
    (
        "get_goal_context",
        Operation::Read(|session, args, _, host| {
            let (id, max_bytes) = brief_args(args, "goal_id")?;
            Ok(host.views(session).get_goal_context(id, max_bytes)?)
        }),
    ),
    (
        "get_assessment_context",
        Operation::Read(|session, args, _, host| {
            let (id, max_bytes) = brief_args(args, "assessment_id")?;
            Ok(host.views(session).get_assessment_context(id, max_bytes)?)
        }),
    ),
];

pub(super) const RUN_PROCEDURE: &str = "context.run_procedure";

pub(super) fn operation_names() -> impl Iterator<Item = &'static str> {
    OPERATIONS.iter().map(|&(name, _)| name)
}

pub(super) fn module() -> MontyObject {
    MontyObject::module(
        "context",
        MontyUuid::from_u128(1),
        operation_names().map(|name| {
            (
                MontyObject::string(name),
                MontyObject::function(format!("context.{name}"), None),
            )
        }),
    )
}

fn describe(session: &VaultSession<'_>, topic: Option<&str>) -> Result<Value, CallError> {
    let Some(topic) = topic else {
        return Ok(json!({
            "operations": operation_names().collect::<Vec<_>>(),
            "api_version": vault::PROCEDURE_API_VERSION,
            "prelude": signatures::PRELUDE,
        }));
    };
    if let Some(signature) = signatures::get(topic) {
        return Ok(json!({"name": topic, "signature": signature.declaration}));
    }
    Ok(serde_json::to_value(
        procedures::read(session, topic, None)?.summary,
    )?)
}

pub(super) fn call(
    session: &VaultSession<'_>,
    host: &Host<'_>,
    name: &str,
    args: &CallArgs,
    diagnostics: &mut HashMap<String, ExecutionError>,
    budget: &mut usize,
) -> Result<(ResumeValue, usize), ExecutionError> {
    let Some(operation) = name.strip_prefix("context.") else {
        return Ok((ResumeValue::NotFound, 0));
    };
    let Some((_, dispatch)) = OPERATIONS.iter().find(|&&(name, _)| name == operation) else {
        return Ok((ResumeValue::NotFound, 0));
    };
    let handler = match *dispatch {
        Operation::Read(handler) | Operation::Text(handler) | Operation::Write(handler) => handler,
        Operation::RunProcedure => unreachable!("procedure dispatch runs a fresh session"),
    };
    let result = signatures::check(operation, args).and_then(|()| {
        let mut value = handler(session, args, *budget, host)?;
        populate_record_payload(session, operation, &mut value)?;
        let bytes = match dispatch {
            Operation::Read(_) => values::encoded_size(&value),
            Operation::Text(_) => value.as_str().expect("text response").len(),
            _ => 0,
        };
        if bytes > *budget {
            return Err(
                limit_error("memory", "host read exceeded the available memory budget").into(),
            );
        }
        if matches!(operation, "read_item" | "peek_next_task") && !value.is_null() {
            let record = record_revision(&value);
            session.register_materialization(
                host.id,
                vault::Materialization {
                    item_id: record.item_id,
                    revision: record.revision.expect("materialized revision"),
                    operation: operation.into(),
                    bytes,
                    line_range: None,
                },
            )?;
        }
        Ok((value, bytes))
    });
    resume(name, result, diagnostics, budget)
}

pub(super) fn os_call(
    session: &VaultSession<'_>,
    host: &Host<'_>,
    name: &str,
    args: &CallArgs,
    diagnostics: &mut HashMap<String, ExecutionError>,
    budget: &mut usize,
) -> Result<(ResumeValue, usize), ExecutionError> {
    let denied = || {
        (
            exception(
                ExcType::PermissionError,
                format!("virtual filesystem denied {name}"),
            ),
            0,
        )
    };
    if name != "Path.read_text" {
        return Ok(denied());
    }
    let Some(MontyNode::Path(path)) = args.arg(0).map(node) else {
        return Ok(denied());
    };
    let result = match host.views(session).read_virtual_text(path) {
        Ok(text) if text.len() > *budget => Err(limit_error(
            "memory",
            "virtual read exceeded the available memory budget",
        )
        .into()),
        Ok(text) => {
            let bytes = text.len();
            Ok((Value::String(text), bytes))
        }
        // Reject paths outside the virtual namespace without delegating to an OS handler.
        Err(ViewError::Vault(VaultError::ValidationError { field: "path" })) => {
            return Ok(denied());
        }
        Err(error) => Err(error.into()),
    };
    resume(name, result, diagnostics, budget)
}

pub(super) fn response(
    name: &str,
    result: Result<Value, CallError>,
    diagnostics: &mut HashMap<String, ExecutionError>,
    budget: &mut usize,
) -> Result<(ResumeValue, usize), ExecutionError> {
    // A procedure result is the guest's own computed value. Its reads have
    // already been accounted for by their host callbacks.
    resume(name, result.map(|value| (value, 0)), diagnostics, budget)
}

fn resume(
    name: &str,
    result: Result<(Value, usize), CallError>,
    diagnostics: &mut HashMap<String, ExecutionError>,
    budget: &mut usize,
) -> Result<(ResumeValue, usize), ExecutionError> {
    let response = match result {
        Ok((value, bytes)) => return Ok((ResumeValue::Return(values::from_json(value)), bytes)),
        Err(CallError::Host(error)) if error.code == "LIMIT_EXCEEDED" => return Err(error),
        Err(CallError::Host(error)) => {
            let diagnostic = json!({
                "code": error.code,
                "message": error.message,
                "details": error.details,
            })
            .to_string();
            // Keep issued diagnostics for errors the guest catches and later
            // re-raises. Charge for the message and the retained error copy.
            if !diagnostics.contains_key(&diagnostic) {
                let bytes = diagnostic
                    .len()
                    .saturating_mul(2)
                    .saturating_add(size_of::<(String, ExecutionError)>());
                *budget = budget.checked_sub(bytes).ok_or_else(|| {
                    limit_error("memory", "vault diagnostics exceeded their memory budget")
                })?;
                diagnostics.insert(diagnostic.clone(), error);
            }
            exception(ExcType::RuntimeError, diagnostic)
        }
        Err(CallError::Argument(message)) => {
            exception(ExcType::TypeError, format!("{name}: {message}"))
        }
    };
    Ok((response, 0))
}

fn exception(kind: ExcType, message: String) -> ResumeValue {
    ResumeValue::Error(MontyException::new(kind, Some(message)))
}

fn read_text(
    session: &VaultSession<'_>,
    args: &CallArgs,
    _: usize,
    host: &Host<'_>,
) -> Result<Value, CallError> {
    let [path, start, end] = bind(args, ["path", "start_line", "end_line"], 3)?;
    let start = start
        .map(|value| usize_arg(value, "start_line"))
        .transpose()?
        .unwrap_or(1);
    let end = match end.map(node) {
        None | Some(MontyNode::None) => None,
        Some(value) => Some(
            usize::try_from(unsigned_integer(value, "end_line")?)
                .map_err(|_| "end_line is too large")?,
        ),
    };
    Ok(Value::String(host.views(session).read_text(
        string(path, "path")?,
        start,
        end,
    )?))
}

fn usize_arg(value: ObjectRef<'_>, name: &str) -> Result<usize, String> {
    usize::try_from(unsigned_integer(node(value), name)?)
        .map_err(|_| format!("{name} is too large"))
}

pub(super) fn procedure_call(
    args: &CallArgs,
    budget: usize,
) -> Result<(String, Map<String, Value>, Option<u64>), CallError> {
    signatures::check("run_procedure", args)?;
    let [alias, data, revision] = bind(args, ["alias", "args", "expected_revision"], 3)?;
    let alias = string(alias, "alias")?;
    let data = data.ok_or("missing required argument 'args'")?;
    if !matches!(node(data), MontyNode::Dict(_)) {
        return Err(VaultError::ValidationError { field: "args" }.into());
    }
    let mut budget = budget;
    let data = argument_json(data, "args", &mut budget)?;
    let Value::Object(data) = data else {
        unreachable!()
    };
    Ok((
        alias.into(),
        data,
        optional_integer(revision, "expected_revision")?,
    ))
}

fn add_observation(args: &CallArgs) -> Result<AddObservation, String> {
    let [
        title,
        body,
        source,
        source_version,
        capture_selector,
        captured_at,
        source_occurred_at,
        source_url,
        is_partial,
        request_id,
    ] = bind(
        args,
        [
            "title",
            "body",
            "source",
            "source_version",
            "capture_selector",
            "captured_at",
            "source_occurred_at",
            "source_url",
            "is_partial",
            "request_id",
        ],
        0,
    )?;
    Ok(AddObservation {
        title: string(title, "title")?.into(),
        body: string(body, "body")?.into(),
        source: source_ref(source)?,
        source_version: optional_string(source_version, "source_version")?,
        capture_selector: match capture_selector {
            None => "full".to_owned(),
            value => string(value, "capture_selector")?.into(),
        },
        captured_at: optional_string(captured_at, "captured_at")?,
        source_occurred_at: optional_string(source_occurred_at, "source_occurred_at")?,
        source_url: optional_string(source_url, "source_url")?,
        is_partial: match is_partial {
            None => false,
            Some(value) => value.as_bool().ok_or("is_partial must be a bool")?,
        },
        request_id: string(request_id, "request_id")?.into(),
    })
}

fn source_ref(source: Option<ObjectRef<'_>>) -> Result<SourceRef, String> {
    let source = source.ok_or("missing required argument 'source'")?;
    let MontyNode::Dict(fields) = node(source) else {
        return Err("source must be a dict".into());
    };
    let names = ["service", "namespace", "object_type", "object_id"];
    let mut values = [None; 4];
    let pairs = fields.iter().map(|&(key, value)| {
        (
            monty_types::unstable::child(source, key),
            monty_types::unstable::child(source, value),
        )
    });
    bind_keywords(pairs, names, &mut values)?;
    let [service, namespace, object_type, object_id] = values;
    Ok(SourceRef {
        service: string(service, "source.service")?.into(),
        namespace: string(namespace, "source.namespace")?.into(),
        object_type: string(object_type, "source.object_type")?.into(),
        object_id: string(object_id, "source.object_id")?.into(),
    })
}

fn read_item(args: &CallArgs) -> Result<ReadItem, String> {
    let [item_id, revision] = bind(args, ["item_id", "revision"], 2)?;
    let revision = optional_integer(revision, "revision")?;
    Ok(ReadItem {
        item_id: string(item_id, "item_id")?.into(),
        revision,
    })
}

fn optional_integer(value: Option<ObjectRef<'_>>, name: &str) -> Result<Option<u64>, String> {
    match value.map(node) {
        None | Some(MontyNode::None) => Ok(None),
        Some(value) => unsigned_integer(value, name).map(Some),
    }
}

fn unsigned_integer(value: &MontyNode, name: &str) -> Result<u64, String> {
    match value {
        MontyNode::Int(value) => u64::try_from(*value).ok(),
        MontyNode::BigInt(value) => u64::try_from(value).ok(),
        _ => None,
    }
    .ok_or_else(|| format!("{name} must be a nonnegative integer representable as u64"))
}

fn brief_args<'a>(args: &'a CallArgs, id_name: &str) -> Result<(&'a str, usize), String> {
    let [item_id, max_bytes] = bind(args, [id_name, "max_bytes"], 2)?;
    let max_bytes = match max_bytes {
        None => 24_000,
        Some(value) => usize::try_from(unsigned_integer(node(value), "max_bytes")?)
            .map_err(|_| "max_bytes is too large")?,
    };
    Ok((string(item_id, id_name)?, max_bytes))
}

fn get_receipt(session: &VaultSession<'_>, args: &CallArgs) -> Result<Value, CallError> {
    let [request_id] = bind(args, ["request_id"], 1)?;
    let mut receipt = session.get_request_receipt(string(request_id, "request_id")?)?;
    if let Some(receipt) = &mut receipt {
        populate_record_payload(session, &receipt.operation, &mut receipt.result)?;
    }
    Ok(serde_json::to_value(receipt)?)
}

fn inbox_args(args: &CallArgs) -> Result<(Option<String>, usize), CallError> {
    let [cursor, limit] = bind(args, ["cursor", "limit"], 0)?;
    Ok((optional_string(cursor, "cursor")?, page_limit(limit)?))
}

fn due_args(args: &CallArgs) -> Result<(Option<i128>, Option<String>, usize), CallError> {
    let [due_at, cursor, limit] = bind(args, ["due_at", "cursor", "limit"], 0)?;
    let due_at = optional_string(due_at, "due_at")?
        .as_deref()
        .map(|text| parse_cutoff(text).ok_or(VaultError::ValidationError { field: "due_at" }))
        .transpose()?;
    Ok((
        due_at,
        optional_string(cursor, "cursor")?,
        page_limit(limit)?,
    ))
}

fn page_limit(limit: Option<ObjectRef<'_>>) -> Result<usize, CallError> {
    let limit = limit
        .map(|value| usize_arg(value, "limit"))
        .transpose()?
        .unwrap_or(50);
    if !(1..=200).contains(&limit) {
        return Err(VaultError::ValidationError { field: "limit" }.into());
    }
    Ok(limit)
}

fn list_deferred_triggers(session: &VaultSession<'_>, args: &CallArgs) -> Result<Value, CallError> {
    let (due_at, cursor, limit) = due_args(args)?;
    Ok(serde_json::to_value(deferred_page(
        session,
        due_at,
        cursor.as_deref(),
        limit,
    )?)?)
}

pub(super) fn deferred_page(
    session: &VaultSession<'_>,
    due_at: Option<i128>,
    cursor: Option<&str>,
    limit: usize,
) -> Result<vault::ItemPage, CallError> {
    let (cutoff, cursor) = match cursor {
        Some(cursor) => {
            let invalid = VaultError::ValidationError { field: "cursor" };
            let (cutoff, cursor) = cursor.split_once(':').ok_or(invalid)?;
            let cutoff = cutoff
                .parse::<i128>()
                .ok()
                .filter(|cutoff| {
                    (i128::from(days_since_epoch(0)) * NANOS_PER_DAY
                        ..i128::from(days_since_epoch(10_000)) * NANOS_PER_DAY)
                        .contains(cutoff)
                })
                .ok_or(VaultError::ValidationError { field: "cursor" })?;
            if due_at.is_some_and(|due_at| due_at != cutoff) {
                return Err(VaultError::ValidationError { field: "cursor" }.into());
            }
            (cutoff, Some(cursor.to_owned()))
        }
        None => (due_at.unwrap_or_else(now_nanos), None),
    };
    let magnitude = cutoff.unsigned_abs();
    let elapsed = Duration::new(
        (magnitude / 1_000_000_000) as u64,
        (magnitude % 1_000_000_000) as u32,
    );
    let mut page = session.list_deferred_triggers(ListDeferredTriggers {
        due_at: if cutoff < 0 {
            UNIX_EPOCH - elapsed
        } else {
            UNIX_EPOCH + elapsed
        },
        cursor,
        limit,
    })?;
    // Keep the vault's cursor opaque and carry the cutoff across invocations.
    if let Some(next) = &mut page.next_cursor {
        *next = format!("{cutoff}:{next}");
    }
    Ok(page)
}

const NANOS_PER_DAY: i128 = 86_400_000_000_000;
const NANOS_PER_SECOND: i128 = 1_000_000_000;

fn now_nanos() -> i128 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_nanos() as i128,
        Err(error) => -(error.duration().as_nanos() as i128),
    }
}

fn parse_cutoff(text: &str) -> Option<i128> {
    let text = text
        .strip_suffix(['Z', 'z'])
        .or_else(|| text.strip_suffix("+00:00"))
        .or_else(|| text.strip_suffix("-00:00"))?;
    let (whole, fraction) = text.split_once('.').unwrap_or((text, "0"));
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
        n1,
        n2,
        b':',
        s1,
        s2,
    ] = *whole.as_bytes()
    else {
        return None;
    };
    let pair = |first: u8, second: u8| {
        (first.is_ascii_digit() && second.is_ascii_digit())
            .then(|| i64::from((first - b'0') * 10 + second - b'0'))
    };
    let year = pair(y1, y2)? * 100 + pair(y3, y4)?;
    let month = usize::try_from(pair(m1, m2)?.checked_sub(1)?).ok()?;
    let day = pair(d1, d2)?;
    let hour = pair(h1, h2)?;
    let minute = pair(n1, n2)?;
    let second = pair(s1, s2)?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = [
        31,
        28 + i64::from(leap),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(1..=*month_days.get(month)?).contains(&day)
        || hour >= 24
        || minute >= 60
        || second >= 60
        || fraction.is_empty()
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    // Match the nanosecond precision of the vault's SystemTime cutoff.
    let nanos = fraction
        .bytes()
        .chain(std::iter::repeat(b'0'))
        .take(9)
        .fold(0i128, |nanos, digit| nanos * 10 + i128::from(digit - b'0'));
    let days = days_since_epoch(year) + month_days[..month].iter().sum::<i64>() + day - 1;
    Some(
        i128::from(days) * NANOS_PER_DAY
            + i128::from(hour * 3600 + minute * 60 + second) * NANOS_PER_SECOND
            + nanos,
    )
}

fn days_since_epoch(year: i64) -> i64 {
    fn days_before_year(year: i64) -> i64 {
        let previous = year - 1;
        365 * year + previous.div_euclid(4) - previous.div_euclid(100) + previous.div_euclid(400)
    }
    days_before_year(year) - days_before_year(1970)
}

fn populate_record_payload(
    session: &VaultSession<'_>,
    operation: &str,
    result: &mut Value,
) -> Result<(), CallError> {
    // Visit only the operation's record slots. Results and artifact references
    // can contain arbitrary JSON that happens to look like a record.
    let record = match operation {
        "read_item" | "peek_next_task" => Some(result),
        "ensure_goal" | "ensure_task" | "update_item" | "set_goal_state" | "finish_goal"
        | "release_claim" | "set_task_state" | "link_items" => result.get_mut("item"),
        "claim_next_task" | "complete_task" => result.get_mut("task"),
        "apply_batch" => {
            if let Some(results) = result["results"].as_array_mut() {
                for child in results {
                    populate_batch_record(session, child)?;
                }
            }
            if let Some(aliases) = result["aliases"].as_object_mut() {
                for child in aliases.values_mut() {
                    populate_batch_record(session, child)?;
                }
            }
            None
        }
        _ => None,
    };
    if let Some(record) = record {
        populate_record(session, record)?;
    }
    Ok(())
}

fn populate_batch_record(session: &VaultSession<'_>, result: &mut Value) -> Result<(), CallError> {
    for slot in ["item", "task"] {
        if let Some(record) = result.get_mut(slot) {
            populate_record(session, record)?;
        }
    }
    Ok(())
}

fn populate_record(session: &VaultSession<'_>, record: &mut Value) -> Result<(), CallError> {
    match record["kind"].as_str() {
        Some("task") => {
            let execution = session.read_task_execution(record_revision(record))?;
            record["payload"]["claim_summary"] = serde_json::to_value(execution.claim_summary)?;
            record["payload"]["result"] = serde_json::to_value(execution.result)?;
        }
        Some("goal") => {
            let resolution = session.read_goal_resolution(record_revision(record))?;
            record["payload"]["resolution"] = serde_json::to_value(resolution)?;
        }
        _ => {}
    }
    Ok(())
}

fn record_revision(record: &Value) -> ReadItem {
    ReadItem {
        item_id: record["id"]
            .as_str()
            .expect("vault record has an ID")
            .into(),
        revision: Some(
            record["revision"]
                .as_u64()
                .expect("vault record has a revision"),
        ),
    }
}

fn bind_json<const N: usize>(
    args: &CallArgs,
    names: [&str; N],
    positional: usize,
    mut budget: usize,
) -> Result<Value, CallError> {
    let fields = bind(args, names, positional)?;
    let mut input = Map::new();
    for (name, value) in names.into_iter().zip(fields) {
        let Some(value) = value else {
            if name == "expected_cursor" {
                return Err("missing required argument 'expected_cursor'".into());
            }
            continue;
        };
        let value = argument_json(value, name, &mut budget)?;
        match (name, &value) {
            ("source", Value::Object(source)) => {
                if let Some(key) = source.keys().find(|key| {
                    !["service", "namespace", "object_type", "object_id"].contains(&key.as_str())
                }) {
                    return Err(format!("unexpected source field '{key}'").into());
                }
            }
            ("source", _) => return Err("source must be a dict".to_owned().into()),
            ("basis" | "assessment_refs", Value::Array(items))
                if items.iter().any(|item| !item.is_object()) =>
            {
                return Err(format!("{name} entries must be dicts").into());
            }
            _ => {}
        }
        input.insert(name.into(), value);
    }
    Ok(Value::Object(input))
}

fn argument_json(value: ObjectRef<'_>, name: &str, budget: &mut usize) -> Result<Value, CallError> {
    values::argument_to_json(value, budget).map_err(|error| {
        if error.code == "LIMIT_EXCEEDED" {
            CallError::Host(error)
        } else {
            CallError::Argument(format!("{name}: {}", error.message))
        }
    })
}

fn bind<'a, const N: usize>(
    args: &'a CallArgs,
    names: [&str; N],
    positional: usize,
) -> Result<[Option<ObjectRef<'a>>; N], String> {
    if args.args().len() > positional {
        return Err(format!(
            "expected at most {positional} positional arguments"
        ));
    }
    let mut values = [None; N];
    for (slot, value) in values.iter_mut().zip(args.args()) {
        *slot = Some(value);
    }
    bind_keywords(args.kwargs(), names, &mut values)?;
    Ok(values)
}

fn bind_keywords<'a, const N: usize>(
    pairs: impl Iterator<Item = (ObjectRef<'a>, ObjectRef<'a>)>,
    names: [&str; N],
    values: &mut [Option<ObjectRef<'a>>; N],
) -> Result<(), String> {
    for (key, value) in pairs {
        let key = key.as_str().ok_or("argument names must be strings")?;
        let index = names
            .iter()
            .position(|name| *name == key)
            .ok_or_else(|| format!("unexpected argument '{key}'"))?;
        if values[index].replace(value).is_some() {
            return Err(format!("duplicate argument '{key}'"));
        }
    }
    Ok(())
}

fn string<'a>(value: Option<ObjectRef<'a>>, name: &str) -> Result<&'a str, String> {
    value
        .ok_or_else(|| format!("missing required argument '{name}'"))?
        .as_str()
        .ok_or_else(|| format!("{name} must be a str"))
}

fn optional_string(value: Option<ObjectRef<'_>>, name: &str) -> Result<Option<String>, String> {
    match value.map(node) {
        None | Some(MontyNode::None) => Ok(None),
        _ => string(value, name).map(|text| Some(text.to_owned())),
    }
}

pub(super) enum CallError {
    Argument(String),
    Host(ExecutionError),
}

impl From<String> for CallError {
    fn from(message: String) -> Self {
        Self::Argument(message)
    }
}

impl From<&str> for CallError {
    fn from(message: &str) -> Self {
        Self::Argument(message.into())
    }
}

impl From<ExecutionError> for CallError {
    fn from(error: ExecutionError) -> Self {
        Self::Host(error)
    }
}

impl From<serde_json::Error> for CallError {
    fn from(error: serde_json::Error) -> Self {
        Self::Host(failure("RESULT_NOT_SERIALIZABLE", error.to_string()))
    }
}

impl From<VaultError> for CallError {
    fn from(error: VaultError) -> Self {
        Self::Host(vault_error(error))
    }
}

impl From<ViewError> for CallError {
    fn from(error: ViewError) -> Self {
        Self::Host(match error {
            ViewError::Vault(error) => vault_error(error),
            ViewError::BudgetExceeded {
                ref item_id,
                max_bytes,
                minimum_required_bytes,
            } => structured_error(
                "BRIEF_BUDGET_EXCEEDED",
                error.to_string(),
                json!({
                    "item_id": item_id,
                    "max_bytes": max_bytes,
                    "minimum_required_bytes": minimum_required_bytes,
                }),
            ),
            ViewError::TextLimitExceeded {
                ref path,
                max_bytes,
            } => structured_error(
                "TEXT_LIMIT_EXCEEDED",
                error.to_string(),
                json!({"path": path, "max_bytes": max_bytes}),
            ),
            _ => failure("VIEW_ERROR", "view lookup failed"),
        })
    }
}

pub(super) fn vault_error(error: VaultError) -> ExecutionError {
    let (code, details) = match &error {
        VaultError::MissingVault => ("NOT_FOUND", json!({})),
        VaultError::MissingItem { item_id } => ("NOT_FOUND", json!({ "item_id": item_id })),
        VaultError::MissingRevision { item_id, revision } => (
            "NOT_FOUND",
            json!({ "item_id": item_id, "revision": revision }),
        ),
        VaultError::RevisionConflict {
            item_id,
            expected_revision,
            current_revision,
        } => (
            "REVISION_CONFLICT",
            json!({ "item_id": item_id, "expected_revision": expected_revision,
                    "current_revision": current_revision }),
        ),
        VaultError::LeaseExpired { task_id } => ("LEASE_EXPIRED", json!({ "task_id": task_id })),
        VaultError::ClaimReplaced { task_id } => ("CLAIM_REPLACED", json!({ "task_id": task_id })),
        VaultError::GoalHasOpenTasks { goal_id } => {
            ("GOAL_HAS_OPEN_TASKS", json!({ "goal_id": goal_id }))
        }
        VaultError::ValidationError { field } => ("VALIDATION_ERROR", json!({ "field": field })),
        VaultError::CapabilityDenied { operation } => {
            ("CAPABILITY_DENIED", json!({ "operation": operation }))
        }
        VaultError::SourceVersionConflict { item_id } => {
            ("SOURCE_VERSION_CONFLICT", json!({ "item_id": item_id }))
        }
        VaultError::IdempotencyConflict { request_id } => {
            ("IDEMPOTENCY_CONFLICT", json!({ "request_id": request_id }))
        }
        VaultError::Busy => ("BUSY", json!({})),
        VaultError::DeadlineExceeded => return limit_error("time", error.to_string()),
        VaultError::CheckpointConflict {
            consumer_id,
            expected_cursor,
            current_cursor,
        } => (
            "CHECKPOINT_CONFLICT",
            json!({ "consumer_id": consumer_id, "expected_cursor": expected_cursor, "current_cursor": current_cursor }),
        ),
        VaultError::Storage(_) => return failure("STORAGE_ERROR", "vault storage error"),
        _ => return failure("VAULT_ERROR", "vault operation failed"),
    };
    structured_error(code, error.to_string(), details)
}

pub(super) fn structured_error(
    code: &'static str,
    message: String,
    details: Value,
) -> ExecutionError {
    let Value::Object(details) = details else {
        unreachable!("host error details are objects");
    };
    ExecutionError {
        details,
        ..failure(code, message)
    }
}
