use std::collections::HashMap;

use monty_pool::ResumeValue;
use monty_types::unstable::{MontyNode, node};
use monty_types::{CallArgs, ExcType, MontyException, MontyObject, MontyUuid, ObjectRef};
use serde_json::{Map, Value, json};
use vault::{AddObservation, ReadItem, SourceRef, VaultError, VaultSession};
use views::ViewError;

use super::{failure, limit_error, values};
use crate::ExecutionError;

type Operation = fn(&VaultSession<'_>, &CallArgs, usize) -> Result<Value, CallError>;

// Use the retained vault request types for field validation and defaults.
macro_rules! vault_operation {
    ($method:ident, $positional:literal, [$($name:literal),* $(,)?]) => {
        (stringify!($method), |session, args, budget| {
            let input = bind_json(args, [$($name),*], $positional, budget)?;
            let input = serde_json::from_value(input).map_err(|error| error.to_string())?;
            Ok(serde_json::to_value(session.$method(input)?)?)
        })
    };
}

const OPERATIONS: &[(&str, Operation)] = &[
    ("add_observation", |session, args, _| {
        Ok(serde_json::to_value(
            session.add_observation(add_observation(args)?)?,
        )?)
    }),
    ("read_item", |session, args, _| {
        Ok(serde_json::to_value(
            session.read_record(read_item(args)?)?,
        )?)
    }),
    ("get_receipt", |session, args, _| get_receipt(session, args)),
    vault_operation!(
        ingest_trigger,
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
        create_assessment,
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
        create_policy_item,
        0,
        ["kind", "title", "instruction", "scope", "request_id",]
    ),
    vault_operation!(
        update_policy_item,
        1,
        ["item_id", "expected_revision", "patch", "request_id",]
    ),
    vault_operation!(
        ensure_goal,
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
        ensure_task,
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
        record_triage,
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
        update_item,
        1,
        ["item_id", "expected_revision", "patch", "request_id",]
    ),
    vault_operation!(
        list_items,
        0,
        ["kind", "state", "tags", "goal_id", "cursor", "limit",]
    ),
    vault_operation!(changes, 0, ["after", "through", "kinds", "limit"]),
    vault_operation!(peek_next_task, 1, ["capabilities"]),
    vault_operation!(
        claim_next_task,
        0,
        ["capabilities", "lease_seconds", "request_id",]
    ),
    vault_operation!(
        complete_task,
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
    vault_operation!(
        set_goal_state,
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
        finish_goal,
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
    ("get_task_context", |session, args, _| {
        let (id, max_bytes) = brief_args(args, "task_id")?;
        Ok(views::get_task_context(session, id, max_bytes)?)
    }),
    ("get_goal_context", |session, args, _| {
        let (id, max_bytes) = brief_args(args, "goal_id")?;
        Ok(views::get_goal_context(session, id, max_bytes)?)
    }),
    ("get_assessment_context", |session, args, _| {
        let (id, max_bytes) = brief_args(args, "assessment_id")?;
        Ok(views::get_assessment_context(session, id, max_bytes)?)
    }),
];

pub(super) fn module() -> MontyObject {
    MontyObject::module(
        "context",
        MontyUuid::from_u128(1),
        OPERATIONS.iter().map(|&(name, _)| {
            (
                MontyObject::string(name),
                MontyObject::function(format!("context.{name}"), None),
            )
        }),
    )
}

pub(super) fn call(
    session: &VaultSession<'_>,
    name: &str,
    args: &CallArgs,
    diagnostics: &mut HashMap<String, ExecutionError>,
    budget: &mut usize,
) -> Result<ResumeValue, ExecutionError> {
    let Some(operation) = name.strip_prefix("context.") else {
        return Ok(ResumeValue::NotFound);
    };
    let Some(&(_, handler)) = OPERATIONS.iter().find(|&&(name, _)| name == operation) else {
        return Ok(ResumeValue::NotFound);
    };
    let result = handler(session, args, *budget).and_then(|mut value| {
        populate_record_payload(session, operation, &mut value)?;
        Ok(value)
    });
    let response = match result {
        Ok(value) => ResumeValue::Return(values::from_json(value)),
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
    Ok(response)
}

fn exception(kind: ExcType, message: String) -> ResumeValue {
    ResumeValue::Error(MontyException::new(kind, Some(message)))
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
    let revision = match revision.map(node) {
        None | Some(MontyNode::None) => None,
        Some(value) => Some(unsigned_integer(value, "revision")?),
    };
    Ok(ReadItem {
        item_id: string(item_id, "item_id")?.into(),
        revision,
    })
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

fn populate_record_payload(
    session: &VaultSession<'_>,
    operation: &str,
    result: &mut Value,
) -> Result<(), CallError> {
    // Visit only the operation's record slots. Results and artifact references
    // can contain arbitrary JSON that happens to look like a record.
    let record = match operation {
        "read_item" | "peek_next_task" => Some(result),
        "ensure_goal" | "ensure_task" | "update_item" | "set_goal_state" | "finish_goal" => {
            result.get_mut("item")
        }
        "claim_next_task" | "complete_task" => result.get_mut("task"),
        _ => None,
    };
    let Some(record) = record else { return Ok(()) };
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
        let Some(value) = value else { continue };
        let value = values::argument_to_json(value, &mut budget).map_err(|error| {
            if error.code == "LIMIT_EXCEEDED" {
                CallError::Host(error)
            } else {
                CallError::Argument(format!("{name}: {}", error.message))
            }
        })?;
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

enum CallError {
    Argument(String),
    Host(ExecutionError),
}

impl From<String> for CallError {
    fn from(message: String) -> Self {
        Self::Argument(message)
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
            _ => failure("VIEW_ERROR", "brief lookup failed"),
        })
    }
}

fn vault_error(error: VaultError) -> ExecutionError {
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
        VaultError::Storage(_) => return failure("STORAGE_ERROR", "vault storage error"),
        _ => return failure("VAULT_ERROR", "vault operation failed"),
    };
    structured_error(code, error.to_string(), details)
}

fn structured_error(code: &'static str, message: String, details: Value) -> ExecutionError {
    let Value::Object(details) = details else {
        unreachable!("host error details are objects");
    };
    ExecutionError {
        details,
        ..failure(code, message)
    }
}
