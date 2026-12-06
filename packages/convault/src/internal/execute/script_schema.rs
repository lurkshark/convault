use std::collections::HashSet;

use serde_json::{Map, Value};

const MAX_SCHEMA_BYTES: usize = 8 * 1024;
const MAX_SCHEMA_DEPTH: usize = 8;

/// Accept null or the script argument subset of JSON Schema. The root is an
/// object. Nodes have a single type: null, boolean, signed 64-bit integer,
/// string, array, or object. Arrays require one schema in items. Objects can
/// declare named property schemas, distinct required names from those
/// properties, and a boolean additionalProperties (true by default).
/// No other keywords are supported.
pub(super) fn validate(schema: &Value, args: Option<&Value>) -> bool {
    schema.is_null()
        || (schema["type"] == "object"
            && schema.to_string().len() <= MAX_SCHEMA_BYTES
            && valid_node(schema, 0)
            && args.is_none_or(|args| matches_node(schema, args)))
}

fn valid_node(schema: &Value, depth: usize) -> bool {
    let Some(fields) = schema.as_object().filter(|_| depth <= MAX_SCHEMA_DEPTH) else {
        return false;
    };
    match schema["type"].as_str() {
        Some("object") => valid_object(fields, depth),
        Some("array") => fields.len() == 2 && valid_node(&schema["items"], depth + 1),
        Some("null" | "boolean" | "integer" | "string") => fields.len() == 1,
        _ => false,
    }
}

fn valid_object(fields: &Map<String, Value>, depth: usize) -> bool {
    let properties = fields.get("properties").and_then(Value::as_object);
    fields.iter().all(|(name, value)| match name.as_str() {
        "type" => true,
        "properties" => properties
            .is_some_and(|entries| entries.values().all(|entry| valid_node(entry, depth + 1))),
        "required" => value.as_array().is_some_and(|required| {
            let mut seen = HashSet::new();
            required.iter().all(|name| {
                name.as_str().is_some_and(|name| {
                    properties.is_some_and(|entries| entries.contains_key(name))
                        && seen.insert(name)
                })
            })
        }),
        "additionalProperties" => value.is_boolean(),
        _ => false,
    })
}

fn matches_node(schema: &Value, value: &Value) -> bool {
    match schema["type"].as_str() {
        Some("null") => value.is_null(),
        Some("boolean") => value.is_boolean(),
        Some("integer") => value.is_i64(),
        Some("string") => value.is_string(),
        Some("array") => value.as_array().is_some_and(|entries| {
            entries
                .iter()
                .all(|entry| matches_node(&schema["items"], entry))
        }),
        Some("object") => value.as_object().is_some_and(|entries| {
            schema["required"].as_array().is_none_or(|required| {
                required.iter().all(|name| {
                    entries.contains_key(name.as_str().expect("validated required property"))
                })
            }) && entries.iter().all(|(name, value)| {
                schema["properties"].get(name).map_or_else(
                    || schema["additionalProperties"] != false,
                    |property| matches_node(property, value),
                )
            })
        }),
        _ => false,
    }
}
