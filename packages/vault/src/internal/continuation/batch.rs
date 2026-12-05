use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

use super::{feed, records};
use crate::internal::{requests::Write, storage_error};
use crate::planner::{self, cursor_prefix, mutate_with_clock};
use crate::{
    BatchResult, Mode, VaultError, VaultSession, evidence, goal_state, observation, work_service,
};

const MAX_COMMANDS: usize = 100;
const MAX_ENVELOPE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    request_id: String,
    commands: Vec<Command>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    op: Operation,
    #[serde(rename = "as", default, deserialize_with = "present_alias")]
    alias: Option<String>,
    args: Map<String, Value>,
}

fn present_alias<'de, D: Deserializer<'de>>(decoder: D) -> Result<Option<String>, D::Error> {
    String::deserialize(decoder).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Operation {
    AddObservation,
    SetObservationState,
    EnsureGoal,
    EnsureTask,
    RecordTriage,
    RecordCheck,
    UpdateItem,
    LinkItems,
    SetTaskState,
    SetGoalState,
    FinishGoal,
    CompleteTask,
    CheckpointConsumer,
    CreateAssessment,
    SetAssessmentState,
}

pub(crate) fn apply_batch(
    session: &VaultSession<'_>,
    envelope: Value,
    clock: &dyn Fn() -> SystemTime,
) -> Result<BatchResult, VaultError> {
    if session.mode == Mode::Read {
        return Err(VaultError::CapabilityDenied {
            operation: "apply_batch",
        });
    }
    if serde_json::to_vec(&envelope).map_err(storage_error)?.len() > MAX_ENVELOPE_BYTES {
        return Err(VaultError::ValidationError { field: "batch" });
    }
    let parsed = Envelope::deserialize(&envelope)
        .map_err(|_| VaultError::ValidationError { field: "batch" })?;
    validate_commands(&parsed.commands)?;
    let prefix = cursor_prefix(session, "changes");
    mutate_with_clock(
        session,
        "apply_batch",
        &parsed.request_id,
        &envelope,
        clock,
        |write| {
            let mut results = Vec::with_capacity(parsed.commands.len());
            let mut aliases = HashMap::new();
            for command in parsed.commands {
                let args = resolve(command.args, &aliases, &results)?;
                let result = command.op.apply(write, args, &prefix)?;
                if let Some(alias) = command.alias {
                    aliases.insert(alias, results.len());
                }
                results.push(result);
            }
            let aliases = aliases
                .into_iter()
                .map(|(alias, index)| (alias, results[index].clone()))
                .collect();
            Ok(BatchResult { results, aliases })
        },
    )
}

impl Operation {
    fn apply(
        self,
        write: &Write<'_, '_>,
        args: Map<String, Value>,
        cursor_prefix: &str,
    ) -> Result<Value, VaultError> {
        // Use the same transaction-level handlers as direct calls. The outer request
        // owns authorization, replay and commit for every child.
        match self {
            Self::AddObservation => {
                let capture = observation::decode_capture(args, "args")?;
                serde_json::to_value(observation::apply_capture(write, capture)?)
                    .map_err(storage_error)
            }
            Self::SetObservationState => apply(write, args, records::apply_set_observation_state),
            Self::EnsureGoal => apply(write, args, planner::apply_ensure_goal),
            Self::EnsureTask => apply(write, args, planner::apply_ensure_task),
            Self::RecordTriage => apply(write, args, planner::apply_record_triage),
            Self::RecordCheck => apply(write, args, evidence::apply_record_check),
            Self::UpdateItem => apply(write, args, planner::apply_update_item),
            Self::LinkItems => apply(write, args, records::apply_link_items),
            Self::SetTaskState => apply(write, args, work_service::apply_set_task_state),
            Self::SetGoalState => apply(write, args, goal_state::apply_set_goal_state),
            Self::FinishGoal => apply(write, args, work_service::apply_finish_goal),
            Self::CompleteTask => apply(write, args, work_service::apply_complete_task),
            Self::CheckpointConsumer => apply(write, args, |write, args| {
                feed::apply_checkpoint_consumer(write, args, cursor_prefix)
            }),
            Self::CreateAssessment => apply(write, args, planner::apply_create_assessment),
            Self::SetAssessmentState => apply(write, args, records::apply_set_assessment_state),
        }
    }
}

fn apply<A: DeserializeOwned, R: Serialize>(
    write: &Write<'_, '_>,
    args: Map<String, Value>,
    operation: impl FnOnce(&Write<'_, '_>, &A) -> Result<R, VaultError>,
) -> Result<Value, VaultError> {
    serde_json::to_value(operation(write, &decode(args)?)?).map_err(storage_error)
}

fn decode<T: DeserializeOwned>(mut args: Map<String, Value>) -> Result<T, VaultError> {
    // The retained direct-call types include a request ID. These handlers use only
    // the operation arguments, and the batch must never accept a supplied child ID.
    reject_child_id(&args)?;
    args.insert("request_id".into(), Value::String(String::new()));
    serde_json::from_value(Value::Object(args))
        .map_err(|_| VaultError::ValidationError { field: "args" })
}

fn reject_child_id(args: &Map<String, Value>) -> Result<(), VaultError> {
    if args.contains_key("request_id") {
        return Err(VaultError::ValidationError {
            field: "request_id",
        });
    }
    Ok(())
}

fn validate_commands(commands: &[Command]) -> Result<(), VaultError> {
    if !(1..=MAX_COMMANDS).contains(&commands.len()) {
        return Err(VaultError::ValidationError { field: "commands" });
    }
    let mut aliases = HashSet::new();
    for command in commands {
        reject_child_id(&command.args)?;
        if let Some(path) = reference(&command.args)? {
            validate_reference(path, &aliases)?;
        } else {
            let mut pending: Vec<_> = command.args.values().collect();
            while let Some(value) = pending.pop() {
                match value {
                    Value::Object(fields) => match reference(fields)? {
                        Some(path) => validate_reference(path, &aliases)?,
                        None => pending.extend(fields.values()),
                    },
                    Value::Array(values) => pending.extend(values),
                    _ => {}
                }
            }
        }
        if let Some(alias) = command.alias.as_deref()
            && (!valid_alias(alias) || !aliases.insert(alias))
        {
            return Err(VaultError::ValidationError { field: "as" });
        }
    }
    Ok(())
}

fn valid_alias(alias: &str) -> bool {
    let mut bytes = alias.bytes();
    bytes.next().is_some_and(|byte| byte.is_ascii_lowercase())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn valid_field(field: &str) -> bool {
    let mut bytes = field.bytes();
    bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn reference(fields: &Map<String, Value>) -> Result<Option<&str>, VaultError> {
    match fields.get("$ref") {
        None => Ok(None),
        Some(Value::String(path)) if fields.len() == 1 => Ok(Some(path)),
        Some(_) => Err(invalid_reference()),
    }
}

fn validate_reference(path: &str, aliases: &HashSet<&str>) -> Result<(), VaultError> {
    let (alias, fields) = path.split_once('.').ok_or_else(invalid_reference)?;
    if aliases.contains(alias) && fields.split('.').all(valid_field) {
        Ok(())
    } else {
        Err(invalid_reference())
    }
}

fn resolve(
    args: Map<String, Value>,
    aliases: &HashMap<String, usize>,
    results: &[Value],
) -> Result<Map<String, Value>, VaultError> {
    let mut args = Value::Object(args);
    let mut pending = vec![&mut args];
    while let Some(value) = pending.pop() {
        if let Some(path) = value.as_object().map(reference).transpose()?.flatten() {
            let (alias, fields) = path.split_once('.').ok_or_else(invalid_reference)?;
            let index = aliases.get(alias).ok_or_else(invalid_reference)?;
            let mut selected = &results[*index];
            for field in fields.split('.') {
                selected = selected.get(field).ok_or_else(invalid_reference)?;
            }
            *value = selected.clone();
            continue;
        }
        match value {
            Value::Object(fields) => pending.extend(fields.values_mut()),
            Value::Array(values) => pending.extend(values),
            _ => {}
        }
    }
    let Value::Object(args) = args else {
        return Err(VaultError::ValidationError { field: "args" });
    };
    Ok(args)
}

fn invalid_reference() -> VaultError {
    VaultError::ValidationError { field: "$ref" }
}
