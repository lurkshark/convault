use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use crate::internal::{requests::sha256, storage_error};
use crate::invocation::Invocation;
use crate::planner::{mutate, required};
use crate::{
    Mode, PROCEDURE_API_VERSION, ProcedureRevision, ProcedureSummary, SaveProcedure, VaultError,
    VaultSession,
};

const SAVE: &str = "save_procedure";
const MAX_CODE_BYTES: usize = 256 * 1024;
// The storage and receipt decoders accept up to 127 nested JSON containers.
const MAX_JSON_DEPTH: usize = 127;

pub(super) fn save(
    session: &VaultSession<'_>,
    args: SaveProcedure,
) -> Result<ProcedureRevision, VaultError> {
    if session.mode == Mode::Read || (session.mode == Mode::Work && args.mode == Mode::Policy) {
        return Err(VaultError::CapabilityDenied { operation: SAVE });
    }
    validate_definition(&args.alias, &args.description, &args.parameters, &args.code)?;

    mutate(session, SAVE, &args.request_id, &args, |write| {
        let current = current_summary(write.database, &args.alias)?;
        if session.mode == Mode::Work
            && current
                .as_ref()
                .is_some_and(|prior| prior.mode == Mode::Policy)
        {
            return Err(VaultError::CapabilityDenied { operation: SAVE });
        }
        let current_revision = match &current {
            Some(prior) => prior.revision,
            None if args.expected_revision == 0 => 0,
            None => {
                return Err(VaultError::MissingItem {
                    item_id: args.alias.clone(),
                });
            }
        };
        if current_revision != args.expected_revision {
            return Err(VaultError::RevisionConflict {
                item_id: args.alias.clone(),
                expected_revision: args.expected_revision,
                current_revision,
            });
        }

        let (created_by, created_at) = current
            .map(|prior| (prior.created_by, prior.created_at))
            .unwrap_or_else(|| (write.actor.into(), write.timestamp.into()));
        let revision = ProcedureRevision {
            summary: ProcedureSummary {
                alias: args.alias.clone(),
                description: args.description.clone(),
                parameters: args.parameters.clone(),
                mode: args.mode,
                api_version: PROCEDURE_API_VERSION.into(),
                revision: current_revision + 1,
                source_hash: sha256(args.code.as_bytes()),
                created_by,
                created_at,
                updated_by: write.actor.into(),
                updated_at: write.timestamp.into(),
            },
            code: args.code.clone(),
        };

        store_revision(write.database, &revision)?;
        Ok(revision)
    })
}

pub(super) fn validate_definition(
    alias: &str,
    description: &str,
    parameters: &Value,
    code: &str,
) -> Result<(), VaultError> {
    if !valid_alias(alias) || alias.starts_with("builtin.") {
        return Err(VaultError::ValidationError { field: "alias" });
    }
    if code.len() > MAX_CODE_BYTES {
        return Err(VaultError::ValidationError { field: "code" });
    }
    required("code", code)?;
    required("description", description)?;
    validate_parameters(parameters)
}

pub(super) fn store_revision(
    database: &rusqlite::Transaction<'_>,
    revision: &ProcedureRevision,
) -> Result<(), VaultError> {
    let number = i64::try_from(revision.summary.revision).map_err(storage_error)?;
    let summary_json = serde_json::to_string(&revision.summary).map_err(storage_error)?;
    database
        .execute(
            "INSERT INTO procedure_revisions (alias, revision, summary_json, code)
             VALUES (?1, ?2, ?3, ?4)",
            params![revision.summary.alias, number, summary_json, revision.code],
        )
        .map_err(storage_error)?;
    database
        .execute(
            "INSERT INTO procedure_heads (alias, revision) VALUES (?1, ?2)
             ON CONFLICT (alias) DO UPDATE SET revision = excluded.revision",
            params![revision.summary.alias, number],
        )
        .map_err(storage_error)?;
    Ok(())
}

fn current_summary(
    database: &Connection,
    alias: &str,
) -> Result<Option<ProcedureSummary>, VaultError> {
    let json: Option<String> = database
        .query_row(
            "SELECT r.summary_json FROM procedure_heads h
             JOIN procedure_revisions r USING (alias, revision)
             WHERE h.alias = ?1",
            [alias],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)?;
    json.map(|json| serde_json::from_str(&json).map_err(storage_error))
        .transpose()
}

pub(super) fn read(
    session: &VaultSession<'_>,
    alias: &str,
    revision: Option<u64>,
) -> Result<ProcedureRevision, VaultError> {
    session.with_read(|database| read_revision(database, alias, revision))
}

pub(super) fn read_revision(
    database: &Connection,
    alias: &str,
    revision: Option<u64>,
) -> Result<ProcedureRevision, VaultError> {
    // An exact revision outside SQLite's positive integer range is absent.
    let selected = revision.map(|value| i64::try_from(value).unwrap_or(-1));
    let stored: Option<(Option<String>, Option<String>)> = database
        .query_row(
            "SELECT r.summary_json, r.code FROM procedure_heads h
                 LEFT JOIN procedure_revisions r
                   ON r.alias = h.alias AND r.revision = coalesce(?2, h.revision)
                 WHERE h.alias = ?1",
            params![alias, selected],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage_error)?;
    match stored {
        Some((Some(json), Some(code))) => Ok(ProcedureRevision {
            summary: serde_json::from_str(&json).map_err(storage_error)?,
            code,
        }),
        Some(_) => match revision {
            Some(revision) => Err(VaultError::MissingRevision {
                item_id: alias.into(),
                revision,
            }),
            None => Err(storage_error(std::io::Error::other(
                "missing current procedure revision",
            ))),
        },
        None => Err(VaultError::MissingItem {
            item_id: alias.into(),
        }),
    }
}

pub(super) fn list(session: &VaultSession<'_>) -> Result<Vec<ProcedureSummary>, VaultError> {
    session.with_read(|database| {
        let mut statement = database
            .prepare(
                "SELECT r.summary_json FROM procedure_heads h
                 JOIN procedure_revisions r USING (alias, revision)
                 ORDER BY h.alias",
            )
            .map_err(storage_error)?;
        let mut rows = statement.query([]).map_err(storage_error)?;
        let mut summaries = Vec::new();
        while let Some(row) = rows.next().map_err(storage_error)? {
            let json: String = row.get(0).map_err(storage_error)?;
            summaries.push(serde_json::from_str(&json).map_err(storage_error)?);
        }
        Ok(summaries)
    })
}

fn valid_alias(alias: &str) -> bool {
    alias.len() <= 128
        && alias.split('.').all(|segment| {
            let mut bytes = segment.bytes();
            bytes.next().is_some_and(|byte| byte.is_ascii_lowercase())
                && bytes.all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
        })
}

/// The catalog accepts a single JSON type or that type paired with null.
fn field_type(schema: &Value) -> Option<(&str, bool)> {
    let value = schema.get("type")?;
    if let Some(kind) = value.as_str() {
        return Some((kind, false));
    }
    let [first, second] = value.as_array()?.as_slice() else {
        return None;
    };
    match (first.as_str()?, second.as_str()?) {
        ("null", kind) | (kind, "null") if kind != "null" => Some((kind, true)),
        _ => None,
    }
}

fn validate_parameters(parameters: &Value) -> Result<(), VaultError> {
    let invalid = VaultError::ValidationError {
        field: "parameters",
    };
    if parameters.get("type").and_then(Value::as_str) != Some("object") {
        return Err(invalid);
    }

    // Count the containing save or receipt object as well as the schema itself.
    let mut pending = vec![(parameters, 2)];
    while let Some((schema, depth)) = pending.pop() {
        if depth > MAX_JSON_DEPTH {
            return Err(invalid);
        }
        let Some(fields) = schema.as_object() else {
            return Err(invalid);
        };
        let kind = match field_type(schema).map(|(kind, _)| kind) {
            Some(
                kind @ ("object" | "array" | "string" | "number" | "integer" | "boolean" | "null"),
            ) => kind,
            _ => return Err(invalid),
        };
        for (keyword, value) in fields {
            match (kind, keyword.as_str()) {
                (_, "type") => (),
                (_, "description") if value.is_string() => (),
                ("object", "properties") if depth < MAX_JSON_DEPTH => {
                    let Some(properties) = value.as_object() else {
                        return Err(invalid);
                    };
                    pending.extend(properties.values().map(|schema| (schema, depth + 2)));
                }
                ("object", "required") if depth < MAX_JSON_DEPTH => {
                    let Some(names) = value.as_array() else {
                        return Err(invalid);
                    };
                    let mut unique = HashSet::new();
                    if !names
                        .iter()
                        .all(|name| name.as_str().is_some_and(|name| unique.insert(name)))
                    {
                        return Err(invalid);
                    }
                }
                ("object", "additionalProperties") if value.is_boolean() => (),
                ("array", "items") => pending.push((value, depth + 1)),
                _ => return Err(invalid),
            }
        }
    }
    Ok(())
}

pub(super) fn validate_args(parameters: &Value, args: &Value) -> Result<(), VaultError> {
    validate_parameters(parameters)?;
    let invalid = VaultError::ValidationError { field: "args" };
    let mut pending = vec![(parameters, args)];
    while let Some((schema, value)) = pending.pop() {
        let (kind, nullable) = field_type(schema).expect("validated schema type");
        if nullable && value.is_null() {
            continue;
        }
        match (kind, value) {
            ("object", Value::Object(fields)) => {
                if let Some(required) = schema["required"].as_array()
                    && required
                        .iter()
                        .any(|name| name.as_str().is_none_or(|name| !fields.contains_key(name)))
                {
                    return Err(invalid);
                }
                for (name, value) in fields {
                    if let Some(property) = schema["properties"].get(name) {
                        pending.push((property, value));
                    } else if schema["additionalProperties"].as_bool() == Some(false) {
                        return Err(invalid);
                    }
                }
            }
            ("array", Value::Array(values)) => {
                if let Some(items) = schema.get("items") {
                    pending.extend(values.iter().map(|value| (items, value)));
                }
            }
            ("string", Value::String(_))
            | ("number", Value::Number(_))
            | ("boolean", Value::Bool(_))
            | ("null", Value::Null) => (),
            ("integer", Value::Number(number))
                if number.is_i64()
                    || number.is_u64()
                    || number.as_f64().is_some_and(|number| number.fract() == 0.0) =>
            {
                ()
            }
            _ => return Err(invalid),
        }
    }
    Ok(())
}

pub(super) fn narrow<'invocation>(
    session: &'invocation VaultSession<'_>,
    mode: Mode,
) -> VaultSession<'invocation> {
    let mode = match (session.mode, mode) {
        (Mode::Read, _) | (_, Mode::Read) => Mode::Read,
        (Mode::Work, _) | (_, Mode::Work) => Mode::Work,
        (Mode::Policy, Mode::Policy) => Mode::Policy,
    };
    VaultSession {
        vault: session.vault,
        actor: session.actor,
        mode,
        invocation: session.invocation.as_ref().map(|binding| Invocation {
            deadline: binding.deadline,
            on_commit: binding.on_commit,
        }),
    }
}
