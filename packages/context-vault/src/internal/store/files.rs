use rusqlite::{Connection, params};
use serde_json::{Value, json};

use super::{
    Store,
    capture::{DomainError, read_item},
    changes::sign_cursor,
    discovery::{LIST_ITEMS_BYTE_BUDGET, QueryResult},
    records::{Kind, read_guidance},
    scripts,
};
use crate::{VaultError, dispatch::arguments::is_item_id};

const ROOT_INDEX: &str = "/index.md";
const GUIDANCE: &str = "/guidance.md";
const SCRIPTS_INDEX: &str = "/scripts/index.md";
const MAX_EXCERPT_BYTES: usize = 1024;
// A UTF-8 text byte can require up to six bytes in the callback's JSON string.
const MAX_TEXT_BYTES: usize = LIST_ITEMS_BYTE_BUDGET / 6;
const KIND_PATHS: &str = "SELECT ?1 || '/' || id || '.md' FROM current_items
     WHERE id GLOB ?2 ORDER BY id LIMIT ?3 OFFSET ?4";
const SCRIPT_PATHS: &str = "SELECT ?1 || '/' || alias || '.py' FROM (
     SELECT alias FROM current_scripts UNION ALL SELECT value FROM json_each(?2)
     ) ORDER BY alias LIMIT ?3 OFFSET ?4";

pub(crate) enum ReadTarget {
    Index(Directory),
    Guidance,
    Script(String),
    Current {
        kind: Kind,
        id: String,
    },
    History {
        id: String,
        revision: i64,
        vault_id: Option<String>,
    },
}

impl ReadTarget {
    pub(crate) fn parse(path: &str) -> Result<Self, DomainError> {
        let mut parts = path_components(path)?;
        match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some("index.md"), None, None, None) => Ok(Self::Index(Directory::Root)),
            (Some("guidance.md"), None, None, None) => Ok(Self::Guidance),
            (Some("scripts"), Some("index.md"), None, None) => Ok(Self::Index(Directory::Scripts)),
            (Some("scripts"), Some(file), None, None) => {
                let alias = file
                    .strip_suffix(".py")
                    .filter(|alias| scripts::valid_alias(alias))
                    .ok_or_else(invalid_path)?;
                Ok(Self::Script(alias.into()))
            }
            (Some("history"), Some(id), Some(file), None) if is_item_id(id) => {
                let revision = file
                    .strip_suffix(".md")
                    .filter(|digits| {
                        !digits.starts_with('0') && digits.bytes().all(|b| b.is_ascii_digit())
                    })
                    .and_then(|digits| digits.parse::<i64>().ok())
                    .filter(|&revision| revision > 0)
                    .ok_or_else(invalid_path)?;
                Ok(Self::History {
                    id: id.into(),
                    revision,
                    vault_id: None,
                })
            }
            (Some("history"), _, _, _) => Err(invalid_path()),
            (Some(directory), Some(file), None, None)
                if let Some(kind) = directory_kind(directory) =>
            {
                if file == "index.md" {
                    return Ok(Self::Index(Directory::Kind(kind)));
                }
                let id = file
                    .strip_suffix(".md")
                    .filter(|id| is_item_id(id))
                    .ok_or_else(invalid_path)?;
                if Kind::from_id(id) != Some(kind) {
                    return Err(invalid_path());
                }
                Ok(Self::Current {
                    kind,
                    id: id.into(),
                })
            }
            _ => Err(DomainError::not_found()),
        }
    }

    fn path(&self) -> String {
        match self {
            Self::Index(directory) => directory.index_path(),
            Self::Guidance => GUIDANCE.into(),
            Self::Script(alias) => format!("/scripts/{alias}.py"),
            Self::Current { kind, id } => format!("/{kind}s/{id}.md", kind = kind.name()),
            Self::History { id, revision, .. } => format!("/history/{id}/{revision}.md"),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Directory {
    Root,
    Kind(Kind),
    Scripts,
}

impl Directory {
    pub(crate) fn parse(pattern: &str) -> Result<Self, DomainError> {
        if pattern == "/*" {
            return Ok(Self::Root);
        }
        let dir = pattern.strip_suffix("/*").ok_or_else(invalid_path)?;
        let mut parts = path_components(dir)?;
        match (parts.next(), parts.next()) {
            (Some("scripts"), None) => Ok(Self::Scripts),
            (Some(name), None) if let Some(kind) = directory_kind(name) => Ok(Self::Kind(kind)),
            _ => Err(DomainError::not_found()),
        }
    }

    fn index_path(self) -> String {
        match self {
            Self::Root => ROOT_INDEX.into(),
            Self::Kind(kind) => format!("/{}s/index.md", kind.name()),
            Self::Scripts => SCRIPTS_INDEX.into(),
        }
    }

    fn path_query(self) -> (&'static str, String, String) {
        match self {
            Self::Kind(kind) => (KIND_PATHS, directory_path(kind), kind_glob(kind)),
            Self::Scripts => (SCRIPT_PATHS, "/scripts".into(), scripts::builtin_aliases()),
            Self::Root => unreachable!("the root index uses fixed paths"),
        }
    }
}

fn directory_kind(directory: &str) -> Option<Kind> {
    Kind::from_name(directory.strip_suffix('s')?)
}

fn path_components(path: &str) -> Result<impl Iterator<Item = &str>, DomainError> {
    let parts = path.strip_prefix('/').ok_or_else(invalid_path)?.split('/');
    if parts.clone().any(|part| {
        matches!(part, "" | "." | "..")
            || part
                .bytes()
                .any(|b| matches!(b, b'\\' | b'*') || b.is_ascii_control())
    }) {
        return Err(invalid_path());
    }
    Ok(parts)
}

fn invalid_path() -> DomainError {
    DomainError::validation("expected an absolute virtual path of the supported shape")
}

pub(crate) struct TextSlice {
    pub start_line: i64,
    pub max_lines: i64,
    pub max_bytes: i64,
    pub cursor: Option<String>,
}

impl Store {
    pub(crate) fn read_text(&self, target: &ReadTarget, slice: &TextSlice) -> QueryResult {
        let tx = self.0.unchecked_transaction()?;
        let path = target.path();
        let scope = CursorScope::read(&tx, json!(["read_text", path]))?;
        if let ReadTarget::History {
            vault_id: Some(vault_id),
            ..
        } = target
            && vault_id != &scope.vault_id
        {
            return Ok(Err(DomainError::validation(
                "item reference belongs to a different vault",
            )));
        }
        let position = match slice.cursor.as_deref() {
            None => TextPosition {
                revision: None,
                line: slice.start_line,
                byte: 0,
            },
            Some(cursor) => {
                let Some(position) = scope.open(cursor).and_then(TextPosition::parse) else {
                    return Ok(Err(invalid_cursor()));
                };
                position
            }
        };
        let page = TextPage::new(position, slice);

        let record = match target {
            ReadTarget::Index(directory) => {
                let result = page.read_index(&tx, *directory, &path, &scope)?;
                tx.commit()?;
                return Ok(result);
            }
            ReadTarget::Guidance => read_guidance(&tx, position.revision)?,
            ReadTarget::Script(alias) => {
                let definition = scripts::read(&tx, alias, position.revision)?;
                tx.commit()?;
                let Some(definition) = definition else {
                    return Ok(Err(DomainError::not_found()));
                };
                let lines = definition["code"]
                    .as_str()
                    .expect("stored Python source")
                    .split_inclusive('\n')
                    .skip((position.line - 1) as usize);
                return page.render(
                    lines.map(Ok),
                    &path,
                    definition["revision"].as_i64(),
                    &scope,
                );
            }
            ReadTarget::Current { id, .. } => read_item(&tx, id, position.revision)?,
            ReadTarget::History { id, revision, .. } => read_item(&tx, id, Some(*revision))?,
        };
        tx.commit()?;
        let Some(record) = record else {
            return Ok(Err(DomainError::not_found()));
        };
        let revision = record["revision"]
            .as_i64()
            .expect("stored document revision");
        let document = markdown_document(record);
        let lines = document
            .split_inclusive('\n')
            .skip((position.line - 1) as usize);
        page.render(lines.map(Ok), &path, Some(revision), &scope)
    }

    pub(crate) fn list_paths(
        &self,
        directory: Directory,
        limit: usize,
        cursor: Option<&str>,
    ) -> QueryResult {
        let tx = self.0.unchecked_transaction()?;
        let scope = CursorScope::read(&tx, json!(["list_paths", directory.index_path()]))?;
        let Some(offset) = scope.offset(cursor) else {
            return Ok(Err(invalid_cursor()));
        };
        let result = match directory {
            Directory::Root => collect_page(
                [ROOT_INDEX, GUIDANCE]
                    .into_iter()
                    .skip(offset as usize)
                    .map(|path| Ok(json!(path))),
                "paths",
                &scope,
                offset,
                limit,
            )?,
            Directory::Kind(_) | Directory::Scripts => {
                let (sql, directory_path, selector) = directory.path_query();
                let mut query = tx.prepare(sql)?;
                let rows = query.query_map(
                    params![
                        directory_path,
                        selector,
                        limit as i64 + 1,
                        (offset - 1).max(0)
                    ],
                    |row| Ok(json!(row.get_ref(0)?.as_str()?)),
                )?;
                let index = (offset == 0).then(|| Ok(json!(directory.index_path())));
                collect_page(
                    index.into_iter().chain(rows),
                    "paths",
                    &scope,
                    offset,
                    limit,
                )?
            }
        };
        tx.commit()?;
        Ok(result)
    }

    pub(crate) fn search_text(
        &self,
        phrase: &str,
        kind: Option<Kind>,
        limit: usize,
        cursor: Option<&str>,
    ) -> QueryResult {
        let tx = self.0.unchecked_transaction()?;
        let scope = CursorScope::read(&tx, json!(["search_text", phrase, kind.map(Kind::name)]))?;
        let Some(offset) = scope.offset(cursor) else {
            return Ok(Err(invalid_cursor()));
        };
        let result = {
            let mut query = tx.prepare(
                "SELECT current.id, current.revision,
                        CASE WHEN instr(history.item ->> '$.title', ?1) > 0
                            THEN history.item ->> '$.title'
                            ELSE history.item ->> '$.body' END AS matched_text
                 FROM current_items AS current JOIN item_history AS history USING (id, revision)
                 WHERE (?2 IS NULL OR current.id GLOB ?2)
                     AND (instr(history.item ->> '$.title', ?1) > 0
                          OR instr(history.item ->> '$.body', ?1) > 0)
                 ORDER BY current.id LIMIT ?3 OFFSET ?4",
            )?;
            let rows = query.query_map(
                params![phrase, kind.map(kind_glob), limit as i64 + 1, offset],
                |row| {
                    let text = row.get_ref("matched_text")?.as_str()?;
                    let excerpt = excerpt(text, phrase)?;
                    Ok(json!({
                        "ref": {"vault_id": scope.vault_id, "id": row.get_ref(0)?.as_str()?,
                                "revision": row.get::<_, i64>(1)?},
                        "excerpt": excerpt,
                        "excerpt_truncated": excerpt.len() != text.len(),
                    }))
                },
            )?;
            collect_page(rows, "items", &scope, offset, limit)?
        };
        tx.commit()?;
        Ok(result)
    }
}

fn directory_path(kind: Kind) -> String {
    format!("/{}s", kind.name())
}

fn kind_glob(kind: Kind) -> String {
    format!("{}_*", kind.prefix())
}

fn excerpt<'a>(text: &'a str, phrase: &str) -> rusqlite::Result<&'a str> {
    if text.len() <= MAX_EXCERPT_BYTES {
        return Ok(text);
    }
    let start = text.find(phrase).ok_or(rusqlite::Error::InvalidQuery)?;
    let context = MAX_EXCERPT_BYTES.saturating_sub(phrase.len()) / 2;
    let left = text.ceil_char_boundary(start.saturating_sub(context));
    let right = text.floor_char_boundary((left + MAX_EXCERPT_BYTES).min(text.len()));
    Ok(&text[left..right])
}

fn collect_page(
    rows: impl Iterator<Item = rusqlite::Result<Value>>,
    field: &str,
    scope: &CursorScope,
    offset: i64,
    limit: usize,
) -> QueryResult {
    let mut items = Vec::new();
    let mut remaining = LIST_ITEMS_BYTE_BUDGET;
    let mut next_cursor = None;
    for row in rows {
        let item = row?;
        let bytes = item.to_string().len() + 1;
        if items.len() == limit || bytes > remaining {
            if items.is_empty() {
                return Ok(Err(budget_exceeded("one entry exceeds the reply budget")));
            }
            next_cursor = Some(scope.seal(&(offset + items.len() as i64).to_string()));
            break;
        }
        remaining -= bytes;
        items.push(item);
    }
    Ok(Ok(
        json!({field: items, "truncated": next_cursor.is_some(), "next_cursor": next_cursor}),
    ))
}

#[derive(Clone, Copy)]
struct TextPosition {
    revision: Option<i64>,
    line: i64,
    byte: usize,
}

impl TextPosition {
    fn parse(claims: &str) -> Option<Self> {
        let (revision, rest) = claims.split_once('.')?;
        let (line, byte) = rest.split_once('.')?;
        let revision = revision.parse::<i64>().ok()?;
        let line = line.parse::<i64>().ok()?;
        (line > 0 && revision >= 0).then_some(Self {
            revision: (revision != 0).then_some(revision),
            line,
            byte: byte.parse().ok()?,
        })
    }
}

struct TextPage {
    position: TextPosition,
    lines_left: i64,
    byte_limit: usize,
    text: String,
}

impl TextPage {
    fn new(position: TextPosition, slice: &TextSlice) -> Self {
        Self {
            position,
            lines_left: slice.max_lines,
            byte_limit: slice.max_bytes.min(MAX_TEXT_BYTES as i64) as usize,
            text: String::new(),
        }
    }

    fn read_index(
        self,
        db: &Connection,
        directory: Directory,
        path: &str,
        scope: &CursorScope,
    ) -> QueryResult {
        match directory {
            Directory::Root => {
                let lines = std::iter::once("# Vault index\n".into())
                    .chain(std::iter::once(index_link(GUIDANCE)))
                    .chain(
                        Kind::ALL
                            .into_iter()
                            .map(|kind| index_link(&Directory::Kind(kind).index_path())),
                    )
                    .chain(std::iter::once(index_link(SCRIPTS_INDEX)));
                let lines = lines.skip((self.position.line - 1) as usize);
                self.render(lines.map(Ok), path, None, scope)
            }
            Directory::Kind(_) | Directory::Scripts => {
                let heading = (self.position.line == 1).then(|| {
                    Ok(match directory {
                        Directory::Kind(kind) => format!("# {}s\n", kind.name()),
                        _ => "# Scripts\n".into(),
                    })
                });
                let (sql, directory_path, selector) = directory.path_query();
                let mut query = db.prepare(sql)?;
                let rows = query.query_map(
                    params![
                        directory_path,
                        selector,
                        self.lines_left.saturating_add(1),
                        (self.position.line - 2).max(0)
                    ],
                    |row| Ok(index_link(row.get_ref(0)?.as_str()?)),
                )?;
                self.render(heading.into_iter().chain(rows), path, None, scope)
            }
        }
    }

    fn render(
        mut self,
        lines: impl Iterator<Item = rusqlite::Result<impl AsRef<str>>>,
        path: &str,
        revision: Option<i64>,
        scope: &CursorScope,
    ) -> QueryResult {
        let mut next_cursor = None;
        for line in lines {
            let line = line?;
            let Some(tail) = line.as_ref().get(self.position.byte..) else {
                return Ok(Err(invalid_cursor()));
            };
            let end = if self.lines_left > 0 {
                tail.floor_char_boundary(tail.len().min(self.byte_limit - self.text.len()))
            } else {
                0
            };
            self.text.push_str(&tail[..end]);
            if end < tail.len() {
                if self.text.is_empty() {
                    return Ok(Err(budget_exceeded(
                        "max_bytes cannot fit the next UTF-8 character",
                    )));
                }
                next_cursor = Some(scope.seal(&format!(
                    "{}.{}.{}",
                    revision.unwrap_or(0),
                    self.position.line,
                    self.position.byte + end
                )));
                break;
            }
            self.position.line += 1;
            self.position.byte = 0;
            self.lines_left -= 1;
        }
        Ok(Ok(json!({
            "path": path, "revision": revision, "text": self.text, "truncated": next_cursor.is_some(),
            "next_cursor": next_cursor,
        })))
    }
}

fn index_link(path: &str) -> String {
    format!("- [{path}]({path})\n")
}

struct CursorScope {
    vault_id: String,
    epoch: String,
    key: [u8; 32],
    target: Value,
}

impl CursorScope {
    fn read(db: &Connection, target: Value) -> Result<Self, VaultError> {
        Ok(db.query_row(
            "SELECT vault_id, instance_epoch, changes_cursor_key FROM vault_metadata WHERE singleton = 1",
            [],
            |row| Ok(Self { vault_id: row.get(0)?, epoch: row.get(1)?, key: row.get(2)?, target }),
        )?)
    }

    fn seal(&self, position: &str) -> String {
        format!("cv-file.{position}.{}", self.signature(position))
    }

    fn open<'a>(&self, cursor: &'a str) -> Option<&'a str> {
        if cursor.len() > 160 {
            return None;
        }
        let (position, signature) = cursor.strip_prefix("cv-file.")?.rsplit_once('.')?;
        (signature == self.signature(position)).then_some(position)
    }

    fn offset(&self, cursor: Option<&str>) -> Option<i64> {
        match cursor {
            None => Some(0),
            Some(cursor) => {
                let offset = self.open(cursor)?.parse::<i64>().ok()?;
                (1..i64::MAX - 200).contains(&offset).then_some(offset)
            }
        }
    }

    fn signature(&self, position: &str) -> String {
        sign_cursor(&self.key, |inner| {
            serde_json::to_writer(
                inner,
                &(&self.vault_id, &self.epoch, &self.target, position),
            )
            .expect("cursor claims serialize into a SHA-256 writer");
        })
    }
}

fn invalid_cursor() -> DomainError {
    DomainError::validation("cursor does not match this virtual read")
}

fn budget_exceeded(message: &'static str) -> DomainError {
    DomainError::new("BUDGET_EXCEEDED", message)
}

pub(crate) fn markdown_document(mut record: Value) -> String {
    let body = record
        .as_object_mut()
        .expect("stored document")
        .remove("body")
        .expect("stored canonical body");
    format!(
        "---\n{record}\n---\n{}",
        body.as_str().expect("stored Markdown")
    )
}
