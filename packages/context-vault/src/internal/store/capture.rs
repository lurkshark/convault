use std::fmt::Write;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{
    Store, read_identity,
    records::{Kind, item_value},
    vault_error,
};
use crate::{
    ExecutionFault, MutationReceipt, VaultError, VaultErrorKind, VaultGrant,
    dispatch::{arguments::parse_legacy_mutation, read_envelope},
    limits::callback_reply_fits,
};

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

pub(super) fn migrate_associations(tx: &Transaction<'_>) -> Result<(), VaultError> {
    tx.execute_batch(
        "ALTER TABLE vault_events RENAME TO events_v4;
        CREATE TABLE vault_events (
            seq INTEGER PRIMARY KEY CHECK (seq > 0),
            subject_type TEXT NOT NULL,
            kind TEXT,
            id TEXT,
            revision INTEGER,
            guidance_revision INTEGER REFERENCES guidance_history (revision),
            change TEXT NOT NULL,
            source_id TEXT,
            source_revision INTEGER,
            FOREIGN KEY (id, revision) REFERENCES item_history (id, revision),
            FOREIGN KEY (source_id, source_revision) REFERENCES item_history (id, revision),
            CHECK (
                (subject_type = 'item' AND kind IS NOT NULL AND id IS NOT NULL
                 AND revision IS NOT NULL AND guidance_revision IS NULL
                 AND source_id IS NULL AND source_revision IS NULL)
                OR
                (subject_type = 'guidance' AND kind IS NULL AND id IS NULL
                 AND revision IS NULL AND guidance_revision IS NOT NULL
                 AND source_id IS NULL AND source_revision IS NULL)
                OR
                (subject_type = 'source_observation' AND kind IS 'observation'
                 AND id IS NOT NULL AND revision IS NOT NULL AND guidance_revision IS NULL
                 AND source_id IS NOT NULL AND source_revision IS NOT NULL)
            )
        );
        INSERT INTO vault_events (seq, subject_type, kind, id, revision, guidance_revision, change)
        SELECT seq, subject_type, kind, id, revision, guidance_revision, change FROM events_v4;
        CREATE UNIQUE INDEX source_observation_pair ON vault_events (source_id, id)
        WHERE subject_type = 'source_observation';

        ALTER TABLE mutation_receipts RENAME TO receipts_v4;
        CREATE TABLE mutation_receipts (
            actor TEXT NOT NULL,
            request_id TEXT NOT NULL,
            operation TEXT NOT NULL,
            arguments TEXT NOT NULL,
            value TEXT NOT NULL,
            commit_seq INTEGER REFERENCES vault_events (seq),
            grant TEXT NOT NULL CHECK (grant IN ('work', 'policy')),
            legacy INTEGER NOT NULL DEFAULT 0 CHECK (legacy IN (0, 1)),
            PRIMARY KEY (actor, request_id)
        );
        INSERT INTO mutation_receipts (actor, request_id, operation, arguments, value, commit_seq, grant, legacy)
        SELECT actor, request_id, operation, arguments, value, commit_seq, grant, legacy FROM receipts_v4;
        DROP TABLE receipts_v4;
        DROP TABLE events_v4;

        INSERT INTO vault_events (subject_type, kind, id, revision, change, source_id, source_revision)
        SELECT 'source_observation', 'observation', obs.id, obs.revision, 'associate',
               source.id, source.revision
        FROM vault_events AS event
        JOIN item_history AS obs ON (obs.id, obs.revision) = (event.id, event.revision)
        JOIN item_history AS source
          ON source.id = obs.item ->> '$.fields.source_ref.id'
         AND source.revision = obs.item ->> '$.fields.source_ref.revision'
        WHERE event.subject_type = 'item' AND event.kind = 'observation' AND event.change = 'create'
          AND source.item ->> '$.kind' = 'source'
          AND obs.item ->> '$.fields.source_ref.vault_id' = source.item ->> '$.vault_id'
          AND obs.item ->> '$.vault_id' = source.item ->> '$.vault_id'
        ORDER BY event.seq;",
    )?;
    Ok(())
}

pub(super) fn migrate_receipt_fingerprints(tx: &Transaction<'_>) -> Result<(), VaultError> {
    tx.execute_batch(
        "ALTER TABLE mutation_receipts RENAME TO receipts_v5;
        CREATE TABLE mutation_receipts (
            actor TEXT NOT NULL,
            request_id TEXT NOT NULL,
            operation TEXT NOT NULL,
            fingerprint BLOB NOT NULL CHECK (typeof(fingerprint) = 'blob' AND length(fingerprint) = 32),
            value TEXT NOT NULL,
            commit_seq INTEGER REFERENCES vault_events (seq),
            grant TEXT NOT NULL CHECK (grant IN ('work', 'policy')),
            PRIMARY KEY (actor, request_id)
        );",
    )?;
    {
        let mut select =
            tx.prepare("SELECT rowid, request_id, operation, arguments FROM receipts_v5")?;
        let mut rows = select.query([])?;
        let mut insert = tx.prepare(
            "INSERT INTO mutation_receipts (actor, request_id, operation, fingerprint, value, commit_seq, grant)
             SELECT actor, request_id, operation, ?1, value, commit_seq, grant
             FROM receipts_v5 WHERE rowid = ?2",
        )?;
        while let Some(row) = rows.next()? {
            let request_id: String = row.get(1)?;
            let operation: String = row.get(2)?;
            let mutation = parse_legacy_mutation(&operation, &request_id, json_column(row, 3)?)
                .map_err(|error| {
                    vault_error(
                        VaultErrorKind::Other,
                        format!("invalid legacy receipt arguments: {}", error.message),
                    )
                })?;
            insert.execute(params![mutation.fingerprint(), row.get::<_, i64>(0)?])?;
        }
    }
    tx.execute_batch("DROP TABLE receipts_v5")?;
    Ok(())
}

pub(super) fn associate_source(
    tx: &Transaction<'_>,
    source: &Value,
    observation: &Value,
) -> Result<Option<i64>, VaultError> {
    if source.is_null() {
        return Ok(None);
    }
    Ok(tx.query_row(
        "INSERT INTO vault_events (subject_type, kind, id, revision, change, source_id, source_revision)
         VALUES ('source_observation', 'observation', ?1, ?2, 'associate', ?3, ?4)
         ON CONFLICT (source_id, id) WHERE subject_type = 'source_observation' DO NOTHING
         RETURNING seq",
        params![
            observation["id"].as_str(),
            observation["revision"].as_i64(),
            source["id"].as_str(),
            source["revision"].as_i64(),
        ],
        |row| row.get(0),
    ).optional()?)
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

    pub(super) fn identity_conflict(
        code: &'static str,
        message: &'static str,
        existing_ref: Value,
    ) -> Self {
        Self {
            code,
            message,
            details: json!({"existing_ref": existing_ref}),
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
        note: String,
        replacement_ref: Value,
        revoke_claim: bool,
    },
    ReviseGuidance {
        expected_revision: i64,
        body: String,
    },
    ClaimNextTask {
        capabilities: Value,
        goal_id: Option<String>,
        lease_seconds: i64,
    },
    RenewClaim {
        claim: ClaimAuthority,
        lease_seconds: i64,
    },
    ReleaseClaim {
        claim: ClaimAuthority,
        disposition: String,
        note: String,
    },
    CompleteTask {
        claim: ClaimAuthority,
        expected_revision: i64,
        result_note: String,
        result_refs: Value,
    },
    FinishGoal {
        goal_id: String,
        expected_revision: i64,
        expected_guidance_revision: i64,
        completion_note: String,
        result_refs: Value,
    },
    ReportAttemptEvidence {
        task_id: String,
        attempt_id: String,
        evidence_refs: Value,
        note: String,
    },
    RecordScan {
        report: Value,
    },
    RecordReview {
        review: Value,
    },
}

pub(crate) struct ClaimAuthority {
    pub task_id: String,
    pub attempt_id: String,
    pub token: String,
}

impl Mutation {
    fn checks_reply_budget(&self) -> bool {
        matches!(
            self,
            Self::ClaimNextTask { .. }
                | Self::RenewClaim { .. }
                | Self::ReleaseClaim { .. }
                | Self::SetState {
                    revoke_claim: true,
                    ..
                }
                | Self::ReportAttemptEvidence { .. }
                | Self::CompleteTask { .. }
                | Self::FinishGoal { .. }
                | Self::RecordScan { .. }
                | Self::RecordReview { .. }
        )
    }

    fn operation(&self) -> &'static str {
        match self {
            Self::CreateItem { .. } => "create_item",
            Self::ReviseItem { .. } => "revise_item",
            Self::SetState { .. } => "set_state",
            Self::ReviseGuidance { .. } => "revise_guidance",
            Self::ClaimNextTask { .. } => "claim_next_task",
            Self::RenewClaim { .. } => "renew_claim",
            Self::ReleaseClaim { .. } => "release_claim",
            Self::CompleteTask { .. } => "complete_task",
            Self::FinishGoal { .. } => "finish_goal",
            Self::ReportAttemptEvidence { .. } => "report_attempt_evidence",
            Self::RecordScan { .. } => "record_scan",
            Self::RecordReview { .. } => "record_review",
        }
    }

    fn canonical_arguments(&self) -> Value {
        match self {
            Self::CreateItem { kind, intent } => {
                let mut arguments = intent.clone();
                let object = arguments
                    .as_object_mut()
                    .expect("validated creation intent");
                object.entry("summary").or_insert(Value::Null);
                object.entry("work_key").or_insert(Value::Null);
                if *kind == Kind::Task {
                    arguments["fields"]
                        .as_object_mut()
                        .expect("validated Task fields")
                        .entry("not_before")
                        .or_insert(Value::Null);
                }
                arguments
            }
            Self::ReviseItem {
                id,
                expected_revision,
                changes,
            } => {
                let mut arguments = json!({"item_id": id, "expected_revision": expected_revision, "changes": changes});
                // A supplied fields object replaces the entire authored subset.
                if Kind::from_id(id) == Some(Kind::Task)
                    && let Some(Value::Object(fields)) = arguments["changes"].get_mut("fields")
                {
                    fields.entry("not_before").or_insert(Value::Null);
                }
                arguments
            }
            Self::SetState {
                id,
                expected_revision,
                state,
                note,
                replacement_ref,
                revoke_claim,
            } => json!({
                "item_id": id, "expected_revision": expected_revision, "state": state,
                "note": note, "replacement_ref": replacement_ref,
                "revoke_claim": revoke_claim, "reconcile": false,
            }),
            Self::ReviseGuidance {
                expected_revision,
                body,
            } => json!({"expected_revision": expected_revision, "body": body}),
            Self::ClaimNextTask {
                capabilities,
                goal_id,
                lease_seconds,
            } => json!({
                "capabilities": capabilities, "goal_id": goal_id, "lease_seconds": lease_seconds
            }),
            Self::RenewClaim {
                claim,
                lease_seconds,
            } => json!({
                "task_id": claim.task_id, "attempt_id": claim.attempt_id, "token": claim.token,
                "lease_seconds": lease_seconds,
            }),
            Self::ReleaseClaim {
                claim,
                disposition,
                note,
            } => json!({
                "task_id": claim.task_id, "attempt_id": claim.attempt_id, "token": claim.token,
                "disposition": disposition, "note": note,
            }),
            Self::CompleteTask {
                claim,
                expected_revision,
                result_note,
                result_refs,
            } => json!({
                "task_id": claim.task_id, "attempt_id": claim.attempt_id, "token": claim.token,
                "expected_revision": expected_revision, "result_note": result_note,
                "result_refs": result_refs,
            }),
            Self::FinishGoal {
                goal_id,
                expected_revision,
                expected_guidance_revision,
                completion_note,
                result_refs,
            } => json!({
                "goal_id": goal_id, "expected_revision": expected_revision,
                "expected_guidance_revision": expected_guidance_revision,
                "completion_note": completion_note, "result_refs": result_refs,
            }),
            Self::ReportAttemptEvidence {
                task_id,
                attempt_id,
                evidence_refs,
                note,
            } => json!({
                "task_id": task_id, "attempt_id": attempt_id, "evidence_refs": evidence_refs,
                "note": note,
            }),
            Self::RecordScan { report } => {
                let mut report = report.as_object().expect("validated scan report").clone();
                for key in ["source_ref", "diagnostic", "progress"] {
                    report.entry(key).or_insert(Value::Null);
                }
                json!({"report": report})
            }
            Self::RecordReview { review } => json!({"review": review}),
        }
    }

    // SHA-256 over compact UTF-8 JSON [operation, arguments], with UTF-8 key
    // order and serde_json string escaping. Exact strings and ordinary array
    // order are preserved. Vault, actor, and request ID form the lookup scope.
    fn fingerprint(&self) -> [u8; 32] {
        let mut arguments = self.canonical_arguments();
        arguments.sort_all_objects();
        let mut hash = Sha256::new();
        serde_json::to_writer(&mut hash, &(self.operation(), arguments))
            .expect("validated JSON and an infallible SHA-256 writer");
        hash.finalize().into()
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

const CHANGES_CURSOR_PREFIX: &str = "cv1.";

fn decode_changes_cursor(
    cursor: &str,
    vault_id: &str,
    epoch: &str,
    subscription: &str,
) -> Option<(i64, Option<i64>)> {
    let (pairs, remainder) = cursor
        .strip_prefix(CHANGES_CURSOR_PREFIX)?
        .as_bytes()
        .as_chunks::<2>();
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
    let claims: (String, String, String, Map<String, Value>, i64, Option<i64>) =
        serde_json::from_slice(&bytes).ok()?;
    let (token_vault, token_epoch, token_subscription, filters, position, watermark) = claims;
    if token_vault != vault_id
        || token_epoch != epoch
        || token_subscription != subscription
        || !filters.is_empty()
        || position < 0
        || watermark.is_some_and(|high_water| high_water <= position)
    {
        return None;
    }
    Some((position, watermark))
}

impl Store {
    pub(crate) fn get_item(
        &self,
        id: &str,
        revision: Option<i64>,
    ) -> Result<Option<Value>, VaultError> {
        Ok(read_item(&self.0, id, revision)?.map(item_value))
    }

    pub(crate) fn get_receipt(
        &self,
        actor: &str,
        request_id: &str,
    ) -> Result<Option<StoredReceipt>, VaultError> {
        Ok(find_receipt(&self.0, actor, request_id)?.map(|(stored, _)| stored))
    }

    pub(crate) fn changes(
        &self,
        subscription: &str,
        after_seq: i64,
        cursor: Option<&str>,
        limit: i64,
    ) -> Result<Result<Value, DomainError>, VaultError> {
        let tx = self.0.unchecked_transaction()?;
        let (vault_id, epoch) = read_identity(&tx)?;
        let (after_seq, watermark) = match cursor {
            None => (after_seq, None),
            Some(cursor) => {
                let Some(window) = decode_changes_cursor(cursor, &vault_id, &epoch, subscription)
                else {
                    return Ok(Err(DomainError::validation(
                        "invalid or mismatched changes cursor",
                    )));
                };
                window
            }
        };
        let high_water: i64 = if let Some(high_water) = watermark {
            // A continuation is issued only after returning an event in an unfinished window.
            let endpoints_exist: bool = tx.query_row(
                "SELECT count(*) = 2 FROM vault_events WHERE seq IN (?1, ?2)",
                params![after_seq, high_water],
                |row| row.get(0),
            )?;
            if !endpoints_exist {
                return Ok(Err(DomainError::validation(
                    "changes cursor window does not match the event stream",
                )));
            }
            high_water
        } else {
            tx.query_row(
                "SELECT coalesce(max(seq), 0) FROM vault_events",
                [],
                |row| row.get(0),
            )?
        };
        let items = tx
            .prepare(
                "SELECT seq, subject_type, kind, id, coalesce(revision, guidance_revision), change,
                        source_id, source_revision
                 FROM vault_events WHERE seq > ?1 AND seq <= ?2 ORDER BY seq LIMIT ?3",
            )?
            .query_map(params![after_seq, high_water, limit], |row| {
                let subject_type = row.get_ref(1)?.as_str()?;
                if subject_type == "source_observation" {
                    let source_id = row.get_ref(6)?.as_str()?;
                    return Ok(json!({
                        "seq": row.get::<_, i64>(0)?, "subject_type": subject_type,
                        "source_id": source_id,
                        "source_ref": {
                            "vault_id": vault_id, "id": source_id, "revision": row.get::<_, i64>(7)?
                        },
                        "observation_ref": {
                            "vault_id": vault_id, "id": row.get_ref(3)?.as_str()?,
                            "revision": row.get::<_, i64>(4)?
                        }
                    }));
                }
                let mut event = json!({
                    "seq": row.get::<_, i64>(0)?, "subject_type": subject_type,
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
            .unwrap_or(after_seq);
        let complete = scanned_through >= high_water;
        let cursor = |watermark: Option<i64>| {
            // Preserve the legacy wire format for both cursor purposes.
            let claims = json!([
                vault_id,
                epoch,
                subscription,
                {},
                scanned_through,
                watermark
            ]);
            let mut token = String::from(CHANGES_CURSOR_PREFIX);
            for byte in claims.to_string().bytes() {
                write!(token, "{byte:02x}").expect("writing to a String is infallible");
            }
            token
        };
        Ok(Ok(json!({
            "subscription": subscription, "complete": complete,
            "items": items, "high_water": high_water, "scanned_through": scanned_through,
            "next_cursor": (!complete).then(|| cursor(Some(high_water))),
            "checkpoint_cursor": cursor(None)
        })))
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
        let fingerprint = mutation.fingerprint();
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some((mut stored, original)) = find_receipt(&tx, actor, request_id)? {
            let result = if stored.receipt.operation == operation && original == fingerprint {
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

        let check_reply_budget = mutation.checks_reply_budget();
        let (value, seq) = match mutation.stage(&tx, actor)? {
            Ok(staged) => staged,
            Err(error) => return Ok(MutationResult::Rejected(error)),
        };
        let stored = StoredReceipt {
            value,
            grant,
            receipt: MutationReceipt {
                request_id: request_id.into(),
                operation: operation.into(),
                replayed: false,
                changed: seq.is_some(),
                commit_seq: seq.map(|seq| seq as u64),
            },
        };
        if check_reply_budget
            && !(callback_reply_fits(&stored.envelope())
                && callback_reply_fits(&read_envelope(stored.as_value())))
        {
            tx.rollback()?;
            return Ok(MutationResult::Rejected(DomainError::new(
                "BUDGET_EXCEEDED",
                "mutation or receipt lookup reply exceeds the host callback byte budget",
            )));
        }
        tx.execute(
            "INSERT INTO mutation_receipts (actor, request_id, operation, fingerprint, value, commit_seq, grant)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                actor,
                request_id,
                operation,
                fingerprint,
                stored.value.to_string(),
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
        Ok(MutationResult::Success(stored))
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
) -> Result<Option<(StoredReceipt, [u8; 32])>, VaultError> {
    Ok(db
        .query_row(
            "SELECT operation, fingerprint, value, commit_seq, grant FROM mutation_receipts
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
                Ok((stored, row.get(1)?))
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
