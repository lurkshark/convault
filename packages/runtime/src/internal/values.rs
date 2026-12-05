use monty_types::unstable::{
    MontyGraph, MontyNode, NodeId, PushValue, child, node, object_from_graph,
};
use monty_types::{MontyObject, ObjectRef};
use serde_json::{Map, Number, Value};

use super::{failure, limit_error};
use crate::ExecutionError;

// Bound traversal and drop depth for the host-owned JSON tree.
const MAX_JSON_DEPTH: usize = 512;
// Vault JSON is read back by serde_json with its default recursion limit.
// Leave room for the record and receipt result envelopes around an argument.
const MAX_ARGUMENT_JSON_DEPTH: usize = 124;

pub(super) fn from_json(value: Value) -> MontyObject {
    let mut graph = MontyGraph::new();
    let root = push_json(value, &mut graph);
    object_from_graph(graph, root).expect("JSON conversion produces a valid root")
}

fn push_json(value: Value, graph: &mut MontyGraph) -> NodeId {
    let node = match value {
        Value::Null => MontyNode::None,
        Value::Bool(value) => MontyNode::Bool(value),
        Value::Number(value) => {
            if let Some(value) = value.as_i64() {
                MontyNode::Int(value)
            } else if let Some(value) = value.as_u64() {
                return value.push_into(graph);
            } else {
                MontyNode::Float(value.as_f64().expect("JSON number is finite"))
            }
        }
        Value::String(value) => MontyNode::String(value),
        Value::Array(values) => MontyNode::List(
            values
                .into_iter()
                .map(|value| push_json(value, graph))
                .collect(),
        ),
        Value::Object(values) => MontyNode::Dict(
            values
                .into_iter()
                .map(|(key, value)| {
                    let key = graph.push(MontyNode::String(key));
                    (key, push_json(value, graph))
                })
                .collect(),
        ),
    };
    graph.push(node)
}

pub(super) fn to_json(value: ObjectRef<'_>, mut budget: usize) -> Result<Value, ExecutionError> {
    convert(value, &mut budget, MAX_JSON_DEPTH)
}

pub(super) fn argument_to_json(
    value: ObjectRef<'_>,
    budget: &mut usize,
) -> Result<Value, ExecutionError> {
    convert(value, budget, MAX_ARGUMENT_JSON_DEPTH)
}

fn convert(
    value: ObjectRef<'_>,
    budget: &mut usize,
    depth: usize,
) -> Result<Value, ExecutionError> {
    if depth == 0 {
        return Err(failure(
            "RESULT_NOT_SERIALIZABLE",
            "guest result JSON is nested too deeply",
        ));
    }
    // The wire graph shares repeated nodes. Charge for each occurrence in the
    // JSON tree so a small guest value cannot expand without bound in the host.
    charge(budget, size_of::<Value>())?;
    match node(value) {
        MontyNode::None => Ok(Value::Null),
        MontyNode::Bool(value) => Ok(Value::Bool(*value)),
        MontyNode::Int(value) => Ok(Value::from(*value)),
        MontyNode::BigInt(value) => {
            if let Ok(value) = i64::try_from(value) {
                Ok(Value::from(value))
            } else {
                u64::try_from(value).map(Value::from).map_err(|_| {
                    failure(
                        "RESULT_NOT_SERIALIZABLE",
                        "guest integer is outside the JSON number range",
                    )
                })
            }
        }
        MontyNode::Float(value) => Number::from_f64(*value)
            .map(Value::Number)
            .ok_or_else(|| failure("RESULT_NOT_SERIALIZABLE", "guest float is not finite")),
        MontyNode::String(value) => {
            charge(budget, value.len())?;
            Ok(Value::String(value.clone()))
        }
        MontyNode::List(items) => {
            let mut values = Vec::new();
            for &item in items {
                values.push(convert(child(value, item), budget, depth - 1)?);
            }
            Ok(Value::Array(values))
        }
        MontyNode::Dict(pairs) => {
            let mut values = Map::new();
            for &(key, item) in pairs {
                let key = child(value, key);
                let key = key.as_str().ok_or_else(|| {
                    failure(
                        "RESULT_NOT_SERIALIZABLE",
                        "guest dict keys must be strings for a JSON result",
                    )
                })?;
                charge(budget, size_of::<String>() + key.len())?;
                values.insert(
                    key.to_owned(),
                    convert(child(value, item), budget, depth - 1)?,
                );
            }
            Ok(Value::Object(values))
        }
        _ => Err(failure(
            "RESULT_NOT_SERIALIZABLE",
            format!(
                "guest result contains a value of type {} without a JSON representation",
                value.type_name()
            ),
        )),
    }
}

fn charge(budget: &mut usize, bytes: usize) -> Result<(), ExecutionError> {
    *budget = budget
        .checked_sub(bytes)
        .ok_or_else(|| limit_error("memory", "guest JSON result exceeded its memory budget"))?;
    Ok(())
}
