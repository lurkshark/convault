use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{
    Store,
    changes::CheckpointDefinition,
    records::{Kind, item_value},
    vault_error,
};
use crate::{
    ExecutionFault, MutationReceipt, VaultError, VaultErrorKind, VaultGrant,
    dispatch::{
        arguments::{Batch, charge_batch_result, parse_legacy_mutation},
        denied, read_envelope,
    },
    limits::{MAX_CALLBACK_REPLY_BYTES, MAX_CONVERSION_BYTES, callback_reply_fits},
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

pub(super) fn migrate_batch_receipts(tx: &Transaction<'_>) -> Result<(), VaultError> {
    // Keep the existing receipt rows and fingerprints intact on upgrade.
    tx.execute_batch(
        "CREATE TABLE batch_receipt_metadata (
            actor TEXT NOT NULL,
            request_id TEXT NOT NULL,
            first_seq INTEGER REFERENCES vault_events (seq),
            additional_policy INTEGER NOT NULL CHECK (additional_policy IN (0, 1)),
            PRIMARY KEY (actor, request_id),
            FOREIGN KEY (actor, request_id) REFERENCES mutation_receipts (actor, request_id)
        );",
    )?;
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
        reconcile: bool,
    },
    ReviseGuidance {
        expected_revision: i64,
        body: String,
    },
    SaveScript {
        expected_revision: i64,
        definition: Value,
    },
    ClaimNextTask {
        capabilities: Value,
        goal_id: Option<String>,
        lease_seconds: i64,
        task_ref: Option<Value>,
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
    PutCheckpoint {
        definition: CheckpointDefinition,
        expected_version: i64,
        cursor: String,
        reset_reason: Option<String>,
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
                | Self::PutCheckpoint { .. }
                | Self::SaveScript { .. }
        )
    }

    fn operation(&self) -> &'static str {
        match self {
            Self::CreateItem { .. } => "create_item",
            Self::ReviseItem { .. } => "revise_item",
            Self::SetState { .. } => "set_state",
            Self::ReviseGuidance { .. } => "revise_guidance",
            Self::SaveScript { .. } => "save_script",
            Self::ClaimNextTask { .. } => "claim_next_task",
            Self::RenewClaim { .. } => "renew_claim",
            Self::ReleaseClaim { .. } => "release_claim",
            Self::CompleteTask { .. } => "complete_task",
            Self::FinishGoal { .. } => "finish_goal",
            Self::ReportAttemptEvidence { .. } => "report_attempt_evidence",
            Self::RecordScan { .. } => "record_scan",
            Self::RecordReview { .. } => "record_review",
            Self::PutCheckpoint { .. } => "put_checkpoint",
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
                reconcile,
            } => json!({
                "item_id": id, "expected_revision": expected_revision, "state": state,
                "note": note, "replacement_ref": replacement_ref,
                "revoke_claim": revoke_claim, "reconcile": reconcile,
            }),
            Self::ReviseGuidance {
                expected_revision,
                body,
            } => json!({"expected_revision": expected_revision, "body": body}),
            Self::SaveScript {
                expected_revision,
                definition,
            } => {
                let mut arguments = definition.clone();
                arguments["expected_revision"] = json!(expected_revision);
                arguments
            }
            Self::ClaimNextTask {
                capabilities,
                goal_id,
                lease_seconds,
                task_ref,
            } => {
                let mut arguments = json!({
                    "capabilities": capabilities, "goal_id": goal_id, "lease_seconds": lease_seconds
                });
                // Omission must keep the fingerprint of an existing unscoped poll.
                if let Some(reference) = task_ref {
                    arguments["task_ref"] = reference.clone();
                }
                arguments
            }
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
            Self::PutCheckpoint {
                definition,
                expected_version,
                cursor,
                reset_reason,
            } => json!({
                "consumer": definition.consumer, "filters": definition.filters,
                "processor_version": definition.processor_version, "expected_version": expected_version,
                "cursor": cursor, "reset_reason": reset_reason,
            }),
        }
    }

    // SHA-256 over compact UTF-8 JSON [operation, arguments], with UTF-8 key
    // order and serde_json string escaping. Exact strings and ordinary array
    // order are preserved. Vault, actor, and request ID form the lookup scope.
    fn fingerprint(&self) -> [u8; 32] {
        fingerprint(self.operation(), self.canonical_arguments())
    }
}

fn fingerprint(operation: &str, mut arguments: Value) -> [u8; 32] {
    arguments.sort_all_objects();
    let mut hash = Sha256::new();
    serde_json::to_writer(&mut hash, &(operation, arguments))
        .expect("validated JSON and an infallible SHA-256 writer");
    hash.finalize().into()
}

pub(crate) enum MutationRequest {
    Single(Mutation, VaultGrant),
    Batch(Batch),
}

const APPLY_BATCH: &str = "apply_batch";

impl MutationRequest {
    fn operation(&self) -> &'static str {
        match self {
            Self::Single(mutation, _) => mutation.operation(),
            Self::Batch(_) => APPLY_BATCH,
        }
    }

    fn checks_reply_budget(&self) -> bool {
        match self {
            Self::Single(mutation, _) => mutation.checks_reply_budget(),
            Self::Batch(_) => true,
        }
    }

    fn replay(
        self,
        stored: StoredReceipt,
        original: [u8; 32],
        grants: &[VaultGrant],
    ) -> Result<MutationResult, VaultError> {
        if self.operation() != stored.receipt.operation {
            return Ok(idempotency_conflict());
        }
        let matching = match self {
            Self::Single(mutation, _) => mutation.fingerprint() == original,
            Self::Batch(batch) => {
                if !stored.authorized(grants) {
                    return Ok(MutationResult::Rejected(denied()));
                }
                let results = stored.value["results"].as_array().ok_or_else(|| {
                    vault_error(
                        VaultErrorKind::Other,
                        "batch receipt has no ordered results",
                    )
                })?;
                if batch.commands.len() != results.len() {
                    return Ok(idempotency_conflict());
                }

                // Resolve against the committed snapshots. Replaying must never
                // consult current revisions, claim ownership, or checkpoint versions.
                let mut results = results.iter();
                let replay = run_batch(&batch, grants, |_| {
                    Ok(Ok(results.next().expect("matching batch length").clone()))
                })?;
                match replay {
                    Ok(output) => output.fingerprint == original,
                    Err(error) => return Ok(MutationResult::Rejected(error)),
                }
            }
        };
        if matching {
            let mut stored = stored;
            stored.receipt.replayed = true;
            Ok(MutationResult::Success(stored))
        } else {
            Ok(idempotency_conflict())
        }
    }

    fn stage(
        self,
        tx: &Transaction<'_>,
        actor: &str,
        grants: &[VaultGrant],
    ) -> Result<Result<StagedReceipt, DomainError>, VaultError> {
        match self {
            Self::Single(mutation, grant) => {
                let fingerprint = mutation.fingerprint();
                Ok(mutation
                    .stage(tx, actor)?
                    .map(|(value, commit_seq)| StagedReceipt {
                        value,
                        grants: ReceiptGrants::single(grant),
                        fingerprint,
                        commit_seq,
                        first_seq: None,
                    }))
            }
            Self::Batch(batch) => {
                // BEGIN IMMEDIATE keeps this interval exclusive to this batch.
                let previous: i64 = tx.query_row(
                    "SELECT coalesce(max(seq), 0) FROM vault_events",
                    [],
                    |row| row.get(0),
                )?;
                let output = match run_batch(&batch, grants, |mutation| {
                    Ok(mutation.stage(tx, actor)?.map(|(value, _)| value))
                })? {
                    Ok(output) => output,
                    Err(error) => return Ok(Err(error)),
                };
                let (first_seq, commit_seq) = tx.query_row(
                    "SELECT min(seq), max(seq) FROM vault_events WHERE seq > ?1",
                    [previous],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                Ok(Ok(StagedReceipt {
                    value: json!({"results": output.results}),
                    grants: output.grants,
                    fingerprint: output.fingerprint,
                    commit_seq,
                    first_seq,
                }))
            }
        }
    }
}

fn idempotency_conflict() -> MutationResult {
    MutationResult::Rejected(DomainError::new(
        "IDEMPOTENCY_CONFLICT",
        "request ID was used with a different operation or arguments",
    ))
}

struct StagedReceipt {
    value: Value,
    grants: ReceiptGrants,
    fingerprint: [u8; 32],
    commit_seq: Option<i64>,
    first_seq: Option<i64>,
}

#[derive(Default)]
struct ReceiptGrants {
    work: bool,
    policy: bool,
}

impl ReceiptGrants {
    fn single(grant: VaultGrant) -> Self {
        let mut grants = Self::default();
        grants.include(grant);
        grants
    }

    fn include(&mut self, grant: VaultGrant) {
        match grant {
            VaultGrant::Work => self.work = true,
            VaultGrant::Policy => self.policy = true,
            VaultGrant::Read => unreachable!("mutations require a write grant"),
        }
    }
}

struct BatchOutput {
    results: Vec<Value>,
    grants: ReceiptGrants,
    fingerprint: [u8; 32],
}

fn run_batch(
    batch: &Batch,
    grants: &[VaultGrant],
    mut run_child: impl FnMut(Mutation) -> Result<Result<Value, DomainError>, VaultError>,
) -> Result<Result<BatchOutput, DomainError>, VaultError> {
    let mut results = Vec::with_capacity(batch.commands.len());
    let mut canonical = Vec::with_capacity(batch.commands.len());
    let mut aliases = HashMap::new();
    let mut required = ReceiptGrants::default();
    let mut reply_remaining = MAX_CALLBACK_REPLY_BYTES;
    let mut expansion_remaining = MAX_CONVERSION_BYTES;
    for command in &batch.commands {
        let (mutation, grant) =
            match command.mutation(grants, &aliases, &results, &mut expansion_remaining) {
                Ok(child) => child,
                Err(error) => return Ok(Err(error)),
            };
        required.include(grant);
        canonical.push(json!({
            "op": mutation.operation(),
            "as": command.alias,
            "args": mutation.canonical_arguments(),
        }));
        let value = match run_child(mutation)? {
            Ok(value) => value,
            Err(error) => return Ok(Err(error)),
        };
        if let Err(error) = charge_batch_result(&value, &mut reply_remaining) {
            return Ok(Err(error));
        }
        if let Some(alias) = &command.alias {
            aliases.insert(alias.as_str(), results.len());
        }
        results.push(value);
    }
    Ok(Ok(BatchOutput {
        results,
        grants: required,
        fingerprint: fingerprint(APPLY_BATCH, json!({"operations": canonical})),
    }))
}

pub(crate) struct StoredReceipt {
    value: Value,
    pub receipt: MutationReceipt,
    grants: ReceiptGrants,
}

impl StoredReceipt {
    pub(crate) fn authorized(&self, grants: &[VaultGrant]) -> bool {
        (!self.grants.work || grants.contains(&VaultGrant::Work))
            && (!self.grants.policy || grants.contains(&VaultGrant::Policy))
    }

    pub(crate) fn as_value(&self) -> Value {
        json!({"value": self.value, "receipt": self.receipt_json()})
    }

    pub(crate) fn envelope(&self) -> Value {
        json!({"ok": true, "value": self.value, "receipt": self.receipt_json()})
    }

    fn receipt_json(&self) -> Value {
        let receipt = &self.receipt;
        let mut result = json!({
            "request_id": receipt.request_id, "operation": receipt.operation,
            "replayed": receipt.replayed, "changed": receipt.changed,
            "commit_seq": receipt.commit_seq
        });
        if let Some(range) = receipt.seq_range() {
            result["seq_range"] = json!({"first": range.first, "last": range.last});
        }
        result
    }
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
        Ok(read_item(&self.0, id, revision)?.map(item_value))
    }

    pub(crate) fn get_receipt(
        &self,
        actor: &str,
        request_id: &str,
    ) -> Result<Option<StoredReceipt>, VaultError> {
        Ok(find_receipt(&self.0, actor, request_id)?.map(|(stored, _)| stored))
    }

    pub(crate) fn mutate(
        &mut self,
        actor: &str,
        request_id: &str,
        request: MutationRequest,
        grants: &[VaultGrant],
        fault: Option<ExecutionFault<'_>>,
    ) -> Result<MutationResult, VaultError> {
        let operation = request.operation();
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some((stored, original)) = find_receipt(&tx, actor, request_id)? {
            return request.replay(stored, original, grants);
        }

        let check_reply_budget = request.checks_reply_budget();
        let StagedReceipt {
            value,
            grants,
            fingerprint,
            commit_seq,
            first_seq,
        } = match request.stage(&tx, actor, grants)? {
            Ok(staged) => staged,
            Err(error) => {
                tx.rollback()?;
                return Ok(MutationResult::Rejected(error));
            }
        };
        let stored = StoredReceipt {
            value,
            grants,
            receipt: MutationReceipt {
                request_id: request_id.into(),
                operation: operation.into(),
                replayed: false,
                changed: commit_seq.is_some(),
                commit_seq: commit_seq.map(|seq| seq as u64),
                first_seq: first_seq.map(|seq| seq as u64),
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
                commit_seq,
                if stored.grants.work { "work" } else { "policy" },
            ],
        )?;
        if operation == APPLY_BATCH {
            tx.execute(
                "INSERT INTO batch_receipt_metadata (actor, request_id, first_seq, additional_policy)
                 VALUES (?1, ?2, ?3, ?4)",
                params![actor, request_id, first_seq, stored.grants.work && stored.grants.policy],
            )?;
        }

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
            "SELECT receipt.operation, receipt.fingerprint, receipt.value, receipt.commit_seq,
                    receipt.grant, batch.first_seq, batch.additional_policy
             FROM mutation_receipts AS receipt
             LEFT JOIN batch_receipt_metadata AS batch USING (actor, request_id)
             WHERE receipt.actor = ?1 AND receipt.request_id = ?2",
            params![actor, request_id],
            |row| {
                let operation: String = row.get(0)?;
                let seq = row.get::<_, Option<i64>>(3)?.map(|seq| seq as u64);
                let mut grants = ReceiptGrants::single(match row.get_ref(4)?.as_str()? {
                    "work" => VaultGrant::Work,
                    "policy" => VaultGrant::Policy,
                    _ => return Err(rusqlite::Error::InvalidQuery),
                });
                let first_seq = row.get::<_, Option<i64>>(5)?.map(|seq| seq as u64);
                let additional_policy: Option<bool> = row.get(6)?;
                if (operation == APPLY_BATCH) != additional_policy.is_some() {
                    return Err(rusqlite::Error::InvalidQuery);
                }
                grants.policy |= additional_policy.unwrap_or(false);
                let stored = StoredReceipt {
                    grants,
                    value: json_column(row, 2)?,
                    receipt: MutationReceipt {
                        request_id: request_id.into(),
                        operation,
                        changed: seq.is_some(),
                        replayed: false,
                        commit_seq: seq,
                        first_seq,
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
