use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::{Omissions, bounded_pack, claim_pins, read_open_attempt, stored_str};
use crate::{
    VaultError,
    store::{
        capture::{item_ref, json_column},
        claims::before_expiry,
        clock::UtcInstant,
    },
};

const TASK_DETAIL_LIMIT: i64 = 20;
const EXCERPT_BYTES: usize = 2048;

pub(super) fn context(
    db: &Connection,
    goal: &Value,
    guidance: Value,
    snapshot_seq: i64,
    limit: usize,
) -> Result<Option<Value>, VaultError> {
    let goal_id = stored_str(&goal["id"]);
    let now = UtcInstant::now(db)?;
    let totals = totals(db, goal_id, &now)?;
    let reference = item_ref(goal);
    let count = totals["total"].as_u64().expect("Task count");
    let mandatory = json!({
        "snapshot_seq": snapshot_seq, "checked_at": now.timestamp(),
        "subject_ref": reference, "guidance": guidance, "items": [goal],
        "included_refs": [reference], "task_totals": totals, "tasks": [],
        "omissions": [], "budget_bytes": 0,
    });
    bounded_pack(
        &mandatory,
        limit,
        Omissions {
            tasks: count,
            ..Omissions::default()
        },
        |pack| {
            let mut query = db.prepare(
                "SELECT history.item FROM current_items AS current
             JOIN item_history AS history USING (id, revision)
             WHERE history.item ->> '$.fields.goal_id' = ?1
               AND history.item ->> '$.kind' = 'task'
             ORDER BY CASE history.item ->> '$.state'
                          WHEN 'blocked' THEN 0 WHEN 'claimed' THEN 1 ELSE 2 END,
                      history.item ->> '$.updated_at' DESC, history.id
             LIMIT ?2",
            )?;
            let mut rows = query.query(params![goal_id, TASK_DETAIL_LIMIT])?;
            while let Some(row) = rows.next()? {
                let task = json_column(row, 0)?;
                if !pack.push("tasks", task_summary(db, &task, &now)?) {
                    break;
                }
                pack.omitted.tasks -= 1;
            }
            Ok(())
        },
    )
}

fn totals(db: &Connection, goal_id: &str, now: &UtcInstant) -> Result<Value, VaultError> {
    Ok(db.query_row(
        "WITH owned AS (
            SELECT history.id, history.item ->> '$.state' AS state
            FROM current_items AS current JOIN item_history AS history USING (id, revision)
            WHERE history.item ->> '$.fields.goal_id' = ?1
              AND history.item ->> '$.kind' = 'task'
         )
         SELECT count(*), count(*) FILTER (WHERE state = 'ready'),
                count(*) FILTER (WHERE state = 'claimed'),
                count(*) FILTER (WHERE state = 'blocked'),
                count(*) FILTER (WHERE state = 'done'),
                count(*) FILTER (WHERE state = 'cancelled'),
                count(*) FILTER (WHERE state IN ('ready', 'claimed', 'blocked')),
                count(*) FILTER (WHERE rtrim(expires_at, 'Z') > ?2),
                count(*) FILTER (WHERE rtrim(expires_at, 'Z') <= ?2)
         FROM owned LEFT JOIN task_attempts ON task_id = owned.id AND status = 'current'",
        params![goal_id, now.sort_key()],
        |row| {
            Ok(json!({
                "total": row.get::<_, i64>(0)?, "ready": row.get::<_, i64>(1)?,
                "claimed": row.get::<_, i64>(2)?, "blocked": row.get::<_, i64>(3)?,
                "done": row.get::<_, i64>(4)?, "cancelled": row.get::<_, i64>(5)?,
                "unfinished": row.get::<_, i64>(6)?,
                "live_claims": row.get::<_, i64>(7)?, "expired_claims": row.get::<_, i64>(8)?,
            }))
        },
    )?)
}

fn task_summary(db: &Connection, task: &Value, now: &UtcInstant) -> Result<Value, VaultError> {
    let task_id = stored_str(&task["id"]);
    let vault_id = stored_str(&task["vault_id"]);
    let (mut open, pins) = read_open_attempt(db, vault_id, task_id)?;
    if let Some(attempt) = open.as_object_mut() {
        let status = if before_expiry(stored_str(&attempt["expires_at"]), now) {
            "current"
        } else {
            "expired"
        };
        attempt.remove("evidence");
        attempt.insert("status".into(), json!(status));
        attempt.insert("claim_pins".into(), pins);
    }
    let latest = if open.is_null() {
        db.query_row(
            "SELECT attempt_id, attempt_number, owner, status, expires_at, closed_seq,
                    task_revision, goal_id, goal_revision, guidance_revision
             FROM task_attempts WHERE task_id = ?1 ORDER BY attempt_number DESC LIMIT 1",
            [task_id],
            |row| {
                Ok(json!({
                    "attempt_id": row.get_ref(0)?.as_str()?,
                    "attempt_number": row.get::<_, i64>(1)?,
                    "owner": row.get_ref(2)?.as_str()?,
                    "status": row.get_ref(3)?.as_str()?,
                    "expires_at": row.get_ref(4)?.as_str()?,
                    "closed_seq": row.get::<_, Option<i64>>(5)?,
                    "claim_pins": claim_pins(row, vault_id, task_id)?,
                }))
            },
        )
        .optional()?
        .unwrap_or_default()
    } else {
        open.clone()
    };
    let fields = &task["fields"];
    let unmet: i64 = db.query_row(
        "SELECT count(*) FROM json_each(?1) AS dependency
         LEFT JOIN current_items AS current ON current.id = dependency.value
         LEFT JOIN item_history AS prerequisite
           ON prerequisite.id = current.id AND prerequisite.revision = current.revision
         WHERE prerequisite.item ->> '$.state' IS NOT 'done'",
        [fields["dependencies"].to_string()],
        |row| row.get(0),
    )?;
    let result = (task["state"] == "done").then(|| {
        let body = stored_str(&task["body"]);
        let mut start = body.len().saturating_sub(EXCERPT_BYTES);
        while !body.is_char_boundary(start) {
            start += 1;
        }
        json!({"text": &body[start..], "truncated": start > 0})
    });
    let not_before = fields["not_before"].as_str().and_then(UtcInstant::parse);
    Ok(json!({
        "task_ref": item_ref(task), "state": task["state"], "updated_at": task["updated_at"],
        "not_before": fields["not_before"], "time_delayed": not_before.as_ref().is_some_and(|at| at > now),
        "unmet_dependencies": unmet, "required_capabilities": fields["required_capabilities"],
        "recovery_required": task["recovery"]["required"] == true,
        "claim": open, "attempt_count": latest["attempt_number"].as_i64().unwrap_or(0),
        "latest_attempt": latest, "result_refs": fields["result_refs"], "result_excerpt": result,
        "blocker": blocker(db, task)?,
    }))
}

pub(super) fn blocker(db: &Connection, task: &Value) -> Result<Value, VaultError> {
    if task["state"] != "blocked" {
        return Ok(Value::Null);
    }
    // Find the transition that started this blocking interval. Body edits and
    // same-state reconciliation do not revive an old attempt note.
    let transition = db
        .query_row(
            "SELECT event.revision, current.item ->> '$.updated_by',
                coalesce(notes.note, attempt.close_note), attempt.attempt_id
         FROM vault_events AS event
         JOIN item_history AS current USING (id, revision)
         LEFT JOIN item_history AS previous ON previous.id = event.id
            AND previous.revision = event.revision - 1
         LEFT JOIN task_blocking_notes AS notes ON notes.event_seq = event.seq
         LEFT JOIN task_attempts AS attempt ON attempt.task_id = event.id
            AND attempt.closed_seq = event.seq
         WHERE event.id = ?1 AND event.kind = 'task' AND event.subject_type = 'item'
           AND event.change IN ('state_change', 'create')
           AND current.item ->> '$.state' = 'blocked'
           AND previous.item ->> '$.state' IS NOT 'blocked'
         ORDER BY event.seq DESC LIMIT 1",
            [stored_str(&task["id"])],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()?;
    if let Some((revision, author, Some(note), attempt_id)) = transition
        && !note.trim().is_empty()
    {
        let source = if attempt_id.is_some() {
            "attempt_close"
        } else {
            "state_transition"
        };
        let mut reference = item_ref(task);
        reference["revision"] = json!(revision);
        return Ok(excerpt(
            &note,
            source,
            reference,
            Some(&author),
            attempt_id,
            false,
        ));
    }
    Ok(excerpt(
        stored_str(&task["body"]),
        "task_body",
        item_ref(task),
        None,
        None,
        true,
    ))
}

fn excerpt(
    text: &str,
    source: &str,
    task_ref: Value,
    author: Option<&str>,
    attempt_id: Option<String>,
    explanation_unknown: bool,
) -> Value {
    let mut end = text.len().min(EXCERPT_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    json!({
        "source": source, "task_ref": task_ref, "author": author, "attempt_id": attempt_id,
        "text": &text[..end], "truncated": end < text.len(),
        "explanation_unknown": explanation_unknown,
    })
}
