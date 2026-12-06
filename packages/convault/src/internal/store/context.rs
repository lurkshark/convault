#[path = "context/goal.rs"]
mod goal;

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, Row, Statement, params};
use serde_json::{Value, json};

use super::{
    Store,
    capture::{DomainError, item_ref, json_column, read_item},
    clock::UtcInstant,
    records::{Kind, read_guidance, relationships},
    vault_error,
};
use crate::{FixtureLimits, VaultError, VaultErrorKind};

const MAX_CONTEXT_BYTES: u64 = 256 * 1024;

impl Store {
    pub(crate) fn get_context(
        &self,
        id: &str,
        kind: Kind,
        max_bytes: u64,
        summary: bool,
    ) -> Result<Result<Value, DomainError>, VaultError> {
        // The ceiling applies to the pack value, which fits inside the checked reply budget.
        let limit = max_bytes.min(MAX_CONTEXT_BYTES) as usize;
        let tx = self.0.unchecked_transaction()?;
        let snapshot_seq: i64 = tx.query_row(
            "SELECT coalesce(max(seq), 0) FROM vault_events",
            [],
            |row| row.get(0),
        )?;
        let Some(subject) = read_item(&tx, id, None)? else {
            return Ok(Err(DomainError::not_found()));
        };
        let pack = if summary {
            concern_summary(&tx, &subject, snapshot_seq, limit)?
        } else {
            let guidance = read_guidance(&tx, None)?
                .ok_or_else(|| vault_error(VaultErrorKind::Other, "vault guidance is missing"))?;
            match kind {
                Kind::Task => task_context(&tx, &subject, guidance, snapshot_seq, limit)?,
                Kind::Concern => concern_context(&tx, &subject, guidance, snapshot_seq, limit)?,
                Kind::Goal => goal::context(&tx, &subject, guidance, snapshot_seq, limit)?,
                _ => unreachable!("validated context subject kind"),
            }
        };
        tx.commit()?;
        Ok(pack.ok_or_else(|| {
            DomainError::new(
                "BUDGET_EXCEEDED",
                match kind {
                    Kind::Concern => "mandatory Concern context exceeds its byte or nesting budget",
                    Kind::Goal => "mandatory Goal context exceeds its byte budget",
                    _ => "mandatory Task context exceeds its byte budget",
                },
            )
        }))
    }
}

fn task_context(
    db: &Connection,
    task: &Value,
    guidance: Value,
    snapshot_seq: i64,
    limit: usize,
) -> Result<Option<Value>, VaultError> {
    let task_id = stored_str(&task["id"]);
    let goal_id = stored_str(&task["fields"]["goal_id"]);
    let goal = read_item(db, goal_id, None)?
        .ok_or_else(|| vault_error(VaultErrorKind::Other, "owning Goal is missing"))?;
    let vault_id = stored_str(&task["vault_id"]);
    let (open_attempt, claim_pins) = read_open_attempt(db, vault_id, task_id)?;
    let (attempt_count, evidence_count) = attempt_counts(db, task_id)?;
    let dependencies = stored_list(&task["fields"]["dependencies"]);
    let mandatory = json!({
        "snapshot_seq": snapshot_seq,
        "subject_ref": item_ref(task),
        "guidance": guidance,
        "claim_pins": claim_pins,
        "open_attempt": open_attempt,
        "prior_attempt_count": attempt_count,
        "blocker": goal::blocker(db, task)?,
        "prior_attempts": [],
        "dependency_results": [],
        "items": [task, &goal],
        "included_refs": [item_ref(task), item_ref(&goal)],
        "next_due": task["fields"]["not_before"],
        "omissions": [],
        "budget_bytes": 0,
    });
    let omissions = Omissions {
        attempts: attempt_count,
        evidence: evidence_count,
        dependencies: dependencies.len() as u64,
        ..Omissions::default()
    };
    bounded_pack(&mandatory, limit, omissions, |pack| {
        pack.read_attempts(db, vault_id, task_id, &open_attempt)?;
        pack.read_dependencies(db, dependencies)?;
        pack.read_items(db, vault_id, task, &goal)
    })
}

fn concern_context(
    db: &Connection,
    concern: &Value,
    guidance: Value,
    snapshot_seq: i64,
    limit: usize,
) -> Result<Option<Value>, VaultError> {
    if !context_item_fits_depth(concern) {
        return Ok(None);
    }
    let reference = item_ref(concern);
    let mandatory = json!({
        "snapshot_seq": snapshot_seq,
        "subject_ref": reference,
        "guidance": guidance,
        "items": [concern],
        "included_refs": [reference],
        "omissions": [],
        "budget_bytes": 0,
    });
    bounded_pack(&mandatory, limit, Omissions::default(), |pack| {
        read_concern_links(db, concern, pack)
    })
}

// Goal motivation and review decisions can cite earlier revisions of this Concern.
const CONCERN_LINKED_WORK: &str = "WITH linked_work(id) AS MATERIALIZED (
             SELECT work.id FROM current_items AS current
             JOIN item_history AS work USING (id, revision)
             WHERE work.item ->> '$.kind' IN ('goal', 'task') AND (
                 work.id IN (SELECT value FROM json_each(?2))
                 OR EXISTS (SELECT 1 FROM json_each(work.item, '$.related_to') WHERE value = ?1)
                 OR EXISTS (SELECT 1 FROM json_each(work.item, '$.fields.concern_refs')
                            WHERE value ->> '$.id' = ?1)
             )
             UNION
             SELECT goal.value ->> '$.id' FROM concern_reviews AS fact
             JOIN json_each(fact.review, '$.goal_refs') AS goal WHERE fact.concern_id = ?1
         )";

fn read_concern_links(db: &Connection, concern: &Value, pack: &mut Pack) -> Result<(), VaultError> {
    // Include the current work and Tasks owned by the resulting Goals.
    let mut query = db.prepare(&format!(
        "{CONCERN_LINKED_WORK}
         SELECT history.item FROM current_items AS current
         JOIN item_history AS history USING (id, revision)
         WHERE current.id <> ?1 AND (
             current.id IN (SELECT id FROM linked_work)
             OR history.item ->> '$.fields.goal_id' IN (SELECT id FROM linked_work)
             OR current.id IN (SELECT value FROM json_each(?2))
             OR current.id IN (SELECT value FROM json_each(?3))
         )
         ORDER BY current.id",
    ))?;
    let mut rows = query.query(params![
        stored_str(&concern["id"]),
        concern["related_to"].to_string(),
        concern["fields"]["source_ids"].to_string(),
    ])?;
    while let Some(row) = rows.next()? {
        pack.push_item(json_column(row, 0)?);
    }
    Ok(())
}

fn concern_summary(
    db: &Connection,
    concern: &Value,
    snapshot_seq: i64,
    limit: usize,
) -> Result<Option<Value>, VaultError> {
    let mandatory = json!({
        "subject_ref": item_ref(concern), "state": concern["state"],
        "title": concern["title"], "summary": concern["summary"],
        "snapshot_seq": snapshot_seq, "checked_at": UtcInstant::now(db)?.timestamp(),
        "linked_goals": [], "omissions": [], "budget_bytes": 0,
    });
    bounded_pack(&mandatory, limit, Omissions::default(), |pack| {
        let mut query = db.prepare(&format!(
            "{CONCERN_LINKED_WORK}
             SELECT current.id, current.revision, work.item ->> '$.state',
                    count(*) OVER (ORDER BY current.id ROWS BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING)
             FROM linked_work JOIN current_items AS current USING (id)
             JOIN item_history AS work USING (id, revision)
             WHERE work.item ->> '$.kind' = 'goal'
             ORDER BY current.id",
        ))?;
        let mut rows = query.query(params![
            stored_str(&concern["id"]),
            concern["related_to"].to_string(),
        ])?;
        while let Some(row) = rows.next()? {
            let link = json!({
                "ref": {"vault_id": concern["vault_id"], "id": row.get::<_, String>(0)?,
                        "revision": row.get::<_, i64>(1)?},
                "state": row.get::<_, String>(2)?,
            });
            if !pack.push("linked_goals", link) {
                pack.omitted.linked_goals = row.get::<_, i64>(3)? as u64;
                break;
            }
        }
        Ok(())
    })
}

fn bounded_pack(
    mandatory: &Value,
    limit: usize,
    omissions: Omissions,
    assemble: impl Fn(&mut Pack) -> Result<(), VaultError>,
) -> Result<Option<Value>, VaultError> {
    if with_usage_field(json_bytes(mandatory)) > limit {
        return Ok(None);
    }
    // Try the full budget first so a complete pack can fit exactly. The second
    // pass leaves room for the omission counters, even with 20-digit counts.
    const OMISSION_RESERVE: usize = 256;
    for payload_limit in [limit, limit.saturating_sub(OMISSION_RESERVE)] {
        let mut pack = Pack::new(mandatory.clone(), payload_limit, omissions);
        assemble(&mut pack)?;
        let value = pack.finish();
        if value["budget_bytes"].as_u64().expect("pack byte count") <= limit as u64 {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

fn read_open_attempt(
    db: &Connection,
    vault_id: &str,
    task_id: &str,
) -> Result<(Value, Value), VaultError> {
    // Expiry ends authority but leaves the attempt open until it is closed.
    Ok(db
        .query_row(
            "SELECT attempt_id, attempt_number, owner, expires_at,
                    task_revision, goal_id, goal_revision, guidance_revision
             FROM task_attempts WHERE task_id = ?1 AND status = 'current'",
            [task_id],
            |row| {
                let attempt = json!({
                    "attempt_id": row.get_ref(0)?.as_str()?,
                    "attempt_number": row.get::<_, i64>(1)?,
                    "owner": row.get_ref(2)?.as_str()?,
                    "expires_at": row.get_ref(3)?.as_str()?,
                    "evidence": [],
                });
                Ok((attempt, claim_pins(row, vault_id, task_id)?))
            },
        )
        .optional()?
        .unwrap_or_default())
}

fn claim_pins(row: &Row<'_>, vault_id: &str, task_id: &str) -> rusqlite::Result<Value> {
    Ok(json!({
        "task_ref": {
            "vault_id": vault_id, "id": task_id, "revision": row.get::<_, i64>("task_revision")?,
        },
        "goal_ref": {
            "vault_id": vault_id, "id": row.get_ref("goal_id")?.as_str()?,
            "revision": row.get::<_, i64>("goal_revision")?,
        },
        "guidance_revision": row.get::<_, i64>("guidance_revision")?,
    }))
}

fn attempt_counts(db: &Connection, task_id: &str) -> Result<(u64, u64), VaultError> {
    Ok(db.query_row(
        "SELECT count(*) FILTER (WHERE status <> 'current'), coalesce(sum(
             (SELECT count(*) FROM attempt_evidence WHERE attempt_id = attempt.attempt_id)
         ), 0)
         FROM task_attempts AS attempt WHERE task_id = ?1",
        [task_id],
        |row| Ok((row.get::<_, i64>(0)? as u64, row.get::<_, i64>(1)? as u64)),
    )?)
}

struct Pack {
    value: Value,
    payload_bytes: usize,
    payload_limit: usize,
    omitted: Omissions,
}

#[derive(Clone, Copy, Default)]
struct Omissions {
    attempts: u64,
    evidence: u64,
    dependencies: u64,
    items: u64,
    tasks: u64,
    linked_goals: u64,
}

impl Pack {
    fn new(value: Value, payload_limit: usize, omitted: Omissions) -> Self {
        Self {
            payload_bytes: json_bytes(&value),
            value,
            payload_limit,
            omitted,
        }
    }

    fn charge(&mut self, bytes: usize) -> bool {
        let total = self.payload_bytes + bytes;
        if with_usage_field(total) > self.payload_limit {
            return false;
        }
        self.payload_bytes = total;
        true
    }

    fn push(&mut self, section: &str, entry: Value) -> bool {
        let bytes = entry_bytes(&self.value[section], &entry);
        if !self.charge(bytes) {
            return false;
        }
        push_entry(&mut self.value[section], entry);
        true
    }

    fn read_attempts(
        &mut self,
        db: &Connection,
        vault_id: &str,
        task_id: &str,
        open_attempt: &Value,
    ) -> Result<(), VaultError> {
        let mut evidence = db.prepare(
            "SELECT reported_at, note, evidence_refs, late FROM attempt_evidence
             WHERE attempt_id = ?1 ORDER BY evidence_id",
        )?;
        if !open_attempt.is_null() {
            self.value["open_attempt"]["evidence"] =
                self.read_evidence(&mut evidence, task_id, open_attempt)?;
        }
        let mut attempts = db.prepare(
            "SELECT attempt_id, attempt_number, owner, status, expires_at, closed_seq, close_note,
                    task_revision, goal_id, goal_revision, guidance_revision
             FROM task_attempts WHERE task_id = ?1 AND status <> 'current'
             ORDER BY attempt_number DESC",
        )?;
        let mut rows = attempts.query([task_id])?;
        while let Some(row) = rows.next()? {
            let mut attempt = json!({
                "attempt_id": row.get::<_, String>(0)?, "attempt_number": row.get::<_, i64>(1)?,
                "owner": row.get::<_, String>(2)?, "status": row.get::<_, String>(3)?,
                "expires_at": row.get::<_, String>(4)?,
                "closed_seq": row.get::<_, Option<i64>>(5)?,
                "close_note": row.get::<_, Option<String>>(6)?, "evidence": [],
                "claim_pins": claim_pins(row, vault_id, task_id)?,
            });
            if !self.charge(entry_bytes(&self.value["prior_attempts"], &attempt)) {
                break;
            }
            attempt["evidence"] = self.read_evidence(&mut evidence, task_id, &attempt)?;
            push_entry(&mut self.value["prior_attempts"], attempt);
            self.omitted.attempts -= 1;
        }
        Ok(())
    }

    fn read_evidence(
        &mut self,
        query: &mut Statement<'_>,
        task_id: &str,
        attempt: &Value,
    ) -> Result<Value, VaultError> {
        let attempt_id = stored_str(&attempt["attempt_id"]);
        let mut rows = query.query([attempt_id])?;
        let mut reports = json!([]);
        while let Some(row) = rows.next()? {
            let report = json!({
                "task_id": task_id, "attempt_id": attempt_id, "owner": attempt["owner"],
                "reported_at": row.get::<_, String>(0)?, "note": row.get::<_, String>(1)?,
                "evidence_refs": json_column(row, 2)?, "late": row.get::<_, bool>(3)?,
            });
            if !self.charge(entry_bytes(&reports, &report)) {
                break;
            }
            push_entry(&mut reports, report);
            self.omitted.evidence -= 1;
        }
        Ok(reports)
    }

    fn read_dependencies(
        &mut self,
        db: &Connection,
        dependencies: &[Value],
    ) -> Result<(), VaultError> {
        let mut query = db.prepare(
            "SELECT history.id, history.revision, history.item ->> '$.vault_id',
                    history.item ->> '$.state', history.item -> '$.fields.result_refs'
             FROM current_items AS current JOIN item_history AS history USING (id, revision)
             WHERE current.id = ?1",
        )?;
        for dependency in dependencies {
            let result = query.query_row([stored_str(dependency)], |row| {
                let refs = match row.get_ref(4)? {
                    rusqlite::types::ValueRef::Null => json!([]),
                    _ => json_column(row, 4)?,
                };
                Ok(json!({
                    "task_ref": {
                        "id": row.get_ref(0)?.as_str()?, "revision": row.get::<_, i64>(1)?,
                        "vault_id": row.get_ref(2)?.as_str()?,
                    },
                    "state": row.get_ref(3)?.as_str()?,
                    "result_refs": refs,
                }))
            })?;
            if self.push("dependency_results", result) {
                self.omitted.dependencies -= 1;
            }
        }
        Ok(())
    }

    fn read_items(
        &mut self,
        db: &Connection,
        vault_id: &str,
        task: &Value,
        goal: &Value,
    ) -> Result<(), VaultError> {
        // Give exact recovery evidence first choice of the remaining space.
        let reports = self.value["open_attempt"]["evidence"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(
                stored_list(&self.value["prior_attempts"])
                    .iter()
                    .flat_map(|attempt| stored_list(&attempt["evidence"])),
            );
        let references: Vec<_> = reports
            .flat_map(|report| stored_list(&report["evidence_refs"]))
            .chain(
                stored_list(&self.value["dependency_results"])
                    .iter()
                    .flat_map(|dependency| stored_list(&dependency["result_refs"])),
            )
            .map(item_key)
            .collect();
        let mut seen = HashSet::from([item_key(task), item_key(goal)]);
        for (id, revision) in references {
            if seen.insert((id.clone(), revision)) {
                let item = read_item(db, &id, Some(revision))?.ok_or_else(|| {
                    vault_error(
                        VaultErrorKind::Other,
                        "context evidence revision is missing",
                    )
                })?;
                self.push_item(item);
            }
        }
        for item in [task, goal] {
            for link in relationships(item) {
                if let Ok(target) = link.resolve(db, vault_id)?
                    && seen.insert(item_key(&target))
                {
                    self.push_item(target);
                }
            }
        }
        Ok(())
    }

    fn push_item(&mut self, item: Value) {
        let reference = item_ref(&item);
        let bytes = entry_bytes(&self.value["items"], &item)
            + entry_bytes(&self.value["included_refs"], &reference);
        if context_item_fits_depth(&item) && self.charge(bytes) {
            push_entry(&mut self.value["items"], item);
            push_entry(&mut self.value["included_refs"], reference);
        } else {
            self.omitted.items += 1;
        }
    }

    fn finish(mut self) -> Value {
        let omissions: Vec<_> = [
            ("prior_attempts", self.omitted.attempts),
            ("evidence", self.omitted.evidence),
            ("dependency_results", self.omitted.dependencies),
            ("items", self.omitted.items),
            ("tasks", self.omitted.tasks),
            ("linked_goals", self.omitted.linked_goals),
        ]
        .into_iter()
        .filter(|&(_, count)| count > 0)
        .map(|(section, count)| json!({"section": section, "count": count}))
        .collect();
        self.value["omissions"] = json!(omissions);
        self.value["budget_bytes"] = json!(with_usage_field(json_bytes(&self.value)));
        self.value
    }
}

fn item_key(item: &Value) -> (String, i64) {
    (
        stored_str(&item["id"]).into(),
        item["revision"].as_i64().expect("stored item revision"),
    )
}

fn stored_str(value: &Value) -> &str {
    value.as_str().expect("stored string")
}

fn stored_list(value: &Value) -> &[Value] {
    value.as_array().expect("stored list")
}

fn json_bytes(value: &Value) -> usize {
    value.to_string().len()
}

fn entry_bytes(array: &Value, entry: &Value) -> usize {
    json_bytes(entry) + usize::from(!stored_list(array).is_empty())
}

fn push_entry(array: &mut Value, entry: Value) {
    array.as_array_mut().expect("context array").push(entry);
}

fn context_item_fits_depth(item: &Value) -> bool {
    // Source and Concern scopes can nest. In builtins a record starts at
    // context.value.items[index], four levels below the guest result root.
    fits_depth(item, FixtureLimits::default().max_result_depth - 4)
}

fn fits_depth(value: &Value, remaining: usize) -> bool {
    let fits_child = |child: &Value| remaining > 0 && fits_depth(child, remaining - 1);
    match value {
        Value::Array(items) => items.iter().all(fits_child),
        Value::Object(fields) => fields.values().all(fits_child),
        _ => true,
    }
}

fn with_usage_field(bytes_with_zero: usize) -> usize {
    let mut bytes = bytes_with_zero;
    loop {
        // Replace the single digit in the placeholder with the size's own digits.
        let updated = bytes_with_zero + bytes.ilog10() as usize;
        if updated == bytes {
            return bytes;
        }
        bytes = updated;
    }
}
