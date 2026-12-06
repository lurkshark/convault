use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{
    Store,
    capture::DomainError,
    discovery::{QueryResult, item_filter_predicate},
    records::{Staged, next_revision},
};
use crate::{VaultError, dispatch::read_envelope, limits::callback_reply_fits};

pub(super) fn migrate(tx: &Transaction<'_>) -> Result<(), VaultError> {
    tx.execute_batch(
        "ALTER TABLE vault_metadata ADD COLUMN changes_cursor_key BLOB;
         UPDATE vault_metadata SET changes_cursor_key = randomblob(32);
         CREATE TABLE consumer_checkpoints (
             consumer TEXT PRIMARY KEY NOT NULL,
             filters TEXT NOT NULL,
             processor_version TEXT NOT NULL,
             version INTEGER NOT NULL CHECK (version > 0),
             cursor TEXT NOT NULL,
             position INTEGER NOT NULL CHECK (position >= 0)
         );",
    )?;
    Ok(())
}

pub(crate) struct CheckpointDefinition {
    pub consumer: String,
    pub filters: Map<String, Value>,
    pub processor_version: String,
}

impl CheckpointDefinition {
    fn value(&self, version: i64, cursor: Option<&str>) -> Value {
        json!({
            "consumer": self.consumer, "filters": self.filters,
            "processor_version": self.processor_version, "version": version, "cursor": cursor,
        })
    }
}

struct Checkpoint {
    filters: String,
    processor_version: String,
    version: i64,
    cursor: String,
    position: i64,
}

impl Checkpoint {
    fn read(db: &Connection, consumer: &str) -> Result<Option<Self>, VaultError> {
        Ok(db
            .query_row(
                "SELECT filters, processor_version, version, cursor, position
             FROM consumer_checkpoints WHERE consumer = ?1",
                [consumer],
                |row| {
                    Ok(Self {
                        filters: row.get(0)?,
                        processor_version: row.get(1)?,
                        version: row.get(2)?,
                        cursor: row.get(3)?,
                        position: row.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    fn matches(&self, filters: &str, processor_version: &str) -> bool {
        self.filters == filters && self.processor_version == processor_version
    }
}

impl Store {
    pub(crate) fn get_checkpoint(&self, definition: &CheckpointDefinition) -> QueryResult {
        let saved = Checkpoint::read(&self.0, &definition.consumer)?;
        let filters = json!(definition.filters).to_string();
        let value = match saved {
            None => definition.value(0, None),
            Some(saved) if saved.matches(&filters, &definition.processor_version) => {
                definition.value(saved.version, Some(&saved.cursor))
            }
            Some(_) => return Ok(Err(definition_changed())),
        };
        Ok(bounded_read(value))
    }

    pub(crate) fn changes(
        &self,
        subscription: &str,
        filters: &Map<String, Value>,
        after_seq: i64,
        cursor: Option<&str>,
        limit: i64,
    ) -> QueryResult {
        let tx = self.0.unchecked_transaction()?;
        let scope = CursorScope::read(&tx, subscription, filters)?;
        let (after_seq, watermark) = match cursor {
            None => (after_seq, None),
            Some(token) => match scope.decode(&tx, token)? {
                Some(cursor) => (cursor.position, cursor.high_water),
                None => return Ok(Err(invalid_cursor())),
            },
        };
        let high_water = match watermark {
            Some(high_water) => high_water,
            None => tx.query_row(
                "SELECT coalesce(max(seq), 0) FROM vault_events",
                [],
                |row| row.get(0),
            )?,
        };
        if after_seq > high_water {
            return Ok(Err(DomainError::validation(
                "after_seq exceeds the event stream high water",
            )));
        }

        let (items, scanned_through) = scan(&tx, &scope, after_seq, high_water, limit)?;
        let complete = scanned_through == high_water;
        tx.commit()?;
        let checkpoint = Cursor {
            position: scanned_through,
            high_water: None,
        };
        let next = (!complete).then(|| {
            scope.encode(Cursor {
                high_water: Some(high_water),
                ..checkpoint
            })
        });
        Ok(bounded_read(json!({
            "subscription": subscription, "complete": complete,
            "items": items, "high_water": high_water, "scanned_through": scanned_through,
            "next_cursor": next, "checkpoint_cursor": scope.encode(checkpoint),
        })))
    }
}

pub(super) fn put_checkpoint(
    tx: &Transaction<'_>,
    definition: &CheckpointDefinition,
    expected_version: i64,
    token: &str,
    reset_reason: Option<&str>,
) -> Staged {
    // The shared mutation transaction holds the writer lock through CAS and receipt creation.
    let saved = Checkpoint::read(tx, &definition.consumer)?;
    if saved.as_ref().map_or(0, |saved| saved.version) != expected_version {
        return Ok(Err(DomainError::new(
            "CHECKPOINT_CONFLICT",
            "the current checkpoint version differs from the expected version",
        )));
    }
    let filters = json!(definition.filters).to_string();
    if reset_reason.is_none()
        && saved
            .as_ref()
            .is_some_and(|saved| !saved.matches(&filters, &definition.processor_version))
    {
        return Ok(Err(definition_changed()));
    }
    let scope = CursorScope::read(tx, &definition.consumer, &definition.filters)?;
    let Some(cursor) = scope
        .decode(tx, token)?
        .filter(|cursor| cursor.high_water.is_none())
    else {
        return Ok(Err(invalid_cursor()));
    };
    if reset_reason.is_none() && saved.is_some_and(|saved| cursor.position < saved.position) {
        return Ok(Err(DomainError::validation(
            "rewinding requires a reset_reason",
        )));
    }

    let version = next_revision(expected_version)?;
    tx.execute(
        "INSERT INTO consumer_checkpoints (consumer, filters, processor_version, version, cursor, position)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (consumer) DO UPDATE SET filters = excluded.filters,
             processor_version = excluded.processor_version, version = excluded.version,
             cursor = excluded.cursor, position = excluded.position",
        params![definition.consumer, filters, definition.processor_version, version, token, cursor.position],
    )?;
    Ok(Ok((definition.value(version, Some(token)), None)))
}

fn scan(
    db: &Connection,
    scope: &CursorScope<'_>,
    after_seq: i64,
    high_water: i64,
    limit: i64,
) -> Result<(Vec<Value>, i64), VaultError> {
    let predicate = item_filter_predicate(
        "CASE WHEN event.subject_type = 'source_observation' THEN event.source_id = filter.value
         ELSE EXISTS (
             SELECT 1 FROM vault_events AS association
             WHERE association.subject_type = 'source_observation'
               AND association.source_id = filter.value AND association.id = event.id
               AND association.seq <= event.seq
         ) OR EXISTS (
             SELECT 1 FROM item_history AS source
             WHERE source.id = filter.value
               AND source.id = history.item ->> '$.fields.source_ref.id'
               AND source.revision = history.item ->> '$.fields.source_ref.revision'
               AND source.item ->> '$.kind' = 'source'
               AND source.item ->> '$.vault_id' = history.item ->> '$.fields.source_ref.vault_id'
               AND source.item ->> '$.vault_id' = history.item ->> '$.vault_id'
         ) END",
    );
    // Apply the row limit before matching so even a page with no matches advances.
    let mut query = db.prepare(&format!(
        "WITH scanned AS MATERIALIZED (
             SELECT * FROM vault_events WHERE seq > ?2 AND seq <= ?3 ORDER BY seq LIMIT ?4
         )
         SELECT event.seq, event.subject_type, event.kind, event.id,
                coalesce(event.revision, event.guidance_revision) AS revision,
                event.change, event.source_id, event.source_revision,
                CASE WHEN ?1 = '{{}}' THEN true ELSE history.item IS NOT NULL AND {predicate} END AS matches
         FROM scanned AS event
         LEFT JOIN item_history AS history
           ON ?1 <> '{{}}' AND (history.id, history.revision) = (event.id, event.revision)
         ORDER BY event.seq",
    ))?;
    let mut rows = query.query(params![
        json!(scope.filters).to_string(),
        after_seq,
        high_water,
        limit
    ])?;
    let mut items = Vec::new();
    let mut position = after_seq;
    while let Some(row) = rows.next()? {
        position = row.get("seq")?;
        if row.get::<_, bool>("matches")? {
            items.push(event_value(row, &scope.vault_id, position)?);
        }
    }
    Ok((items, position))
}

fn event_value(row: &Row<'_>, vault_id: &str, seq: i64) -> rusqlite::Result<Value> {
    let subject_type = row.get_ref("subject_type")?.as_str()?;
    let revision: i64 = row.get("revision")?;
    if subject_type == "source_observation" {
        let source_id = row.get_ref("source_id")?.as_str()?;
        return Ok(json!({
            "seq": seq, "subject_type": subject_type, "source_id": source_id,
            "source_ref": {
                "vault_id": vault_id, "id": source_id, "revision": row.get::<_, i64>("source_revision")?
            },
            "observation_ref": {
                "vault_id": vault_id, "id": row.get_ref("id")?.as_str()?, "revision": revision,
            },
        }));
    }
    let mut event = json!({
        "seq": seq, "subject_type": subject_type, "revision": revision,
        "change": row.get_ref("change")?.as_str()?,
    });
    if let Some(kind) = row.get::<_, Option<String>>("kind")? {
        event["kind"] = json!(kind);
        event["id"] = json!(row.get_ref("id")?.as_str()?);
    }
    Ok(event)
}

#[derive(Clone, Copy)]
struct Cursor {
    position: i64,
    // An unfinished window carries its high water. A checkpoint carries only the position.
    high_water: Option<i64>,
}

struct CursorScope<'a> {
    vault_id: String,
    epoch: String,
    key: [u8; 32],
    subscription: &'a str,
    filters: &'a Map<String, Value>,
}

impl<'a> CursorScope<'a> {
    fn read(
        db: &Connection,
        subscription: &'a str,
        filters: &'a Map<String, Value>,
    ) -> Result<Self, VaultError> {
        Ok(db.query_row(
            "SELECT vault_id, instance_epoch, changes_cursor_key FROM vault_metadata WHERE singleton = 1",
            [],
            |row| Ok(Self {
                vault_id: row.get(0)?, epoch: row.get(1)?, key: row.get(2)?, subscription, filters,
            }),
        )?)
    }

    fn encode(&self, cursor: Cursor) -> String {
        let position = cursor.position;
        let high_water = cursor
            .high_water
            .map_or_else(|| "-".into(), |seq| seq.to_string());
        format!("cv2.{position}.{high_water}.{}", self.signature(cursor))
    }

    fn decode(&self, db: &Connection, token: &str) -> Result<Option<Cursor>, VaultError> {
        let Some(cursor) = self.claims(token) else {
            return Ok(None);
        };
        if cursor.position < 0
            || cursor
                .high_water
                .is_some_and(|high_water| cursor.position == 0 || high_water <= cursor.position)
        {
            return Ok(None);
        }
        let valid: bool = db.query_row(
            "SELECT (?1 = 0 OR EXISTS (SELECT 1 FROM vault_events WHERE seq = ?1))
                AND (?2 IS NULL OR EXISTS (SELECT 1 FROM vault_events WHERE seq = ?2))",
            params![cursor.position, cursor.high_water],
            |row| row.get(0),
        )?;
        Ok(valid.then_some(cursor))
    }

    fn claims(&self, token: &str) -> Option<Cursor> {
        if let Some(token) = token.strip_prefix("cv2.") {
            let (position, rest) = token.split_once('.')?;
            let (high_water, signature) = rest.split_once('.')?;
            let cursor = Cursor {
                position: position.parse().ok()?,
                high_water: if high_water == "-" {
                    None
                } else {
                    Some(high_water.parse().ok()?)
                },
            };
            return (signature == self.signature(cursor)).then_some(cursor);
        }
        if !self.filters.is_empty() {
            return None;
        }
        let (pairs, remainder) = token.strip_prefix("cv1.")?.as_bytes().as_chunks::<2>();
        if !remainder.is_empty() {
            return None;
        }
        let bytes = pairs
            .iter()
            .map(|&[high, low]| {
                let high = char::from(high).to_digit(16)? as u8;
                let low = char::from(low).to_digit(16)? as u8;
                Some((high << 4) | low)
            })
            .collect::<Option<Vec<_>>>()?;
        let (vault_id, epoch, subscription, filters, position, high_water): (
            String,
            String,
            String,
            Map<String, Value>,
            i64,
            Option<i64>,
        ) = serde_json::from_slice(&bytes).ok()?;
        (vault_id == self.vault_id
            && epoch == self.epoch
            && subscription == self.subscription
            && filters.is_empty())
        .then_some(Cursor {
            position,
            high_water,
        })
    }

    fn signature(&self, cursor: Cursor) -> String {
        sign_cursor(&self.key, |inner| {
            serde_json::to_writer(
                inner,
                &(
                    &self.vault_id,
                    &self.epoch,
                    self.subscription,
                    self.filters,
                    cursor.position,
                    cursor.high_water,
                ),
            )
            .expect("cursor claims serialize into a SHA-256 writer");
        })
    }
}

pub(super) fn sign_cursor(key: &[u8; 32], write_claims: impl FnOnce(&mut Sha256)) -> String {
    // HMAC-SHA-256 authenticates the scope, position and purpose of a cursor.
    let mut inner_pad = [0x36; 64];
    let mut outer_pad = [0x5c; 64];
    for (index, byte) in key.iter().enumerate() {
        inner_pad[index] ^= byte;
        outer_pad[index] ^= byte;
    }
    let mut inner = Sha256::new().chain_update(inner_pad);
    write_claims(&mut inner);
    let digest = Sha256::new()
        .chain_update(outer_pad)
        .chain_update(inner.finalize())
        .finalize();
    format!("{digest:x}")
}

fn invalid_cursor() -> DomainError {
    DomainError::validation("invalid changes cursor scope, purpose, or position")
}

fn definition_changed() -> DomainError {
    DomainError::new(
        "DEFINITION_CHANGED",
        "checkpoint filters or processor_version differ",
    )
}

fn bounded_read(value: Value) -> Result<Value, DomainError> {
    if callback_reply_fits(&read_envelope(value.clone())) {
        Ok(value)
    } else {
        Err(DomainError::new(
            "BUDGET_EXCEEDED",
            "changes or checkpoint reply exceeds the host callback byte budget",
        ))
    }
}
