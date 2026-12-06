use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::{Value, json};

use super::{
    Store,
    capture::{DomainError, associate_source, read_item},
    clock::UtcInstant,
    read_identity,
    records::{Staged, next_revision},
};
use crate::{VaultError, dispatch::read_envelope, limits::callback_reply_fits};

pub(super) fn migrate(tx: &Transaction<'_>) -> Result<(), VaultError> {
    tx.execute_batch(
        "CREATE TABLE source_scans (
            scan_id TEXT PRIMARY KEY NOT NULL,
            source_id TEXT,
            source_revision INTEGER,
            report TEXT NOT NULL,
            recorded_by TEXT NOT NULL,
            recorded_at TEXT NOT NULL,
            CHECK ((source_id IS NULL) = (source_revision IS NULL)),
            FOREIGN KEY (source_id, source_revision) REFERENCES item_history (id, revision)
        );
        CREATE TABLE source_progress (
            source_id TEXT NOT NULL,
            stream TEXT NOT NULL,
            purpose TEXT NOT NULL,
            parameters TEXT NOT NULL,
            source_revision INTEGER NOT NULL,
            progress_revision INTEGER NOT NULL CHECK (progress_revision > 0),
            cursor TEXT,
            PRIMARY KEY (source_id, stream, purpose, parameters),
            FOREIGN KEY (source_id, source_revision) REFERENCES item_history (id, revision)
        );",
    )?;
    Ok(())
}

struct Scope<'a> {
    source_id: &'a str,
    stream: &'a str,
    purpose: &'a str,
    parameters: &'a Value,
}

impl<'a> Scope<'a> {
    fn new(source_id: &'a str, fields: &'a Value) -> Self {
        Self {
            source_id,
            stream: fields["stream"].as_str().expect("validated scan stream"),
            purpose: fields["purpose"].as_str().expect("validated scan purpose"),
            parameters: &fields["parameters"],
        }
    }

    fn read(&self, db: &Connection) -> Result<Option<(i64, Progress)>, VaultError> {
        Ok(db
            .query_row(
                "SELECT current.revision, progress.source_revision,
                        coalesce(progress.progress_revision, 0), progress.cursor
                 FROM current_items AS current
                 LEFT JOIN source_progress AS progress
                   ON progress.source_id = current.id
                  AND progress.stream = ?2 AND progress.purpose = ?3 AND progress.parameters = ?4
                 WHERE current.id = ?1",
                params![
                    self.source_id,
                    self.stream,
                    self.purpose,
                    self.parameters.to_string()
                ],
                |row| {
                    Ok((
                        row.get(0)?,
                        Progress {
                            source_revision: row.get(1)?,
                            revision: row.get(2)?,
                            cursor: row.get(3)?,
                        },
                    ))
                },
            )
            .optional()?)
    }

    fn latest_scan(
        &self,
        db: &Connection,
        current_ref: &Value,
        active: bool,
        complete_only: bool,
    ) -> Result<Option<Value>, VaultError> {
        Ok(db
            .query_row(
                "SELECT scan_id, source_revision, recorded_at,
                    report ->> '$.outcome', report ->> '$.coverage'
             FROM source_scans
             WHERE source_id = ?1 AND report ->> '$.stream' = ?2
               AND report ->> '$.purpose' = ?3 AND report -> '$.parameters' = ?4
               AND (NOT ?5 OR report ->> '$.outcome' = 'complete')
             ORDER BY rowid DESC LIMIT 1",
                params![
                    self.source_id,
                    self.stream,
                    self.purpose,
                    self.parameters.to_string(),
                    complete_only
                ],
                |row| {
                    let revision: i64 = row.get(1)?;
                    Ok(json!({
                        "scan_id": row.get_ref(0)?.as_str()?,
                        "recorded_at": row.get_ref(2)?.as_str()?,
                        "outcome": row.get_ref(3)?.as_str()?,
                        "coverage": row.get_ref(4)?.as_str()?,
                        "source_ref": {
                            "vault_id": current_ref["vault_id"], "id": self.source_id,
                            "revision": revision,
                        },
                        "definition_compatible": active && current_ref["revision"] == revision,
                    }))
                },
            )
            .optional()?)
    }

    fn advance(
        &self,
        tx: &Transaction<'_>,
        source: &Value,
        requested: &Value,
    ) -> Result<Result<Value, DomainError>, VaultError> {
        let source_revision = source["revision"].as_i64().expect("stored Source revision");
        let Some((current_revision, previous)) = self.read(tx)? else {
            return Ok(Err(DomainError::not_found()));
        };
        if current_revision != source_revision || source["state"] != "active" {
            return Ok(Err(DomainError::new(
                "DEFINITION_CHANGED",
                "advancement requires a current active Source revision",
            )));
        }
        if requested["expected_progress_revision"] != previous.revision {
            return Ok(Err(DomainError::new(
                "CHECKPOINT_CONFLICT",
                "the current progress revision differs from the expected revision",
            )));
        }
        if requested["progress_mode"] == "continue"
            && previous.source_revision != Some(source_revision)
        {
            return Ok(Err(DomainError::new(
                "DEFINITION_CHANGED",
                "continue requires a compatible Source progress binding",
            )));
        }

        // The receipt transaction holds the writer lock from the read through this update.
        let revision = next_revision(previous.revision)?;
        let cursor = requested["cursor_after"].as_str();
        tx.execute(
            "INSERT INTO source_progress
                (source_id, stream, purpose, parameters, source_revision, progress_revision, cursor)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (source_id, stream, purpose, parameters) DO UPDATE SET
                source_revision = excluded.source_revision,
                progress_revision = excluded.progress_revision,
                cursor = excluded.cursor",
            params![
                self.source_id,
                self.stream,
                self.purpose,
                self.parameters.to_string(),
                source_revision,
                revision,
                cursor,
            ],
        )?;
        let progress = Progress {
            source_revision: Some(source_revision),
            revision,
            cursor: cursor.map(str::to_owned),
        };
        Ok(Ok(progress.value(self, &source["vault_id"])))
    }
}

struct Progress {
    source_revision: Option<i64>,
    revision: i64,
    cursor: Option<String>,
}

impl Progress {
    fn value(&self, scope: &Scope<'_>, vault_id: &Value) -> Value {
        let source_ref = self.source_revision.map(
            |revision| json!({"vault_id": vault_id, "id": scope.source_id, "revision": revision}),
        );
        json!({
            "source_id": scope.source_id, "stream": scope.stream, "purpose": scope.purpose,
            "parameters": scope.parameters, "source_ref": source_ref,
            "progress_revision": self.revision, "cursor": self.cursor,
        })
    }
}

impl Store {
    pub(crate) fn get_source_progress(
        &self,
        fields: &Value,
        include_scans: bool,
    ) -> Result<Result<Value, DomainError>, VaultError> {
        let source_id = fields["source_id"].as_str().expect("validated Source ID");
        let scope = Scope::new(source_id, fields);
        let tx = self.0.unchecked_transaction()?;
        let Some((revision, progress)) = scope.read(&tx)? else {
            return Ok(Err(DomainError::not_found()));
        };
        let (vault_id, _) = read_identity(&tx)?;
        let mut value = progress.value(&scope, &json!(vault_id));
        if include_scans {
            let state: String = tx.query_row(
                "SELECT item ->> '$.state' FROM item_history WHERE id = ?1 AND revision = ?2",
                params![source_id, revision],
                |row| row.get(0),
            )?;
            let current_ref = json!({"vault_id": vault_id, "id": source_id, "revision": revision});
            let active = state == "active";
            let latest_scan = scope.latest_scan(&tx, &current_ref, active, false)?;
            let latest_complete = match &latest_scan {
                Some(scan) if scan["outcome"] == "complete" => latest_scan.clone(),
                Some(_) => scope.latest_scan(&tx, &current_ref, active, true)?,
                None => None,
            };
            value["checked_at"] = json!(UtcInstant::now(&tx)?.timestamp());
            value["current_source_ref"] = current_ref;
            value["source_state"] = json!(state);
            value["latest_scan"] = json!(latest_scan);
            value["latest_complete"] = json!(latest_complete);
        }
        tx.commit()?;
        if !callback_reply_fits(&read_envelope(value.clone())) {
            return Ok(Err(DomainError::new(
                "BUDGET_EXCEEDED",
                "source progress reply exceeds the host callback byte budget",
            )));
        }
        Ok(Ok(value))
    }
}

pub(super) fn record(tx: &Transaction<'_>, actor: &str, report: Value) -> Staged {
    let (vault_id, _) = read_identity(tx)?;
    let source_ref = &report["source_ref"];
    let source_id = source_ref["id"].as_str();
    let source_revision = source_ref["revision"].as_i64();
    let observation_refs = report["observation_refs"]
        .as_array()
        .expect("validated refs");
    if (!source_ref.is_null() && source_ref["vault_id"] != vault_id)
        || observation_refs
            .iter()
            .any(|reference| reference["vault_id"] != vault_id)
    {
        return Ok(Err(DomainError::validation(
            "scan reference belongs to a different vault",
        )));
    }
    let source = if let Some(id) = source_id {
        let Some(source) = read_item(tx, id, source_revision)? else {
            return Ok(Err(DomainError::not_found()));
        };
        Some(source)
    } else {
        None
    };
    // Ref shape and Observation IDs were checked at dispatch. Resolve each
    // revision by key without reading the captured bodies.
    let missing: bool = tx.query_row(
        "SELECT EXISTS (
            SELECT 1 FROM json_each(?1) AS ref
            WHERE NOT EXISTS (
                SELECT 1 FROM item_history
                WHERE id = ref.value ->> '$.id' AND revision = ref.value ->> '$.revision'
            )
        )",
        [report["observation_refs"].to_string()],
        |row| row.get(0),
    )?;
    if missing {
        return Ok(Err(DomainError::not_found()));
    }

    let requested = &report["progress"];
    let progress = if requested.is_null() {
        Value::Null
    } else {
        let scope = Scope::new(source_id.expect("advancement requires a Source"), &report);
        let source = source.as_ref().expect("validated Source revision");
        match scope.advance(tx, source, requested)? {
            Ok(progress) => progress,
            Err(error) => return Ok(Err(error)),
        }
    };
    let now = UtcInstant::now(tx)?.timestamp();
    let scan_id: String = tx.query_row(
        "INSERT INTO source_scans (scan_id, source_id, source_revision, report, recorded_by, recorded_at)
         VALUES ('scan_' || lower(hex(randomblob(16))), ?1, ?2, ?3, ?4, ?5)
         RETURNING scan_id",
        params![source_id, source_revision, report.to_string(), actor, now],
        |row| row.get(0),
    )?;
    let mut commit_seq = None;
    if !source_ref.is_null() {
        for observation_ref in observation_refs {
            if let Some(seq) = associate_source(tx, source_ref, observation_ref)? {
                commit_seq = Some(seq);
            }
        }
    }
    Ok(Ok((
        json!({
            "scan_id": scan_id, "report": report, "recorded_by": actor,
            "recorded_at": now, "progress": progress,
        }),
        commit_seq,
    )))
}
