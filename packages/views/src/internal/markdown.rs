use std::fmt::Write;

use serde_json::{Value, json};
use vault::{
    LineRange, ListItems, Materialization, ReadItem, RecordKind, VaultError, VaultSession,
};

use crate::{MAX_MARKDOWN_BYTES, ViewError};

struct Directory {
    name: &'static str,
    heading: &'static str,
    kind: RecordKind,
}

const DIRECTORIES: [Directory; 7] = [
    Directory {
        name: "triggers",
        heading: "Triggers",
        kind: RecordKind::Trigger,
    },
    Directory {
        name: "observations",
        heading: "Observations",
        kind: RecordKind::Observation,
    },
    Directory {
        name: "assessments",
        heading: "Assessments",
        kind: RecordKind::Assessment,
    },
    Directory {
        name: "concerns",
        heading: "Concerns",
        kind: RecordKind::Concern,
    },
    Directory {
        name: "guardrails",
        heading: "Guardrails",
        kind: RecordKind::Guardrail,
    },
    Directory {
        name: "goals",
        heading: "Goals",
        kind: RecordKind::Goal,
    },
    Directory {
        name: "tasks",
        heading: "Tasks",
        kind: RecordKind::Task,
    },
];

// Bound each index row so even 50 long titles leave room for the continuation.
const INDEX_TITLE_CHARS: usize = 160;

enum DocumentPath<'a> {
    Root,
    Index(&'static Directory, Option<&'a str>),
    Record {
        id: &'a str,
        kind: Option<RecordKind>,
        revision: Option<u64>,
    },
}

impl<'a> DocumentPath<'a> {
    fn parse(path: &'a str) -> Result<Self, ViewError> {
        let invalid = || VaultError::ValidationError { field: "path" };
        let (path, query) = match path.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (path, None),
        };
        if matches!(path, "/" | "/index.md") && query.is_none() {
            return Ok(Self::Root);
        }
        let parts: Vec<_> = path.splitn(5, '/').collect();
        match (parts.as_slice(), query) {
            (["", "history", id, file], None) => {
                let revision = file
                    .strip_suffix(".md")
                    .filter(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))
                    .and_then(|digits| digits.parse().ok())
                    .ok_or_else(invalid)?;
                Ok(Self::Record {
                    id: valid_id(id)?,
                    kind: None,
                    revision: Some(revision),
                })
            }
            (["", directory, file], query) => {
                let directory = DIRECTORIES
                    .iter()
                    .find(|entry| entry.name == *directory)
                    .ok_or_else(invalid)?;
                if *file == "index.md" {
                    let cursor = if let Some(query) = query {
                        let cursor = query
                            .strip_prefix("cursor=")
                            .and_then(|value| value.split_once(':'))
                            .filter(|(name, cursor)| *name == directory.name && !cursor.is_empty())
                            .map(|(_, cursor)| cursor)
                            .filter(|cursor| {
                                cursor.bytes().all(|byte| {
                                    byte.is_ascii_alphanumeric()
                                        || matches!(byte, b':' | b'-' | b'_')
                                })
                            })
                            .ok_or_else(invalid)?;
                        Some(cursor)
                    } else {
                        None
                    };
                    return Ok(Self::Index(directory, cursor));
                }
                let id = file
                    .strip_suffix(".md")
                    .filter(|_| query.is_none())
                    .ok_or_else(invalid)?;
                Ok(Self::Record {
                    id: valid_id(id)?,
                    kind: Some(directory.kind),
                    revision: None,
                })
            }
            _ => Err(invalid().into()),
        }
    }
}

fn valid_id(id: &str) -> Result<&str, ViewError> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(VaultError::ValidationError { field: "path" }.into());
    }
    Ok(id)
}

pub(super) fn read_text(
    session: &VaultSession<'_>,
    invocation_id: &str,
    path: &str,
    start_line: usize,
    end_line: Option<usize>,
) -> Result<String, ViewError> {
    let end = end_line.unwrap_or(usize::MAX);
    if start_line == 0 || end < start_line {
        return Err(VaultError::ValidationError {
            field: "line_range",
        }
        .into());
    }

    let (document, identity) = match DocumentPath::parse(path)? {
        DocumentPath::Root => (render_root(), None),
        DocumentPath::Index(directory, cursor) => (render_index(session, directory, cursor)?, None),
        DocumentPath::Record { id, kind, revision } => {
            let record = json!(session.read_record(ReadItem {
                item_id: id.into(),
                revision
            })?);
            if kind.is_some_and(|kind| record["kind"] != json!(kind)) {
                return Err(VaultError::ValidationError { field: "path" }.into());
            }
            let revision = record["revision"].as_u64().expect("record revision");
            (render_record(&record, id, revision), Some((id, revision)))
        }
    };

    let mut text = String::new();
    let mut lines_delivered = 0;
    for line in document
        .split_inclusive('\n')
        .skip(start_line - 1)
        .take(end - start_line + 1)
    {
        if line.len() > MAX_MARKDOWN_BYTES - text.len() {
            return Err(ViewError::TextLimitExceeded {
                path: path.into(),
                max_bytes: MAX_MARKDOWN_BYTES,
            });
        }
        text.push_str(line);
        lines_delivered += 1;
    }
    if let Some((id, revision)) = identity
        && lines_delivered > 0
    {
        let line_range = (start_line != 1 || end_line.is_some()).then(|| LineRange {
            start_line,
            end_line: start_line + (lines_delivered - 1),
        });
        session.register_materialization(
            invocation_id,
            Materialization {
                item_id: id.into(),
                revision,
                operation: "read_text".into(),
                bytes: text.len(),
                line_range,
            },
        )?;
    }
    Ok(text)
}

fn render_root() -> String {
    let mut text = String::from("# Vault\n\n");
    for directory in &DIRECTORIES {
        writeln!(
            text,
            "- [{}](/{}/index.md)",
            directory.heading, directory.name
        )
        .unwrap();
    }
    text
}

fn render_index(
    session: &VaultSession<'_>,
    directory: &Directory,
    cursor: Option<&str>,
) -> Result<String, ViewError> {
    let page = session.list_items(ListItems {
        kind: Some(directory.kind),
        cursor: cursor.map(str::to_owned),
        limit: 50,
        ..ListItems::default()
    })?;
    let name = directory.name;
    let mut text = format!("# {}\n\n[Vault](/)\n\n", directory.heading);
    for item in page.items {
        let title = inline_title(&item.title, INDEX_TITLE_CHARS);
        writeln!(text, "- [{title}](/{name}/{}.md) `{}`", item.id, item.id).unwrap();
    }
    if let Some(cursor) = page.next_cursor {
        writeln!(
            text,
            "\n[Next page](/{name}/index.md?cursor={name}:{cursor})"
        )
        .unwrap();
    }
    Ok(text)
}

fn render_record(record: &Value, id: &str, revision: u64) -> String {
    let title = inline_title(record["title"].as_str().unwrap_or_default(), usize::MAX);
    let kind = record["kind"].as_str().unwrap_or_default();
    let state = record["state"].as_str().unwrap_or_default();
    let mut text = format!(
        "# {title}\n\n`{id}` · {kind} · {state} · [Revision {revision}](/history/{id}/{revision}.md)\n"
    );

    if let Some(links) = record["links"].as_array().filter(|links| !links.is_empty()) {
        text.push_str("\n## Links\n\n");
        for link in links {
            let target = link["target_id"].as_str().expect("link target ID");
            let revision = link["target_revision"]
                .as_u64()
                .expect("link target revision");
            let relation = link["relation"].as_str().expect("link relation");
            writeln!(
                text,
                "- `{relation}` [{target} at revision {revision}](/history/{target}/{revision}.md)"
            )
            .unwrap();
        }
    }

    prose(&mut text, "Summary", &record["summary"]);
    let payload = &record["payload"];
    if let Some(source) = payload.get("source") {
        text.push_str("\n## Source\n\n");
        for field in ["service", "namespace", "object_type", "object_id"] {
            if let Some(value) = source[field].as_str() {
                writeln!(text, "- {field}: {}", inline_title(value, usize::MAX)).unwrap();
            }
        }
        for field in [
            "source_version",
            "capture_selector",
            "captured_at",
            "source_occurred_at",
        ] {
            if let Some(value) = payload[field].as_str() {
                writeln!(text, "- {field}: {}", inline_title(value, usize::MAX)).unwrap();
            }
        }
        if payload["is_partial"] == true {
            text.push_str("- Partial capture\n");
        }
    }
    for (field, heading) in [
        ("conclusion", "Conclusion"),
        ("scope", "Scope"),
        ("uncertainty", "Uncertainty"),
        ("basis_note", "Basis note"),
        ("instruction", "Instruction"),
        ("outcome", "Outcome"),
        ("rationale", "Rationale"),
        ("action", "Action"),
        ("expected_result", "Expected result"),
    ] {
        prose(&mut text, heading, &payload[field]);
    }
    if let Some(criteria) = payload["acceptance_criteria"]
        .as_array()
        .filter(|criteria| !criteria.is_empty())
    {
        text.push_str("\n## Acceptance criteria\n\n");
        for criterion in criteria.iter().filter_map(Value::as_str) {
            writeln!(text, "- {criterion}").unwrap();
        }
    }
    prose(&mut text, "Body", &record["body"]);
    text
}

fn prose(text: &mut String, heading: &str, value: &Value) {
    if let Some(prose) = value.as_str().filter(|prose| !prose.is_empty()) {
        write!(text, "\n## {heading}\n\n{prose}").unwrap();
        if !prose.ends_with('\n') {
            text.push('\n');
        }
    }
}

fn inline_title(value: &str, max_chars: usize) -> String {
    let mut text = String::new();
    let mut chars = value.chars();
    for character in chars.by_ref().take(max_chars) {
        match character {
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '&' | '~' => {
                text.push('\\');
                text.push(character);
            }
            character if character.is_control() => text.push(' '),
            character => text.push(character),
        }
    }
    if chars.next().is_some() {
        text.push('…');
    }
    text
}
