use std::collections::HashMap;

use monty_pool::ResumeValue;
use monty_types::unstable::{MontyNode, node};
use monty_types::{CallArgs, ExcType, MontyException, MontyObject, MontyUuid, ObjectRef};
use serde_json::{Value, json};
use vault::{AddObservation, SourceRef, VaultError, VaultSession};

use super::{failure, limit_error, values};
use crate::ExecutionError;

const OPERATIONS: [&str; 3] = ["add_observation", "read_item", "get_receipt"];

pub(super) fn module() -> MontyObject {
    MontyObject::module(
        "context",
        MontyUuid::from_u128(1),
        OPERATIONS.map(|name| {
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
    let result = match name {
        "context.add_observation" => add_observation(args)
            .map(|input| session.add_observation(input).map(serde_json::to_value)),
        "context.read_item" => read_item(args).map(|(item_id, revision)| {
            session
                .read_item(item_id, revision)
                .map(serde_json::to_value)
        }),
        "context.get_receipt" => get_receipt(args)
            .map(|request_id| session.get_receipt(request_id).map(serde_json::to_value)),
        _ => return Ok(ResumeValue::NotFound),
    };
    let response = match result {
        Ok(Ok(Ok(value))) => ResumeValue::Return(values::from_json(value)),
        Ok(Err(error)) => {
            let error = vault_error(error);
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
        Err(message) => exception(ExcType::TypeError, format!("{name}: {message}")),
        Ok(Ok(Err(error))) => exception(ExcType::RuntimeError, error.to_string()),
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

fn read_item(args: &CallArgs) -> Result<(&str, Option<u64>), String> {
    let [item_id, revision] = bind(args, ["item_id", "revision"], 2)?;
    let revision = match revision.map(node) {
        None | Some(MontyNode::None) => None,
        Some(MontyNode::Int(value)) => Some(u64::try_from(*value).map_err(|_| invalid_revision())?),
        Some(MontyNode::BigInt(value)) => {
            Some(u64::try_from(value).map_err(|_| invalid_revision())?)
        }
        _ => return Err(invalid_revision()),
    };
    Ok((string(item_id, "item_id")?, revision))
}

fn invalid_revision() -> String {
    "revision must be a nonnegative integer representable as u64 or None".into()
}

fn get_receipt(args: &CallArgs) -> Result<&str, String> {
    let [request_id] = bind(args, ["request_id"], 1)?;
    string(request_id, "request_id")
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

fn vault_error(error: VaultError) -> ExecutionError {
    let (code, details) = match &error {
        VaultError::MissingVault => ("NOT_FOUND", json!({})),
        VaultError::MissingItem { item_id } => ("NOT_FOUND", json!({ "item_id": item_id })),
        VaultError::MissingRevision { item_id, revision } => (
            "NOT_FOUND",
            json!({ "item_id": item_id, "revision": revision }),
        ),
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
    let Value::Object(details) = details else {
        unreachable!("vault error details are objects");
    };
    ExecutionError {
        details,
        ..failure(code, error.to_string())
    }
}
