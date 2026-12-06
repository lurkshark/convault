use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{
    Store,
    capture::{DomainError, item_ref, json_column},
    clock::UtcInstant,
    read_identity,
    records::{Kind, find_identity, item_value, relationships, work_identity},
};
use crate::{VaultError, limits::MAX_CALLBACK_REPLY_BYTES};

pub(super) fn timed_page(
    db: &Connection,
    mut result: Result<Value, DomainError>,
    with_check_time: bool,
) -> QueryResult {
    if with_check_time && let Ok(value) = &mut result {
        value["checked_at"] = json!(UtcInstant::now(db)?.timestamp());
    }
    Ok(result)
}

pub(super) type QueryResult = Result<Result<Value, DomainError>, VaultError>;

// Leave room for the execution envelope and the continuation.
pub(super) const LIST_ITEMS_BYTE_BUDGET: usize = MAX_CALLBACK_REPLY_BYTES - 1024;

impl Store {
    pub(crate) fn lookup_work(
        &self,
        kind: Kind,
        work_key: &str,
        goal_id: Option<&str>,
    ) -> Result<Option<Value>, VaultError> {
        let identity = work_identity(kind, work_key, goal_id);
        Ok(find_identity(&self.0, &identity)?.map(item_value))
    }

    pub(crate) fn list_items(
        &self,
        filters: &Map<String, Value>,
        limit: usize,
        cursor: Option<&str>,
        with_check_time: bool,
    ) -> QueryResult {
        let tx = self.0.unchecked_transaction()?;
        let (_, epoch) = read_identity(&tx)?;
        let mut page = match Page::new(&epoch, &json!(["list_items", filters]), limit, cursor) {
            Ok(page) => page,
            Err(error) => return Ok(Err(error)),
        };
        let result = {
            let predicate = item_filter_predicate(
                "EXISTS (
                    SELECT 1 FROM vault_events AS association
                    WHERE association.subject_type = 'source_observation'
                      AND association.source_id = filter.value AND association.id = history.id
                )",
            );
            let mut query = tx.prepare(&format!(
                "SELECT history.item FROM current_items AS current
                 JOIN item_history AS history USING (id, revision)
                 WHERE {predicate}
                 ORDER BY current.id LIMIT ?2 OFFSET ?3",
            ))?;
            let rows = query.query_map(
                params![json!(filters).to_string(), limit as i64 + 1, page.offset],
                |row| json_column(row, 0),
            )?;
            collect_page(&mut page, rows)?
        };
        let value = result.map(|()| page.into_value());
        let value = timed_page(&tx, value, with_check_time)?;
        tx.commit()?;
        Ok(value)
    }

    pub(crate) fn list_links(
        &self,
        id: &str,
        direction: &str,
        limit: usize,
        cursor: Option<&str>,
    ) -> QueryResult {
        let tx = self.0.unchecked_transaction()?;
        let (vault_id, epoch) = read_identity(&tx)?;
        let mut page = match Page::new(&epoch, &json!(["list_links", id, direction]), limit, cursor)
        {
            Ok(page) => page,
            Err(error) => return Ok(Err(error)),
        };
        let exists: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM current_items WHERE id = ?1)",
            [id],
            |row| row.get(0),
        )?;
        if !exists {
            return Ok(Err(DomainError::not_found()));
        }
        let result = collect_links(&tx, &vault_id, id, direction, &mut page)?;
        tx.commit()?;
        Ok(result.map(|()| page.into_value()))
    }
}

// Both discovery queries alias the selected item revision as history. Each
// supplies its own Source association predicate for that query's time scope.
pub(super) fn item_filter_predicate(source_match: &str) -> String {
    format!(
        "NOT EXISTS (
        SELECT 1 FROM json_each(?1) AS filter WHERE NOT coalesce(CASE filter.key
            WHEN 'kind' THEN history.item ->> '$.kind' = filter.value
            WHEN 'state' THEN history.item ->> '$.state' = filter.value
            WHEN 'work_key' THEN history.item ->> '$.work_key' = filter.value
            WHEN 'goal_id' THEN history.item ->> '$.fields.goal_id' = filter.value
            WHEN 'source_id' THEN {source_match}
            WHEN 'related_to' THEN EXISTS (
                SELECT 1 FROM json_each(history.item, '$.related_to') AS related
                WHERE related.value = filter.value
            )
            WHEN 'tags_all' THEN NOT EXISTS (
                SELECT 1 FROM json_each(filter.value) AS required_tag
                WHERE NOT EXISTS (
                    SELECT 1 FROM json_each(history.item, '$.tags') AS tag
                    WHERE tag.value = required_tag.value
                )
            )
            ELSE history.item ->> ('$.fields.origin.' || filter.key) = filter.value
        END, false)
    )"
    )
}

fn collect_links(
    db: &Connection,
    vault_id: &str,
    id: &str,
    direction: &str,
    page: &mut Page,
) -> Result<Result<(), DomainError>, VaultError> {
    let mut sources = db.prepare(
        "SELECT json_remove(history.item, '$.body') FROM current_items AS current
         JOIN item_history AS history USING (id, revision)
         WHERE ?1 <> 'outbound' OR current.id = ?2
         ORDER BY current.id",
    )?;
    let mut rows = sources.query(params![direction, id])?;
    let mut skip = page.offset;
    while let Some(row) = rows.next()? {
        let source = json_column(row, 0)?;
        let source_ref = item_ref(&source);
        let is_outbound = source["id"] == id && direction != "inbound";
        for relation in relationships(&source) {
            if !is_outbound && !(direction != "outbound" && relation.id() == id) {
                continue;
            }
            // V3 allowed unresolved related_to IDs. Preserve them in exact item reads
            // and expose only relationships with a resolvable endpoint here.
            let Ok(target) = relation.resolve(db, vault_id)? else {
                continue;
            };
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let mut edge = json!({
                "relation": relation.name, "source_ref": source_ref, "target_ref": item_ref(&target),
            });
            if let Some(identity) = relation.identity() {
                edge["target_id"] = json!(identity);
            }
            match page.push(edge) {
                Ok(true) => {}
                Ok(false) => return Ok(Ok(())),
                Err(error) => return Ok(Err(error)),
            }
        }
    }
    // Acquisitions follow authored links in the same cursor's offset space.
    collect_acquisition_links(db, vault_id, id, direction, skip, page)
}

fn collect_acquisition_links(
    db: &Connection,
    vault_id: &str,
    id: &str,
    direction: &str,
    skip: i64,
    page: &mut Page,
) -> Result<Result<(), DomainError>, VaultError> {
    let endpoint = match (Kind::from_id(id), direction) {
        (Some(Kind::Source), "outbound" | "both") => "source_id",
        (Some(Kind::Observation), "inbound" | "both") => "id",
        _ => return Ok(Ok(())),
    };
    // The first association is unique by (source_id, id) and carries both revisions.
    let mut query = db.prepare(&format!(
        "SELECT source_id, source_revision, id, revision FROM vault_events
         WHERE subject_type = 'source_observation' AND {endpoint} = ?1
         ORDER BY source_id, id LIMIT ?2 OFFSET ?3",
    ))?;
    let lookahead = (page.limit - page.items.len() + 1) as i64;
    let rows = query.query_map(params![id, lookahead, skip], |row| {
        Ok(json!({
            "relation": "source_observation",
            "source_ref": {
                "vault_id": vault_id, "id": row.get_ref(0)?.as_str()?,
                "revision": row.get::<_, i64>(1)?,
            },
            "target_ref": {
                "vault_id": vault_id, "id": row.get_ref(2)?.as_str()?,
                "revision": row.get::<_, i64>(3)?,
            },
        }))
    })?;
    collect_page(page, rows)
}

pub(super) fn collect_page(
    page: &mut Page,
    rows: impl Iterator<Item = rusqlite::Result<Value>>,
) -> Result<Result<(), DomainError>, VaultError> {
    for row in rows {
        match page.push(row?) {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => return Ok(Err(error)),
        }
    }
    Ok(Ok(()))
}

pub(super) struct Page {
    query_hash: String,
    pub(super) offset: i64,
    limit: usize,
    remaining_bytes: usize,
    items: Vec<Value>,
    truncated: bool,
}

impl Page {
    pub(super) fn new(
        epoch: &str,
        context: &Value,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<Self, DomainError> {
        let query_hash = format!("{:x}", Sha256::digest(json!([epoch, context]).to_string()));
        let offset = match cursor {
            None => 0,
            Some(cursor) => cursor
                .strip_prefix("cv-list.")
                .and_then(|cursor| cursor.split_once('.'))
                .filter(|(hash, _)| *hash == query_hash)
                .and_then(|(_, offset)| offset.parse::<i64>().ok())
                .filter(|offset| (1..i64::MAX - 200).contains(offset))
                .ok_or_else(|| DomainError::validation("cursor does not match this list query"))?,
        };
        Ok(Self {
            query_hash,
            offset,
            limit,
            remaining_bytes: LIST_ITEMS_BYTE_BUDGET,
            items: Vec::new(),
            truncated: false,
        })
    }

    fn push(&mut self, item: Value) -> Result<bool, DomainError> {
        let bytes = item.to_string().len() + 1;
        if self.items.len() == self.limit || bytes > self.remaining_bytes {
            if self.items.is_empty() {
                return Err(DomainError::new(
                    "BUDGET_EXCEEDED",
                    "one list entry exceeds the reply budget",
                ));
            }
            self.truncated = true;
            return Ok(false);
        }
        self.remaining_bytes -= bytes;
        self.items.push(item);
        Ok(true)
    }

    pub(super) fn into_value(self) -> Value {
        let next_cursor = self.truncated.then(|| {
            format!(
                "cv-list.{}.{}",
                self.query_hash,
                self.offset + self.items.len() as i64,
            )
        });
        json!({"items": self.items, "next_cursor": next_cursor, "truncated": self.truncated})
    }
}
