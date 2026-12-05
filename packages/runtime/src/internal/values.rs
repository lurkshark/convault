use monty_types::unstable::{
    MontyGraph, MontyNode, NodeId, PushValue, child, node, object_from_graph,
};
use monty_types::{MontyObject, ObjectRef};
use serde_json::{Map, Number, Value};

use super::{failure, limit_error};
use crate::ExecutionError;

const MAX_RESULT_JSON_DEPTH: usize = 32;
const MAX_RESULT_JSON_BYTES: usize = 256 * 1024;
// Vault JSON is read back by serde_json with its default recursion limit.
// Leave room for the record and receipt result envelopes around an argument.
const MAX_ARGUMENT_JSON_DEPTH: usize = 123;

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

pub(super) fn encoded_size(value: &Value) -> usize {
    let mut bytes = JsonBytes(usize::MAX);
    serde_json::to_writer(&mut bytes, value).expect("JSON values can be encoded");
    usize::MAX - bytes.0
}

pub(super) fn to_json(
    value: ObjectRef<'_>,
    mut budget: usize,
) -> Result<(Value, usize), ExecutionError> {
    let mut budget = JsonBudget {
        memory: &mut budget,
        encoded: Some(JsonBytes(MAX_RESULT_JSON_BYTES)),
    };
    let value = convert(value, &mut budget, MAX_RESULT_JSON_DEPTH)?;
    let remaining = budget
        .encoded
        .expect("result conversion uses a size budget")
        .0;
    Ok((value, MAX_RESULT_JSON_BYTES - remaining))
}

pub(super) fn argument_to_json(
    value: ObjectRef<'_>,
    budget: &mut usize,
) -> Result<Value, ExecutionError> {
    let mut budget = JsonBudget {
        memory: budget,
        encoded: None,
    };
    convert(value, &mut budget, MAX_ARGUMENT_JSON_DEPTH)
}

fn convert(
    value: ObjectRef<'_>,
    budget: &mut JsonBudget<'_>,
    depth: usize,
) -> Result<Value, ExecutionError> {
    let object = node(value);
    if depth == 0 && matches!(object, MontyNode::List(_) | MontyNode::Dict(_)) {
        return Err(failure(
            "RESULT_NOT_SERIALIZABLE",
            "guest result JSON is nested too deeply",
        ));
    }
    // The wire graph shares repeated nodes. Charge for each occurrence in the
    // JSON tree so a small guest value cannot expand without bound in the host.
    budget.memory(size_of::<Value>())?;
    let scalar = match object {
        MontyNode::None => Value::Null,
        MontyNode::Bool(value) => Value::Bool(*value),
        MontyNode::Int(value) => Value::from(*value),
        MontyNode::BigInt(value) => {
            if let Ok(value) = i64::try_from(value) {
                Value::from(value)
            } else {
                u64::try_from(value).map(Value::from).map_err(|_| {
                    failure(
                        "RESULT_NOT_SERIALIZABLE",
                        "guest integer is outside the JSON number range",
                    )
                })?
            }
        }
        MontyNode::Float(value) => Number::from_f64(*value)
            .map(Value::Number)
            .ok_or_else(|| failure("RESULT_NOT_SERIALIZABLE", "guest float is not finite"))?,
        MontyNode::String(value) => {
            budget.encode(|writer| serde_json::to_writer(writer, value))?;
            budget.memory(value.len())?;
            return Ok(Value::String(value.clone()));
        }
        MontyNode::List(items) => {
            budget.punctuation(2 + items.len().saturating_sub(1))?;
            let mut values = Vec::new();
            for &item in items {
                values.push(convert(child(value, item), budget, depth - 1)?);
            }
            return Ok(Value::Array(values));
        }
        MontyNode::Dict(pairs) => {
            budget.punctuation(2 + pairs.len() + pairs.len().saturating_sub(1))?;
            let mut values = Map::new();
            for &(key, item) in pairs {
                let key = child(value, key);
                let key = key.as_str().ok_or_else(|| {
                    failure(
                        "RESULT_NOT_SERIALIZABLE",
                        "guest dict keys must be strings for a JSON result",
                    )
                })?;
                budget.encode(|writer| serde_json::to_writer(writer, key))?;
                budget.memory(size_of::<String>() + key.len())?;
                values.insert(
                    key.to_owned(),
                    convert(child(value, item), budget, depth - 1)?,
                );
            }
            return Ok(Value::Object(values));
        }
        _ => {
            return Err(failure(
                "RESULT_NOT_SERIALIZABLE",
                format!(
                    "guest result contains a value of type {} without a JSON representation",
                    value.type_name()
                ),
            ));
        }
    };
    budget.encode(|writer| serde_json::to_writer(writer, &scalar))?;
    Ok(scalar)
}

struct JsonBudget<'a> {
    memory: &'a mut usize,
    encoded: Option<JsonBytes>,
}

impl JsonBudget<'_> {
    fn memory(&mut self, bytes: usize) -> Result<(), ExecutionError> {
        *self.memory = self
            .memory
            .checked_sub(bytes)
            .ok_or_else(|| limit_error("memory", "guest JSON result exceeded its memory budget"))?;
        Ok(())
    }

    fn punctuation(&mut self, bytes: usize) -> Result<(), ExecutionError> {
        if let Some(encoded) = &mut self.encoded {
            encoded.consume(bytes).map_err(|_| size_error())?;
        }
        Ok(())
    }

    fn encode(
        &mut self,
        write: impl FnOnce(&mut JsonBytes) -> serde_json::Result<()>,
    ) -> Result<(), ExecutionError> {
        if let Some(encoded) = &mut self.encoded {
            write(encoded).map_err(|_| size_error())?;
        }
        Ok(())
    }
}

fn size_error() -> ExecutionError {
    failure(
        "RESULT_TOO_LARGE",
        "guest JSON result exceeded its byte limit",
    )
}

struct JsonBytes(usize);

impl JsonBytes {
    fn consume(&mut self, bytes: usize) -> io::Result<()> {
        self.0 = self.0.checked_sub(bytes).ok_or(io::ErrorKind::WriteZero)?;
        Ok(())
    }
}

impl Write for JsonBytes {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.consume(bytes.len())?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
use std::io::{self, Write};
