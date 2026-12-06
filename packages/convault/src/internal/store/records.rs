use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{
    Store,
    capture::{
        DomainError, Mutation, associate_source, item_ref, json_column, read_item, timestamp,
    },
    changes, claims,
    clock::UtcInstant,
    discovery::QueryResult,
    read_identity, reviews, scans, scripts, vault_error,
};
use crate::{
    VaultError, VaultErrorKind,
    dispatch::{arguments::item_body_fits, read_envelope},
    limits::callback_reply_fits,
};

pub(super) fn migrate(tx: &Transaction<'_>) -> Result<(), VaultError> {
    tx.execute_batch(
        "CREATE TABLE guidance_history (
            revision INTEGER PRIMARY KEY CHECK (revision > 0),
            body TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            updated_by TEXT NOT NULL
        );
        INSERT INTO guidance_history
        VALUES (1, '', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 'system');

        CREATE TABLE vault_events (
            seq INTEGER PRIMARY KEY CHECK (seq > 0),
            subject_type TEXT NOT NULL,
            kind TEXT,
            id TEXT,
            revision INTEGER,
            guidance_revision INTEGER REFERENCES guidance_history (revision),
            change TEXT NOT NULL,
            FOREIGN KEY (id, revision) REFERENCES item_history (id, revision),
            CHECK (
                (subject_type = 'item' AND kind IS NOT NULL AND id IS NOT NULL
                 AND revision IS NOT NULL AND guidance_revision IS NULL)
                OR
                (subject_type = 'guidance' AND kind IS NULL AND id IS NULL
                 AND revision IS NULL AND guidance_revision IS NOT NULL)
            )
        );
        INSERT INTO vault_events (seq, subject_type, kind, id, revision, change)
        SELECT seq, 'item', kind, id, revision, change FROM item_events;

        ALTER TABLE mutation_receipts RENAME TO receipts_v3;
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
        INSERT INTO mutation_receipts
        SELECT actor, request_id, operation, arguments, value, commit_seq, 'work', 1
        FROM receipts_v3;

        CREATE TABLE item_creation_intents (
            id TEXT PRIMARY KEY REFERENCES current_items (id),
            arguments TEXT NOT NULL
        );
        INSERT INTO item_creation_intents
        SELECT events.id, receipts.arguments
        FROM receipts_v3 AS receipts JOIN item_events AS events ON events.seq = receipts.commit_seq
        WHERE receipts.operation = 'create_item';

        DROP TABLE receipts_v3;
        DROP TABLE item_events;",
    )?;
    Ok(())
}

pub(super) fn migrate_identities(tx: &Transaction<'_>) -> Result<(), VaultError> {
    tx.execute_batch(
        "CREATE TABLE item_identities (
            identity TEXT PRIMARY KEY NOT NULL,
            id TEXT NOT NULL UNIQUE REFERENCES item_creation_intents (id)
        );",
    )?;
    // Creation sequence makes the first committed item canonical for existing
    // duplicates. All other item IDs, revisions and receipts remain valid.
    let mut creations = tx.prepare(
        "SELECT event.id, intent.arguments FROM vault_events AS event
         JOIN item_creation_intents AS intent ON intent.id = event.id
         WHERE event.subject_type = 'item' AND event.change = 'create'
           AND event.kind IN ('observation', 'goal', 'task')
         ORDER BY event.seq",
    )?;
    let mut rows = creations.query([])?;
    let mut insert =
        tx.prepare("INSERT INTO item_identities VALUES (?1, ?2) ON CONFLICT(identity) DO NOTHING")?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let intent = json_column(row, 1)?;
        let kind = item_kind(&intent);
        let hash = (kind == Kind::Observation).then(|| body_hash(&intent));
        if let Some(identity) = creation_identity(kind, &intent, hash.as_deref()) {
            insert.execute(params![identity, id])?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Kind {
    Source,
    Observation,
    Concern,
    Assessment,
    Goal,
    Task,
}

impl Kind {
    pub(crate) const ALL: [Self; 6] = [
        Self::Source,
        Self::Observation,
        Self::Concern,
        Self::Assessment,
        Self::Goal,
        Self::Task,
    ];

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        let (prefix, _) = id.split_once('_')?;
        Self::ALL.into_iter().find(|kind| kind.prefix() == prefix)
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Observation => "observation",
            Self::Concern => "concern",
            Self::Assessment => "assessment",
            Self::Goal => "goal",
            Self::Task => "task",
        }
    }

    pub(super) fn prefix(self) -> &'static str {
        match self {
            Self::Source => "src",
            Self::Observation => "obs",
            Self::Concern => "con",
            Self::Assessment => "asm",
            Self::Goal => "gol",
            Self::Task => "tsk",
        }
    }

    pub(crate) fn is_work(self) -> bool {
        matches!(self, Self::Goal | Self::Task)
    }

    pub(crate) fn initial_state(self) -> &'static str {
        if self == Self::Task {
            "ready"
        } else {
            "active"
        }
    }

    pub(crate) fn valid_initial_state(self, state: &str) -> bool {
        state == self.initial_state()
            || match self {
                Self::Source | Self::Concern | Self::Goal => state == "paused",
                Self::Task => state == "blocked",
                _ => false,
            }
    }

    pub(crate) fn valid_state(self, state: &str) -> bool {
        self.valid_initial_state(state)
            || match self {
                Self::Source | Self::Observation | Self::Concern => state == "archived",
                Self::Assessment => matches!(state, "superseded" | "retracted"),
                Self::Goal => matches!(state, "done" | "cancelled"),
                Self::Task => matches!(state, "claimed" | "done" | "cancelled"),
            }
    }
}

pub(super) type Staged = Result<Result<(Value, Option<i64>), DomainError>, VaultError>;

impl Mutation {
    pub(super) fn stage(self, tx: &Transaction<'_>, actor: &str) -> Staged {
        match self {
            Self::CreateItem { kind, intent } => create(tx, actor, kind, intent),
            Self::ClaimNextTask {
                capabilities,
                goal_id,
                lease_seconds,
                task_ref,
            } => claims::claim(
                tx,
                actor,
                &capabilities,
                goal_id.as_deref(),
                lease_seconds,
                task_ref.as_ref(),
            ),
            Self::RenewClaim {
                claim,
                lease_seconds,
            } => claims::renew(tx, actor, &claim, lease_seconds),
            Self::ReleaseClaim {
                claim,
                disposition,
                note,
            } => claims::release(tx, actor, &claim, &disposition, &note),
            Self::CompleteTask {
                claim,
                expected_revision,
                result_note,
                result_refs,
            } => claims::complete(
                tx,
                actor,
                &claim,
                expected_revision,
                &result_note,
                result_refs,
            ),
            Self::FinishGoal {
                goal_id,
                expected_revision,
                expected_guidance_revision,
                completion_note,
                result_refs,
            } => edit_current(tx, &goal_id, expected_revision, |goal| {
                finish_goal(
                    tx,
                    actor,
                    goal,
                    expected_guidance_revision,
                    &completion_note,
                    result_refs,
                )
            }),
            Self::ReportAttemptEvidence {
                task_id,
                attempt_id,
                evidence_refs,
                note,
            } => claims::report_evidence(tx, actor, &task_id, &attempt_id, &evidence_refs, &note),
            Self::RecordScan { report } => scans::record(tx, actor, report),
            Self::RecordReview { review } => reviews::record(tx, actor, review),
            Self::PutCheckpoint {
                definition,
                expected_version,
                cursor,
                reset_reason,
            } => changes::put_checkpoint(
                tx,
                &definition,
                expected_version,
                &cursor,
                reset_reason.as_deref(),
            ),
            Self::ReviseGuidance {
                expected_revision,
                body,
            } => revise_guidance(tx, actor, expected_revision, &body),
            Self::SaveScript {
                expected_revision,
                definition,
            } => scripts::save(tx, actor, expected_revision, definition),
            Self::ReviseItem {
                id,
                expected_revision,
                changes,
            } => edit_current(tx, &id, expected_revision, |item| {
                revise(tx, actor, item, changes)
            }),
            Self::SetState {
                id,
                expected_revision,
                state,
                note,
                replacement_ref,
                revoke_claim,
                reconcile,
            } => edit_current(tx, &id, expected_revision, |item| {
                if revoke_claim {
                    claims::revoke(tx, actor, item, &state, &note)
                } else {
                    set_state(tx, actor, item, &state, replacement_ref, &note, reconcile)
                }
            }),
        }
    }
}

pub(super) fn edit_current(
    tx: &Transaction<'_>,
    id: &str,
    expected_revision: i64,
    edit: impl FnOnce(Value) -> Staged,
) -> Staged {
    let Some(item) = read_item(tx, id, None)? else {
        return Ok(Err(DomainError::not_found()));
    };
    if item["revision"] != expected_revision {
        return Ok(Err(DomainError::revision_conflict(
            json!({"current_ref": item_ref(&item)}),
        )));
    }
    edit(item)
}

fn create(tx: &Transaction<'_>, actor: &str, kind: Kind, mut item: Value) -> Staged {
    let (vault_id, _) = read_identity(tx)?;
    let id: String = tx.query_row(
        "SELECT ?1 || '_' || lower(hex(randomblob(16)))",
        [kind.prefix()],
        |row| row.get(0),
    )?;
    if let Err(error) = validate_relationships(tx, &vault_id, &id, &item, true, true)? {
        return Ok(Err(error));
    }

    let hash = (kind == Kind::Observation).then(|| body_hash(&item));
    let identity = creation_identity(kind, &item, hash.as_deref());
    if let Some(identity) = &identity
        && let Some(existing) = find_identity(tx, identity)?
    {
        return reuse(tx, kind, &item, existing);
    }

    if kind == Kind::Goal {
        let has_inactive_motivation: bool = tx.query_row(
            "SELECT EXISTS (
                SELECT 1 FROM json_each(?1) AS ref
                WHERE NOT EXISTS (
                    SELECT 1 FROM current_items AS current
                    JOIN item_history AS history USING (id, revision)
                    WHERE current.id = ref.value ->> '$.id'
                      AND current.revision = ref.value ->> '$.revision'
                      AND history.item ->> '$.state' = 'active'
                )
            )",
            [item["fields"]["concern_refs"].to_string()],
            |row| row.get(0),
        )?;
        if has_inactive_motivation {
            return Ok(Err(DomainError::validation(
                "Goal motivation requires current active Concern revisions",
            )));
        }
    }

    if kind == Kind::Task {
        let goal_id = string(&item["fields"]["goal_id"]);
        let goal = read_item(tx, goal_id, None)?.expect("validated Task owner");
        if !matches!(string(&goal["state"]), "active" | "paused") {
            return Ok(Err(DomainError::validation(
                "Task owner must be active or paused",
            )));
        }
    }

    let arguments = item.to_string();
    let now = timestamp(tx)?;
    if let Some(hash) = hash {
        item["fields"]["body_sha256"] = json!(hash);
    }
    item.as_object_mut()
        .expect("validated creation intent")
        .extend([
            ("schema_version".into(), json!("0.4")),
            ("vault_id".into(), json!(vault_id)),
            ("id".into(), json!(id)),
            ("revision".into(), json!(1)),
            ("created_by".into(), json!(actor)),
            ("updated_by".into(), json!(actor)),
            ("created_at".into(), json!(now)),
            ("updated_at".into(), json!(now)),
        ]);
    let (value, seq) = store_item(tx, item, "create")?;
    tx.execute(
        "INSERT INTO item_creation_intents VALUES (?1, ?2)",
        params![id, arguments],
    )?;
    if let Some(identity) = identity {
        tx.execute(
            "INSERT INTO item_identities VALUES (?1, ?2)",
            params![identity, id],
        )?;
    }
    let source_seq = associate_source(tx, &value["item"]["fields"]["source_ref"], &value["ref"])?;
    Ok(Ok((creation_value(value, "new"), source_seq.or(Some(seq)))))
}

fn body_hash(item: &Value) -> String {
    format!("{:x}", Sha256::digest(string(&item["body"])))
}

fn creation_identity(kind: Kind, intent: &Value, body_hash: Option<&str>) -> Option<String> {
    let fields = &intent["fields"];
    let identity = match kind {
        Kind::Goal | Kind::Task => {
            return Some(work_identity(
                kind,
                string(&intent["work_key"]),
                fields["goal_id"].as_str(),
            ));
        }
        Kind::Observation if fields["origin"].is_object() => {
            let origin = &fields["origin"];
            let version = match origin["provider_version"].as_str() {
                Some(version) => json!(["version", version]),
                None => json!(["body", body_hash.expect("Observation body hash")]),
            };
            json!([
                "origin",
                origin["service"],
                origin["namespace"],
                origin["object_type"],
                origin["external_id"],
                origin["selector"].as_str().unwrap_or("whole"),
                version
            ])
        }
        Kind::Observation if fields["capture_key"].is_string() => {
            json!(["capture_key", fields["capture_key"]])
        }
        _ => return None,
    };
    Some(identity.to_string())
}

pub(super) fn work_identity(kind: Kind, work_key: &str, goal_id: Option<&str>) -> String {
    json!([kind.name(), work_key, goal_id]).to_string()
}

pub(super) fn find_identity(db: &Connection, identity: &str) -> Result<Option<Value>, VaultError> {
    Ok(db
        .query_row(
            "SELECT history.item FROM item_identities AS identity
         JOIN current_items USING (id)
         JOIN item_history AS history USING (id, revision)
         WHERE identity.identity = ?1",
            [identity],
            |row| json_column(row, 0),
        )
        .optional()?)
}

fn reuse(tx: &Transaction<'_>, kind: Kind, intent: &Value, existing: Value) -> Staged {
    let value = item_value(existing);
    if kind == Kind::Observation {
        if intent["body"] != value["item"]["body"] {
            return Ok(Err(DomainError::identity_conflict(
                "CAPTURE_CONFLICT",
                "capture identity already has different bytes",
                value["ref"].clone(),
            )));
        }
        let seq = associate_source(tx, &intent["fields"]["source_ref"], &value["ref"])?;
        return Ok(Ok((creation_value(value, "observation_identity"), seq)));
    }

    let original = tx.query_row(
        "SELECT arguments FROM item_creation_intents WHERE id = ?1",
        [string(&value["ref"]["id"])],
        |row| json_column(row, 0),
    )?;
    if &original != intent {
        return Ok(Err(DomainError::identity_conflict(
            "WORK_KEY_CONFLICT",
            "work key already has a different creation intent",
            value["ref"].clone(),
        )));
    }
    Ok(Ok((creation_value(value, "work_key"), None)))
}

fn creation_value(mut value: Value, matched_by: &str) -> Value {
    value["created"] = json!(matched_by == "new");
    value["matched_by"] = json!(matched_by);
    value
}

fn revise(
    tx: &Transaction<'_>,
    actor: &str,
    item: Value,
    mut changes: Map<String, Value>,
) -> Staged {
    let kind = item_kind(&item);
    let state = string(&item["state"]);
    if kind == Kind::Task
        && state == "claimed"
        && changes
            .keys()
            .any(|key| !matches!(key.as_str(), "tags" | "related_to"))
    {
        return Ok(Err(DomainError::validation(
            "claimed Tasks permit only tag and related_to edits",
        )));
    }
    if kind.is_work()
        && matches!(state, "done" | "cancelled")
        && changes
            .keys()
            .any(|key| !matches!(key.as_str(), "tags" | "related_to"))
    {
        return Ok(Err(DomainError::validation(
            "terminal work permits only tag and related_to edits",
        )));
    }
    if kind == Kind::Assessment && state != "active" {
        return Ok(Err(DomainError::validation(
            "only active Assessments can be revised",
        )));
    }
    let fields_changed = changes.contains_key("fields");
    let related_changed = changes.contains_key("related_to");
    if let Some(fields) = changes.get_mut("fields") {
        if kind == Kind::Task && fields["goal_id"] != item["fields"]["goal_id"] {
            return Ok(Err(DomainError::validation("Task ownership is immutable")));
        }
        let fields = fields
            .as_object_mut()
            .expect("validated replacement fields");
        for key in ["result_refs", "evaluated_ref", "guidance_revision"] {
            if let Some(value) = item["fields"].get(key) {
                fields.insert(key.into(), value.clone());
            }
        }
    }
    // Older revisions retain V3 ordering. A retry with the same tag set is still a no-op.
    if let Some(tags) = changes.get("tags") {
        let current = item["tags"].as_array().expect("stored tags");
        let proposed = tags.as_array().expect("validated tags");
        if current.len() == proposed.len() && current.iter().all(|tag| proposed.contains(tag)) {
            changes.remove("tags");
        }
    }

    let mut revised = item.clone();
    let record = revised.as_object_mut().expect("stored item");
    if changes.get("summary") == Some(&Value::Null) {
        record.remove("summary");
        changes.remove("summary");
    }
    record.extend(changes);
    if let Err(error) = validate_relationships(
        tx,
        string(&item["vault_id"]),
        string(&item["id"]),
        &revised,
        fields_changed,
        related_changed,
    )? {
        return Ok(Err(error));
    }
    if item == revised {
        return Ok(Ok((item_value(item), None)));
    }
    update(tx, actor, revised, "update")
}

fn set_state(
    tx: &Transaction<'_>,
    actor: &str,
    mut item: Value,
    state: &str,
    replacement_ref: Value,
    note: &str,
    reconcile: bool,
) -> Staged {
    let reconciliation_note = reconcile.then_some(note);
    let held = super::recovery::held(&item);
    if held && reconciliation_note.is_none() && item["state"] != state {
        return Ok(Err(restore_hold()));
    }
    if !held && reconciliation_note.is_some() {
        return Ok(Err(DomainError::validation(
            "item does not require restore reconciliation",
        )));
    }
    let kind = item_kind(&item);
    let current = string(&item["state"]);
    if current == state {
        if !replacement_ref.is_null() && replacement_ref != item["fields"]["superseded_by"] {
            return Ok(Err(DomainError::validation("supersession is immutable")));
        }
        if let Some(note) = reconciliation_note {
            record_reconciliation(tx, actor, &mut item, note)?;
            return update(tx, actor, item, "state_change");
        }
        return Ok(Ok((item_value(item), None)));
    }
    let allowed = match kind {
        Kind::Source | Kind::Concern => current != "archived",
        Kind::Observation => true,
        Kind::Assessment => current == "active",
        Kind::Goal => matches!(current, "active" | "paused") && state != "done",
        Kind::Task => {
            matches!(current, "ready" | "blocked")
                && matches!(state, "ready" | "blocked" | "cancelled")
        }
    };
    if !allowed {
        return Ok(Err(DomainError::validation(
            "state transition is unavailable for this item",
        )));
    }
    if kind == Kind::Goal && state == "cancelled" && has_unfinished_tasks(tx, string(&item["id"]))?
    {
        return Ok(Err(DomainError::validation("Goal has unfinished Tasks")));
    }
    if state == "superseded" {
        if replacement_ref.is_null()
            || replacement_ref["vault_id"] != item["vault_id"]
            || replacement_ref["id"] == item["id"]
        {
            return Ok(Err(DomainError::validation(
                "supersession requires a different local Assessment",
            )));
        }
        let replacement_id = string(&replacement_ref["id"]);
        let revision = replacement_ref["revision"]
            .as_i64()
            .expect("validated replacement revision");
        let Some(replacement) = read_item(tx, replacement_id, Some(revision))? else {
            return Ok(Err(DomainError::not_found()));
        };
        let Some(current) = read_item(tx, replacement_id, None)? else {
            return Ok(Err(DomainError::not_found()));
        };
        if item_kind(&replacement) != Kind::Assessment
            || replacement["state"] != "active"
            || replacement_ref != item_ref(&current)
        {
            return Ok(Err(DomainError::validation(
                "replacement must be a current active Assessment",
            )));
        }
        item["fields"]["superseded_by"] = replacement_ref;
    }
    item["state"] = json!(state);
    if let Some(note) = reconciliation_note {
        record_reconciliation(tx, actor, &mut item, note)?;
    }
    let (value, seq) = update_at(tx, actor, item, "state_change", &timestamp(tx)?)?;
    if kind == Kind::Task && state == "blocked" && !note.trim().is_empty() {
        tx.execute(
            "INSERT INTO task_blocking_notes (event_seq, note) VALUES (?1, ?2)",
            params![seq, note],
        )?;
    }
    Ok(Ok((value, Some(seq))))
}

fn restore_hold() -> DomainError {
    DomainError::new(
        "RECOVERY_REQUIRED",
        "item requires explicit restore reconciliation",
    )
}

fn record_reconciliation(
    tx: &Transaction<'_>,
    actor: &str,
    item: &mut Value,
    note: &str,
) -> Result<(), VaultError> {
    let recovery = &mut item["recovery"];
    recovery["required"] = json!(false);
    recovery["reconciled_by"] = json!(actor);
    recovery["reconciled_at"] = json!(timestamp(tx)?);
    recovery["note"] = json!(note);
    Ok(())
}

fn has_unfinished_tasks(tx: &Transaction<'_>, goal_id: &str) -> Result<bool, VaultError> {
    Ok(tx.query_row(
        "SELECT EXISTS (
            SELECT 1 FROM current_items AS current
            JOIN item_history AS history USING (id, revision)
            WHERE json_extract(history.item, '$.fields.goal_id') = ?1
              AND json_extract(history.item, '$.state') NOT IN ('done', 'cancelled')
        )",
        [goal_id],
        |row| row.get(0),
    )?)
}

fn finish_goal(
    tx: &Transaction<'_>,
    actor: &str,
    mut goal: Value,
    expected_guidance_revision: i64,
    completion_note: &str,
    result_refs: Value,
) -> Staged {
    if super::recovery::held(&goal) {
        return Ok(Err(restore_hold()));
    }
    let Some(guidance) = read_guidance(tx, None)? else {
        return Err(vault_error(
            VaultErrorKind::Other,
            "vault guidance is missing",
        ));
    };
    if guidance["revision"] != expected_guidance_revision {
        return Ok(Err(DomainError::revision_conflict(
            json!({"current_revision": guidance["revision"]}),
        )));
    }
    if !matches!(string(&goal["state"]), "active" | "paused") {
        return Ok(Err(DomainError::validation(
            "only active or paused Goals can be completed",
        )));
    }
    if has_unfinished_tasks(tx, string(&goal["id"]))? {
        return Ok(Err(DomainError::validation("Goal has unfinished Tasks")));
    }
    if let Err(error) = validate_exact_refs(tx, string(&goal["vault_id"]), &result_refs)? {
        return Ok(Err(error));
    }

    let body = match completed_body(&goal, "Completion", completion_note) {
        Ok(body) => body,
        Err(error) => return Ok(Err(error)),
    };
    goal["body"] = body;
    goal["fields"]["evaluated_ref"] = item_ref(&goal);
    goal["fields"]["guidance_revision"] = json!(expected_guidance_revision);
    goal["fields"]["result_refs"] = result_refs;
    goal["state"] = json!("done");
    update(tx, actor, goal, "state_change")
}

pub(super) fn completed_body(
    item: &Value,
    heading: &str,
    note: &str,
) -> Result<Value, DomainError> {
    let original = string(&item["body"]);
    let body = format!("{original}\n\n## {heading}\n\n{note}");
    if !item_body_fits(&body) {
        return Err(DomainError::validation(
            "completed item body exceeds 256 KiB",
        ));
    }
    Ok(Value::String(body))
}

fn update(tx: &Transaction<'_>, actor: &str, item: Value, change: &str) -> Staged {
    let (value, seq) = update_at(tx, actor, item, change, &timestamp(tx)?)?;
    Ok(Ok((value, Some(seq))))
}

pub(super) fn update_at(
    tx: &Transaction<'_>,
    actor: &str,
    mut item: Value,
    change: &str,
    now: &str,
) -> Result<(Value, i64), VaultError> {
    let revision = next_revision(item["revision"].as_i64().expect("stored item revision"))?;
    item["revision"] = json!(revision);
    item["updated_by"] = json!(actor);
    item["updated_at"] = json!(now);
    store_item(tx, item, change)
}

fn store_item(tx: &Transaction<'_>, item: Value, change: &str) -> Result<(Value, i64), VaultError> {
    let id = string(&item["id"]);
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
        "INSERT INTO vault_events (subject_type, kind, id, revision, change)
         VALUES ('item', ?1, ?2, ?3, ?4) RETURNING seq",
        params![string(&item["kind"]), id, revision, change],
        |row| row.get(0),
    )?;
    Ok((item_value(item), seq))
}

pub(super) fn item_value(item: Value) -> Value {
    json!({"ref": item_ref(&item), "item": item})
}

pub(super) fn next_revision(current: i64) -> Result<i64, VaultError> {
    current
        .checked_add(1)
        .ok_or_else(|| vault_error(VaultErrorKind::Other, "revision overflow"))
}

pub(super) fn read_guidance(
    db: &Connection,
    revision: Option<i64>,
) -> Result<Option<Value>, VaultError> {
    Ok(db
        .query_row(
            "SELECT body, revision, updated_at, updated_by FROM guidance_history
         WHERE revision = coalesce(?1, (SELECT max(revision) FROM guidance_history))",
            [revision],
            |row| {
                Ok(json!({
                    "body": row.get::<_, String>(0)?, "revision": row.get::<_, i64>(1)?,
                    "updated_at": row.get::<_, String>(2)?, "updated_by": row.get::<_, String>(3)?,
                }))
            },
        )
        .optional()?)
}

impl Store {
    pub(crate) fn read_guidance(
        &self,
        revision: Option<i64>,
        with_check_time: bool,
    ) -> QueryResult {
        if !with_check_time {
            return Ok(read_guidance(&self.0, revision)?.ok_or_else(DomainError::not_found));
        }
        let tx = self.0.unchecked_transaction()?;
        let Some(mut guidance) = read_guidance(&tx, revision)? else {
            return Ok(Err(DomainError::not_found()));
        };
        guidance["checked_at"] = json!(UtcInstant::now(&tx)?.timestamp());
        tx.commit()?;
        if !callback_reply_fits(&read_envelope(guidance.clone())) {
            return Ok(Err(DomainError::new(
                "BUDGET_EXCEEDED",
                "complete guidance exceeds the host callback byte budget",
            )));
        }
        Ok(Ok(guidance))
    }
}

fn revise_guidance(
    tx: &Transaction<'_>,
    actor: &str,
    expected_revision: i64,
    body: &str,
) -> Staged {
    let Some(current) = read_guidance(tx, None)? else {
        return Err(vault_error(
            VaultErrorKind::Other,
            "vault guidance is missing",
        ));
    };
    if current["revision"] != expected_revision {
        return Ok(Err(DomainError::revision_conflict(
            json!({"current_revision": current["revision"]}),
        )));
    }
    if current["body"] == body {
        return Ok(Ok((current, None)));
    }
    let revision = next_revision(expected_revision)?;
    let now = timestamp(tx)?;
    tx.execute(
        "INSERT INTO guidance_history VALUES (?1, ?2, ?3, ?4)",
        params![revision, body, now, actor],
    )?;
    let seq = tx.query_row(
        "INSERT INTO vault_events (subject_type, guidance_revision, change)
         VALUES ('guidance', ?1, 'update') RETURNING seq",
        [revision],
        |row| row.get(0),
    )?;
    Ok(Ok((
        json!({"body": body, "revision": revision, "updated_at": now, "updated_by": actor}),
        Some(seq),
    )))
}

pub(super) struct Relationship<'a> {
    pub(super) name: &'static str,
    target: &'a Value,
    kind: Option<Kind>,
}

impl Relationship<'_> {
    pub(super) fn target(&self) -> &Value {
        self.target
    }

    pub(super) fn id(&self) -> &str {
        self.identity()
            .unwrap_or_else(|| string(&self.target["id"]))
    }

    pub(super) fn identity(&self) -> Option<&str> {
        self.target.as_str()
    }

    pub(super) fn resolve(
        &self,
        db: &Connection,
        vault_id: &str,
    ) -> Result<Result<Value, DomainError>, VaultError> {
        if self.identity().is_none() && self.target["vault_id"] != vault_id {
            return Ok(Err(DomainError::validation(
                "relationship refers to a different vault",
            )));
        }
        let revision = self.target["revision"].as_i64();
        let Some(target) = read_item(db, self.id(), revision)? else {
            return Ok(Err(DomainError::not_found()));
        };
        if self.kind.is_some_and(|kind| kind != item_kind(&target)) {
            return Ok(Err(DomainError::validation(
                "relationship targets the wrong item kind",
            )));
        }
        Ok(Ok(target))
    }
}

pub(super) fn validate_exact_refs(
    db: &Connection,
    vault_id: &str,
    refs: &Value,
) -> Result<Result<(), DomainError>, VaultError> {
    for target in refs.as_array().expect("validated exact ref list") {
        let relation = Relationship {
            name: "evidence",
            target,
            kind: None,
        };
        if let Err(error) = relation.resolve(db, vault_id)? {
            return Ok(Err(error));
        }
    }
    Ok(Ok(()))
}

pub(super) fn relationships(item: &Value) -> Vec<Relationship<'_>> {
    let mut result = Vec::new();
    for (name, target, kind) in [
        ("related_to", &item["related_to"], None),
        (
            "source_ref",
            &item["fields"]["source_ref"],
            Some(Kind::Source),
        ),
        (
            "source_ids",
            &item["fields"]["source_ids"],
            Some(Kind::Source),
        ),
        ("basis", &item["fields"]["basis"], None),
        (
            "superseded_by",
            &item["fields"]["superseded_by"],
            Some(Kind::Assessment),
        ),
        (
            "concern_refs",
            &item["fields"]["concern_refs"],
            Some(Kind::Concern),
        ),
        ("goal_id", &item["fields"]["goal_id"], Some(Kind::Goal)),
        (
            "dependencies",
            &item["fields"]["dependencies"],
            Some(Kind::Task),
        ),
        ("result_refs", &item["fields"]["result_refs"], None),
        (
            "evaluated_ref",
            &item["fields"]["evaluated_ref"],
            Some(Kind::Goal),
        ),
    ] {
        match target {
            Value::Null => {}
            Value::Array(items) => {
                result.extend(
                    items
                        .iter()
                        .map(|target| Relationship { name, target, kind }),
                )
            }
            target => result.push(Relationship { name, target, kind }),
        }
    }
    result
}

fn validate_relationships(
    db: &Connection,
    vault_id: &str,
    id: &str,
    item: &Value,
    fields_changed: bool,
    related_changed: bool,
) -> Result<Result<(), DomainError>, VaultError> {
    for link in relationships(item) {
        if !(if link.name == "related_to" {
            related_changed
        } else {
            fields_changed
        }) {
            continue;
        }
        let target = match link.resolve(db, vault_id)? {
            Ok(target) => target,
            Err(error) => return Ok(Err(error)),
        };
        if link.name == "dependencies" && target["fields"]["goal_id"] != item["fields"]["goal_id"] {
            return Ok(Err(DomainError::validation(
                "dependencies must belong to the same Goal",
            )));
        }
    }
    let dependencies = &item["fields"]["dependencies"];
    if fields_changed && dependencies.as_array().is_some_and(|ids| !ids.is_empty()) {
        // Traverse current Task dependencies. UNION visits each reachable identity once.
        let reaches_self: bool = db.query_row(
            "WITH RECURSIVE reachable(id) AS (
                SELECT value FROM json_each(?1)
                UNION
                SELECT dependency.value FROM reachable
                JOIN current_items AS current USING (id)
                JOIN item_history AS history USING (id, revision)
                JOIN json_each(history.item, '$.fields.dependencies') AS dependency
             )
             SELECT EXISTS (SELECT 1 FROM reachable WHERE id = ?2)",
            params![dependencies.to_string(), id],
            |row| row.get(0),
        )?;
        if reaches_self {
            return Ok(Err(DomainError::validation(
                "Task dependencies must be acyclic",
            )));
        }
    }
    Ok(Ok(()))
}

fn item_kind(item: &Value) -> Kind {
    Kind::from_name(string(&item["kind"])).expect("stored item kind")
}

fn string(value: &Value) -> &str {
    value.as_str().expect("validated or stored item string")
}
