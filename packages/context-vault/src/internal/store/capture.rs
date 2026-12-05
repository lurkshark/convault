use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Store, read_identity};
use crate::{ExecutionFault, MutationReceipt, VaultError};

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
    CreateObservation(Value),
    ArchiveObservation { id: String, expected_revision: i64 },
}

impl Mutation {
    pub(crate) fn operation(&self) -> &'static str {
        match self {
            Self::CreateObservation(_) => "create_item",
            Self::ArchiveObservation { .. } => "set_state",
        }
    }

    fn canonical_arguments(&self) -> String {
        match self {
            Self::CreateObservation(intent) => intent.to_string(),
            Self::ArchiveObservation {
                id,
                expected_revision,
            } => {
                json!({"item_id": id, "state": "archived", "expected_revision": expected_revision})
                    .to_string()
            }
        }
    }

    fn stage(
        self,
        tx: &Transaction<'_>,
        actor: &str,
    ) -> Result<Result<(Value, i64), DomainError>, VaultError> {
        let (change, mut item) = match self {
            Self::CreateObservation(intent) => {
                // Source creation and acquisition associations are outside this slice.
                if intent["fields"].get("source_ref").is_some() {
                    return Ok(Err(DomainError::new(
                        "NOT_FOUND",
                        "source revision was not found",
                    )));
                }
                let (vault_id, _) = read_identity(tx)?;
                let id: String =
                    tx.query_row("SELECT 'obs_' || lower(hex(randomblob(16)))", [], |row| {
                        row.get(0)
                    })?;
                let now = timestamp(tx)?;
                let mut item = intent;
                let body = item["body"].as_str().expect("validated observation body");
                item["fields"]["body_sha256"] = json!(format!("{:x}", Sha256::digest(body)));
                item["schema_version"] = json!("0.4");
                item["vault_id"] = json!(vault_id);
                item["id"] = json!(id);
                item["revision"] = json!(1);
                item["created_by"] = json!(actor);
                item["updated_by"] = json!(actor);
                item["created_at"] = json!(now);
                item["updated_at"] = json!(now);
                ("create", item)
            }
            Self::ArchiveObservation {
                id,
                expected_revision,
            } => {
                let Some(mut item) = read_item(tx, &id, None)? else {
                    return Ok(Err(DomainError::new("NOT_FOUND", "item was not found")));
                };
                if item["revision"] != expected_revision {
                    return Ok(Err(DomainError {
                        code: "REVISION_CONFLICT",
                        message: "the current revision differs from the expected revision",
                        details: json!({"current_ref": item_ref(&item)}),
                    }));
                }
                if item["state"] != "active" {
                    return Ok(Err(DomainError::validation(
                        "only an active Observation can be archived",
                    )));
                }
                let revision = expected_revision.checked_add(1).ok_or_else(|| {
                    super::vault_error(crate::VaultErrorKind::Other, "item revision overflow")
                })?;
                item["revision"] = json!(revision);
                item["state"] = json!("archived");
                item["updated_at"] = json!(timestamp(tx)?);
                item["updated_by"] = json!(actor);
                ("state_change", item)
            }
        };

        let id = item["id"].as_str().expect("stored item id");
        let revision = item["revision"].as_i64().expect("stored item revision");
        tx.execute(
            "INSERT INTO item_history VALUES (?1, ?2, ?3)",
            params![id, revision, item.to_string()],
        )?;
        tx.execute(
            "INSERT INTO current_items VALUES (?1, ?2)
             ON CONFLICT(id) DO UPDATE SET revision = excluded.revision",
            params![id, revision],
        )?;
        let seq = tx.query_row(
            "INSERT INTO item_events (kind, id, revision, change)
             VALUES ('observation', ?1, ?2, ?3) RETURNING seq",
            params![id, revision, change],
            |row| row.get(0),
        )?;
        let mut value = json!({"ref": item_ref(&item), "item": item.take()});
        if change == "create" {
            value["created"] = json!(true);
            value["matched_by"] = json!("new");
        }
        Ok(Ok((value, seq)))
    }
}

pub(crate) struct StoredReceipt {
    pub value: Value,
    pub receipt: MutationReceipt,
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
        Ok(find_receipt(&self.0, actor, request_id)?.map(|(stored, _)| stored))
    }

    pub(crate) fn first_changes(
        &self,
        subscription: &str,
        limit: i64,
    ) -> Result<Value, VaultError> {
        let tx = self.0.unchecked_transaction()?;
        let (vault_id, epoch) = read_identity(&tx)?;
        let high_water: i64 =
            tx.query_row("SELECT coalesce(max(seq), 0) FROM item_events", [], |row| {
                row.get(0)
            })?;
        let items = tx.prepare(
            "SELECT seq, kind, id, revision, change FROM item_events ORDER BY seq LIMIT ?1"
        )?.query_map([limit], |row| Ok(json!({
            "seq": row.get::<_, i64>(0)?, "subject_type": "item", "kind": row.get::<_, String>(1)?,
            "id": row.get::<_, String>(2)?, "revision": row.get::<_, i64>(3)?,
            "change": row.get::<_, String>(4)?
        })))?.collect::<Result<Vec<_>, _>>()?;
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
        fault: Option<ExecutionFault<'_>>,
    ) -> Result<MutationResult, VaultError> {
        let operation = mutation.operation();
        let arguments = mutation.canonical_arguments();
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some((mut stored, original_args)) = find_receipt(&tx, actor, request_id)? {
            let result = if stored.receipt.operation == operation && original_args == arguments {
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
            "INSERT INTO mutation_receipts VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                actor,
                request_id,
                operation,
                arguments,
                value.to_string(),
                seq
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
            receipt: MutationReceipt {
                request_id: request_id.into(),
                operation: operation.into(),
                replayed: false,
                changed: true,
                commit_seq: Some(seq as u64),
            },
        }))
    }
}

fn timestamp(db: &Connection) -> Result<String, VaultError> {
    Ok(
        db.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |row| {
            row.get(0)
        })?,
    )
}

fn item_ref(item: &Value) -> Value {
    json!({"vault_id": item["vault_id"], "id": item["id"], "revision": item["revision"]})
}

fn read_item(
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
) -> Result<Option<(StoredReceipt, String)>, VaultError> {
    Ok(db
        .query_row(
            "SELECT operation, arguments, value, commit_seq FROM mutation_receipts
         WHERE actor = ?1 AND request_id = ?2",
            params![actor, request_id],
            |row| {
                let stored = StoredReceipt {
                    value: json_column(row, 2)?,
                    receipt: MutationReceipt {
                        request_id: request_id.into(),
                        operation: row.get(0)?,
                        changed: true,
                        replayed: false,
                        commit_seq: Some(row.get::<_, i64>(3)? as u64),
                    },
                };
                Ok((stored, row.get(1)?))
            },
        )
        .optional()?)
}

fn json_column(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Value> {
    let text = row.get_ref(column)?.as_str()?;
    serde_json::from_str(text).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(err),
        )
    })
}
