use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};

use super::{Store, read_identity, records::Kind};
use crate::{ExecutionFault, MutationReceipt, VaultError, VaultGrant};

pub(super) fn migrate(tx: &Transaction<'_>) -> Result<(), VaultError> {
    tx.execute_batch(
        "CREATE TABLE item_history (
            id TEXT NOT NULL,
            revision INTEGER NOT NULL CHECK (revision > 0),
            item TEXT NOT NULL,
            PRIMARY KEY (id, revision)
        );
        CREATE TABLE current_items (
            id TEXT PRIMARY KEY NOT NULL,
            revision INTEGER NOT NULL,
            FOREIGN KEY (id, revision) REFERENCES item_history (id, revision)
        );
        CREATE TABLE item_events (
            seq INTEGER PRIMARY KEY CHECK (seq > 0),
            kind TEXT NOT NULL,
            id TEXT NOT NULL,
            revision INTEGER NOT NULL,
            change TEXT NOT NULL,
            FOREIGN KEY (id, revision) REFERENCES item_history (id, revision)
        );
        CREATE TABLE mutation_receipts (
            actor TEXT NOT NULL,
            request_id TEXT NOT NULL,
            operation TEXT NOT NULL,
            arguments TEXT NOT NULL,
            value TEXT NOT NULL,
            commit_seq INTEGER NOT NULL REFERENCES item_events (seq),
            PRIMARY KEY (actor, request_id)
        );",
    )?;
    Ok(())
}

pub(crate) struct DomainError {
    code: &'static str,
    message: &'static str,
    details: Value,
}

impl DomainError {
    pub(crate) fn new(code: &'static str, message: &'static str) -> Self {
        Self {
            code,
            message,
            details: json!({}),
        }
    }

    pub(crate) fn validation(message: &'static str) -> Self {
        Self::new("VALIDATION_ERROR", message)
    }

    pub(crate) fn not_found() -> Self {
        Self::new("NOT_FOUND", "requested record was not found")
    }

    pub(super) fn revision_conflict(details: Value) -> Self {
        Self {
            code: "REVISION_CONFLICT",
            message: "the current revision differs from the expected revision",
            details,
        }
    }

    pub(crate) fn envelope(self) -> Value {
        json!({
            "ok": false, "receipt": null,
            "error": {
                "code": self.code, "message": self.message,
                "retryable": self.code == "BUSY", "details": self.details
            }
        })
    }
}

pub(crate) enum Mutation {
    CreateItem {
        kind: Kind,
        intent: Value,
    },
    ReviseItem {
        id: String,
        expected_revision: i64,
        changes: serde_json::Map<String, Value>,
    },
    SetState {
        id: String,
        expected_revision: i64,
        state: String,
        note: Value,
        replacement_ref: Value,
    },
    ReviseGuidance {
        expected_revision: i64,
        body: String,
    },
}

impl Mutation {
    fn operation(&self) -> &'static str {
        match self {
            Self::CreateItem { .. } => "create_item",
            Self::ReviseItem { .. } => "revise_item",
            Self::SetState { .. } => "set_state",
            Self::ReviseGuidance { .. } => "revise_guidance",
        }
    }

    fn canonical_arguments(&self) -> String {
        match self {
            Self::CreateItem { intent, .. } => intent.to_string(),
            Self::ReviseItem {
                id,
                expected_revision,
                changes,
            } => json!({"item_id": id, "expected_revision": expected_revision, "changes": changes})
                .to_string(),
            Self::SetState {
                id,
                expected_revision,
                state,
                note,
                replacement_ref,
            } => {
                let mut arguments =
                    json!({"item_id": id, "expected_revision": expected_revision, "state": state});
                if note != "" {
                    arguments["note"] = note.clone();
                }
                if !replacement_ref.is_null() {
                    arguments["replacement_ref"] = replacement_ref.clone();
                }
                arguments.to_string()
            }
            Self::ReviseGuidance {
                expected_revision,
                body,
            } => json!({"expected_revision": expected_revision, "body": body}).to_string(),
        }
    }

    fn matches_legacy_arguments(&self, arguments: &str) -> bool {
        let Self::CreateItem {
            kind: Kind::Observation,
            intent,
        } = self
        else {
            return false;
        };
        // V3 sorted strings by their raw bytes. V4 sorts by their canonical JSON encoding.
        let mut legacy = intent.clone();
        if let Some(tags) = legacy["tags"].as_array_mut() {
            tags.sort_unstable_by(|a, b| a.as_str().cmp(&b.as_str()));
        }
        serde_json::from_str::<Value>(arguments).is_ok_and(|stored| stored == legacy)
    }
}

pub(crate) struct StoredReceipt {
    pub value: Value,
    pub receipt: MutationReceipt,
    pub grant: VaultGrant,
}

impl StoredReceipt {
    pub(crate) fn as_value(&self) -> Value {
        json!({"value": self.value, "receipt": receipt_json(&self.receipt)})
    }

    pub(crate) fn envelope(&self) -> Value {
        json!({"ok": true, "value": self.value, "receipt": receipt_json(&self.receipt)})
    }
}

fn receipt_json(receipt: &MutationReceipt) -> Value {
    json!({
        "request_id": receipt.request_id, "operation": receipt.operation,
        "replayed": receipt.replayed, "changed": receipt.changed,
        "commit_seq": receipt.commit_seq
    })
}

pub(crate) enum MutationResult {
    Success(StoredReceipt),
    Rejected(DomainError),
    NotCommitted(String),
    Unknown(String),
}

impl Store {
    pub(crate) fn get_item(
        &self,
        id: &str,
        revision: Option<i64>,
    ) -> Result<Option<Value>, VaultError> {
        Ok(read_item(&self.0, id, revision)?
            .map(|item| json!({"ref": item_ref(&item), "item": item})))
    }

    pub(crate) fn get_receipt(
        &self,
        actor: &str,
        request_id: &str,
    ) -> Result<Option<StoredReceipt>, VaultError> {
        Ok(find_receipt(&self.0, actor, request_id)?.map(|(stored, _, _)| stored))
    }

    pub(crate) fn first_changes(
        &self,
        subscription: &str,
        limit: i64,
    ) -> Result<Value, VaultError> {
        let tx = self.0.unchecked_transaction()?;
        let (vault_id, epoch) = read_identity(&tx)?;
        let high_water: i64 = tx.query_row(
            "SELECT coalesce(max(seq), 0) FROM vault_events",
            [],
            |row| row.get(0),
        )?;
        let items = tx
            .prepare(
                "SELECT seq, subject_type, kind, id, coalesce(revision, guidance_revision), change
             FROM vault_events ORDER BY seq LIMIT ?1",
            )?
            .query_map([limit], |row| {
                let mut event = json!({
                    "seq": row.get::<_, i64>(0)?, "subject_type": row.get::<_, String>(1)?,
                    "revision": row.get::<_, i64>(4)?, "change": row.get::<_, String>(5)?
                });
                if let Some(kind) = row.get::<_, Option<String>>(2)? {
                    event["kind"] = json!(kind);
                    event["id"] = json!(row.get::<_, String>(3)?);
                }
                Ok(event)
            })?
            .collect::<Result<Vec<_>, _>>()?;
        tx.commit()?;

        let scanned_through = items
            .last()
            .and_then(|event| event["seq"].as_i64())
            .unwrap_or(0);
        let cursor = |watermark: Option<i64>| {
            // The two token purposes retain different state. This slice only issues first pages.
            let claims = json!([
                vault_id,
                epoch,
                subscription,
                {},
                scanned_through,
                watermark
            ]);
            format!(
                "cv1.{}",
                claims
                    .to_string()
                    .bytes()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>()
            )
        };
        Ok(json!({
            "items": items, "high_water": high_water, "scanned_through": scanned_through,
            "next_cursor": (scanned_through < high_water).then(|| cursor(Some(high_water))),
            "checkpoint_cursor": cursor(None)
        }))
    }

    pub(crate) fn mutate(
        &mut self,
        actor: &str,
        request_id: &str,
        mutation: Mutation,
        grant: VaultGrant,
        fault: Option<ExecutionFault<'_>>,
    ) -> Result<MutationResult, VaultError> {
        let operation = mutation.operation();
        let arguments = mutation.canonical_arguments();
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some((mut stored, original_args, legacy)) = find_receipt(&tx, actor, request_id)? {
            let result = if stored.receipt.operation == operation
                && (original_args == arguments
                    || (legacy && mutation.matches_legacy_arguments(&original_args)))
            {
                stored.receipt.replayed = true;
                MutationResult::Success(stored)
            } else {
                MutationResult::Rejected(DomainError::new(
                    "IDEMPOTENCY_CONFLICT",
                    "request ID was used with a different operation or arguments",
                ))
            };
            return Ok(result);
        }

        let (value, seq) = match mutation.stage(&tx, actor)? {
            Ok(staged) => staged,
            Err(error) => return Ok(MutationResult::Rejected(error)),
        };
        tx.execute(
            "INSERT INTO mutation_receipts (actor, request_id, operation, arguments, value, commit_seq, grant)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                actor,
                request_id,
                operation,
                arguments,
                value.to_string(),
                seq,
                if grant == VaultGrant::Policy { "policy" } else { "work" },
            ],
        )?;

        if matches!(fault, Some(ExecutionFault::BeforeCommit { request_id: key }) if key == request_id)
        {
            tx.rollback()?;
            return Ok(MutationResult::NotCommitted(
                "mutation rolled back before commit".into(),
            ));
        }
        // Keep the transaction available to confirm rollback if COMMIT itself fails.
        if let Err(error) = tx.execute_batch("COMMIT") {
            let message = format!("could not commit mutation: {error}");
            return Ok(if !tx.is_autocommit() && tx.rollback().is_ok() {
                MutationResult::NotCommitted(message)
            } else {
                MutationResult::Unknown(message)
            });
        }
        if matches!(fault, Some(ExecutionFault::AfterCommitBeforeReply { request_id: key }) if key == request_id)
        {
            return Ok(MutationResult::Unknown(
                "mutation reply was lost after dispatch".into(),
            ));
        }
        Ok(MutationResult::Success(StoredReceipt {
            value,
            grant,
            receipt: MutationReceipt {
                request_id: request_id.into(),
                operation: operation.into(),
                replayed: false,
                changed: seq.is_some(),
                commit_seq: seq.map(|seq| seq as u64),
            },
        }))
    }
}

pub(super) fn timestamp(db: &Connection) -> Result<String, VaultError> {
    Ok(
        db.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |row| {
            row.get(0)
        })?,
    )
}

pub(super) fn item_ref(item: &Value) -> Value {
    json!({"vault_id": item["vault_id"], "id": item["id"], "revision": item["revision"]})
}

pub(super) fn read_item(
    db: &Connection,
    id: &str,
    revision: Option<i64>,
) -> Result<Option<Value>, VaultError> {
    Ok(db
        .query_row(
            "SELECT item FROM item_history WHERE id = ?1 AND revision = coalesce(
             ?2, (SELECT revision FROM current_items WHERE id = ?1))",
            params![id, revision],
            |row| json_column(row, 0),
        )
        .optional()?)
}

fn find_receipt(
    db: &Connection,
    actor: &str,
    request_id: &str,
) -> Result<Option<(StoredReceipt, String, bool)>, VaultError> {
    Ok(db
        .query_row(
            "SELECT operation, arguments, value, commit_seq, grant, legacy FROM mutation_receipts
         WHERE actor = ?1 AND request_id = ?2",
            params![actor, request_id],
            |row| {
                let seq = row.get::<_, Option<i64>>(3)?.map(|seq| seq as u64);
                let grant = match row.get_ref(4)?.as_str()? {
                    "work" => VaultGrant::Work,
                    "policy" => VaultGrant::Policy,
                    _ => return Err(rusqlite::Error::InvalidQuery),
                };
                let stored = StoredReceipt {
                    grant,
                    value: json_column(row, 2)?,
                    receipt: MutationReceipt {
                        request_id: request_id.into(),
                        operation: row.get(0)?,
                        changed: seq.is_some(),
                        replayed: false,
                        commit_seq: seq,
                    },
                };
                Ok((stored, row.get(1)?, row.get(5)?))
            },
        )
        .optional()?)
}

pub(super) fn json_column(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Value> {
    let text = row.get_ref(column)?.as_str()?;
    serde_json::from_str(text).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(err),
        )
    })
}
