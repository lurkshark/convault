use std::{fmt::Write, io};

use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Value, json};

use super::{
    Store,
    capture::{ClaimAuthority, DomainError, item_ref, read_item},
    clock::UtcInstant,
    read_identity,
    records::{Staged, completed_body, edit_current, update_at, validate_exact_refs},
    vault_error,
};
use crate::{VaultError, VaultErrorKind};

pub(super) fn migrate(tx: &Transaction<'_>) -> Result<(), VaultError> {
    tx.execute_batch(
        "CREATE TABLE task_attempts (
            attempt_id TEXT PRIMARY KEY NOT NULL,
            task_id TEXT NOT NULL,
            attempt_number INTEGER NOT NULL CHECK (attempt_number > 0),
            owner TEXT NOT NULL,
            token TEXT NOT NULL,
            expires_at TEXT NOT NULL,
            status TEXT NOT NULL CHECK (
                status IN ('current', 'replaced', 'completed', 'revoked', 'released')
            ),
            task_revision INTEGER NOT NULL,
            goal_id TEXT NOT NULL,
            goal_revision INTEGER NOT NULL,
            guidance_revision INTEGER NOT NULL REFERENCES guidance_history (revision),
            FOREIGN KEY (task_id, task_revision) REFERENCES item_history (id, revision),
            FOREIGN KEY (goal_id, goal_revision) REFERENCES item_history (id, revision),
            UNIQUE (task_id, attempt_number)
        );
        CREATE UNIQUE INDEX current_task_attempt ON task_attempts (task_id)
            WHERE status = 'current';
        CREATE INDEX task_creation_order ON vault_events (id, seq)
            WHERE subject_type = 'item' AND kind = 'task' AND change = 'create';",
    )?;
    Ok(())
}

pub(super) fn migrate_settlement(tx: &Transaction<'_>) -> Result<(), VaultError> {
    tx.execute_batch(
        "ALTER TABLE task_attempts ADD COLUMN closed_seq INTEGER REFERENCES vault_events (seq);
        ALTER TABLE task_attempts ADD COLUMN close_note TEXT;
        CREATE TABLE attempt_evidence (
            evidence_id INTEGER PRIMARY KEY,
            attempt_id TEXT NOT NULL REFERENCES task_attempts (attempt_id),
            reported_at TEXT NOT NULL,
            note TEXT NOT NULL,
            evidence_refs TEXT NOT NULL,
            late INTEGER NOT NULL CHECK (late IN (0, 1))
        );
        CREATE INDEX attempt_evidence_history ON attempt_evidence (attempt_id, evidence_id);",
    )?;
    Ok(())
}

impl Store {
    pub(crate) fn peek_next_task(
        &self,
        capabilities: &Value,
        goal_id: Option<&str>,
        summary: bool,
    ) -> Result<Value, VaultError> {
        let tx = self.0.unchecked_transaction()?;
        // Pin the read snapshot before sampling the clock.
        let (vault_id, _) = read_identity(&tx)?;
        let now = UtcInstant::now(&tx)?;
        let candidate = eligible_task(&tx, capabilities, goal_id, &now, None)?;
        let value = if summary {
            let goal_ref = if let Some(candidate) = &candidate {
                candidate.goal_ref()
            } else if let Some(id) = goal_id {
                tx.query_row(
                    "SELECT revision FROM current_items WHERE id = ?1",
                    [id],
                    |row| Ok(json!({"vault_id": vault_id, "id": id, "revision": row.get::<_, i64>(0)?})),
                ).optional()?.unwrap_or_default()
            } else {
                Value::Null
            };
            let candidate = candidate.map(|candidate| {
                json!({
                    "task_ref": item_ref(&candidate.task), "state": candidate.task["state"],
                })
            });
            json!({
                "goal_ref": goal_ref, "checked_at": now.timestamp(), "candidate": candidate,
            })
        } else {
            candidate.map_or(Value::Null, |candidate| {
                json!({
                    "task_ref": item_ref(&candidate.task),
                    "goal_ref": candidate.goal_ref(),
                    "task": candidate.task,
                })
            })
        };
        tx.commit()?;
        Ok(value)
    }

    pub(crate) fn get_claim_status(
        &self,
        task_id: &str,
        attempt_id: &str,
        actor: &str,
    ) -> Result<Option<Value>, VaultError> {
        let tx = self.0.unchecked_transaction()?;
        let attempt = tx
            .query_row(
                "SELECT attempt.status, attempt.owner, attempt.expires_at, goal.item ->> '$.state'
             FROM task_attempts AS attempt
             JOIN current_items AS owner ON owner.id = attempt.goal_id
             JOIN item_history AS goal ON (goal.id, goal.revision) = (owner.id, owner.revision)
             WHERE attempt.task_id = ?1 AND attempt.attempt_id = ?2",
                params![task_id, attempt_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()?;
        let value = if let Some((status, owner, expires_at, goal_state)) = attempt {
            let now = UtcInstant::now(&tx)?;
            let status = if status == "current" && !before_expiry(&expires_at, &now) {
                "expired"
            } else {
                &status
            };
            Some(json!({
                "status": status, "owned_by_caller": owner == actor, "expires_at": expires_at,
                "checked_at": now.timestamp(), "goal_state": goal_state
            }))
        } else {
            None
        };
        tx.commit()?;
        Ok(value)
    }
}

pub(super) fn claim(
    tx: &Transaction<'_>,
    actor: &str,
    capabilities: &Value,
    goal_id: Option<&str>,
    lease_seconds: i64,
    task_ref: Option<&Value>,
) -> Staged {
    // Mutation staging already holds the writer lock and has checked for replay.
    if let Some(reference) = task_ref
        && reference["vault_id"] != read_identity(tx)?.0
    {
        return Ok(Err(DomainError::validation(
            "Task reference belongs to a different vault",
        )));
    }
    let now = UtcInstant::now(tx)?;
    let Some(mut candidate) = eligible_task(tx, capabilities, goal_id, &now, task_ref)? else {
        return Ok(Ok((Value::Null, None)));
    };
    let expires_at = now.after_seconds(tx, lease_seconds)?.timestamp();
    let token = claim_token()?;
    let attempt_id: String =
        tx.query_row("SELECT 'att_' || lower(hex(randomblob(16)))", [], |row| {
            row.get(0)
        })?;
    let guidance_revision = current_guidance_revision(tx)?;
    let goal_ref = candidate.goal_ref();
    candidate.task["state"] = json!("claimed");
    let (mut revision, seq) = update_at(tx, actor, candidate.task, "claim", &now.timestamp())?;
    let task_id = task_id(&revision);
    close_attempt(tx, task_id, "replaced", seq, None)?;
    let attempt_number: i64 = tx.query_row(
        "INSERT INTO task_attempts (
            attempt_id, task_id, attempt_number, owner, token, expires_at, status,
            task_revision, goal_id, goal_revision, guidance_revision
         )
         VALUES (?1, ?2,
                 (SELECT coalesce(max(attempt_number), 0) + 1 FROM task_attempts WHERE task_id = ?2),
                 ?3, ?4, ?5, 'current', ?6, ?7, ?8, ?9)
         RETURNING attempt_number",
        params![
            attempt_id, task_id, actor, token, expires_at, revision["ref"]["revision"].as_i64(),
            candidate.goal_id, candidate.goal_revision, guidance_revision,
        ],
        |row| row.get(0),
    )?;
    Ok(Ok((
        json!({
            "task": revision["item"].take(), "task_ref": revision["ref"].take(), "goal_ref": goal_ref,
            "guidance_revision": guidance_revision, "attempt_id": attempt_id,
            "attempt_number": attempt_number, "owner": actor, "token": token, "expires_at": expires_at
        }),
        Some(seq),
    )))
}

fn current_guidance_revision(tx: &Transaction<'_>) -> Result<i64, VaultError> {
    Ok(
        tx.query_row("SELECT max(revision) FROM guidance_history", [], |row| {
            row.get(0)
        })?,
    )
}

pub(super) fn before_expiry(expires_at: &str, now: &UtcInstant) -> bool {
    expires_at.trim_end_matches('Z') > now.sort_key()
}

struct Attempt {
    owner: String,
    token: String,
    status: String,
    expires_at: String,
    goal_id: String,
    goal_revision: i64,
    guidance_revision: i64,
}

impl Attempt {
    fn read(
        tx: &Transaction<'_>,
        task_id: &str,
        attempt_id: &str,
    ) -> Result<Option<Self>, VaultError> {
        Ok(tx
            .query_row(
                "SELECT owner, token, status, expires_at, goal_id, goal_revision, guidance_revision
             FROM task_attempts WHERE task_id = ?1 AND attempt_id = ?2",
                params![task_id, attempt_id],
                |row| {
                    Ok(Self {
                        owner: row.get(0)?,
                        token: row.get(1)?,
                        status: row.get(2)?,
                        expires_at: row.get(3)?,
                        goal_id: row.get(4)?,
                        goal_revision: row.get(5)?,
                        guidance_revision: row.get(6)?,
                    })
                },
            )
            .optional()?)
    }

    fn live(&self, now: &UtcInstant) -> bool {
        self.status == "current" && before_expiry(&self.expires_at, now)
    }
}

fn authorized_attempt(
    tx: &Transaction<'_>,
    actor: &str,
    claim: &ClaimAuthority,
) -> Result<Option<(Attempt, UtcInstant)>, VaultError> {
    // Staging samples the host clock under the writer lock, after replay lookup.
    let now = UtcInstant::now(tx)?;
    let attempt = Attempt::read(tx, &claim.task_id, &claim.attempt_id)?.filter(|attempt| {
        attempt.owner == actor && attempt.token == claim.token && attempt.live(&now)
    });
    Ok(attempt.map(|attempt| (attempt, now)))
}

fn claim_not_current() -> DomainError {
    DomainError::new("CLAIM_NOT_CURRENT", "caller does not own a current attempt")
}

pub(super) fn renew(
    tx: &Transaction<'_>,
    actor: &str,
    claim: &ClaimAuthority,
    lease_seconds: i64,
) -> Staged {
    let Some((_, now)) = authorized_attempt(tx, actor, claim)? else {
        return Ok(Err(claim_not_current()));
    };
    let expires_at = now.after_seconds(tx, lease_seconds)?.timestamp();
    tx.execute(
        "UPDATE task_attempts SET expires_at = ?1 WHERE attempt_id = ?2",
        params![expires_at, claim.attempt_id],
    )?;
    Ok(Ok((json!({"expires_at": expires_at}), None)))
}

pub(super) fn release(
    tx: &Transaction<'_>,
    actor: &str,
    claim: &ClaimAuthority,
    disposition: &str,
    note: &str,
) -> Staged {
    let Some((_, now)) = authorized_attempt(tx, actor, claim)? else {
        return Ok(Err(claim_not_current()));
    };
    let mut task = required_item(tx, &claim.task_id, None)?;
    task["state"] = json!(disposition);
    let (mut value, seq) = settle(tx, actor, task, &now, "released", Some(note))?;
    value["note"] = json!(note);
    Ok(Ok((value, Some(seq))))
}

pub(super) fn complete(
    tx: &Transaction<'_>,
    actor: &str,
    claim: &ClaimAuthority,
    expected_revision: i64,
    result_note: &str,
    result_refs: Value,
) -> Staged {
    let Some((attempt, now)) = authorized_attempt(tx, actor, claim)? else {
        return Ok(Err(claim_not_current()));
    };
    edit_current(tx, &claim.task_id, expected_revision, |mut task| {
        let vault_id = task["vault_id"].as_str().expect("stored vault ID");
        if let Err(error) = validate_exact_refs(tx, vault_id, &result_refs)? {
            return Ok(Err(error));
        }

        let goal = required_item(tx, &attempt.goal_id, None)?;
        let pinned_goal = required_item(tx, &attempt.goal_id, Some(attempt.goal_revision))?;
        let definition_changed = ["title", "body"]
            .iter()
            .any(|key| goal[*key] != pinned_goal[*key])
            || ["concern_refs", "basis"]
                .iter()
                .any(|key| goal["fields"][*key] != pinned_goal["fields"][*key]);
        let guidance_changed = current_guidance_revision(tx)? != attempt.guidance_revision;

        let body = match completed_body(&task, "Result", result_note) {
            Ok(body) => body,
            Err(error) => return Ok(Err(error)),
        };
        task["body"] = body;
        task["fields"]["result_refs"] = result_refs;
        task["state"] = json!("done");
        let (mut value, seq) = settle(tx, actor, task, &now, "completed", None)?;
        value["goal_state"] = goal["state"].clone();
        value["definition_changed"] = json!(definition_changed);
        value["guidance_changed"] = json!(guidance_changed);
        Ok(Ok((value, Some(seq))))
    })
}

pub(super) fn revoke(
    tx: &Transaction<'_>,
    actor: &str,
    mut task: Value,
    state: &str,
    note: &str,
) -> Staged {
    if task["state"] != "claimed" {
        return Ok(Err(DomainError::validation(
            "revocation requires a claimed Task",
        )));
    }
    let now = UtcInstant::now(tx)?;
    task["state"] = json!(state);
    let (value, seq) = settle(tx, actor, task, &now, "revoked", Some(note))?;
    Ok(Ok((value, Some(seq))))
}

pub(super) fn report_evidence(
    tx: &Transaction<'_>,
    actor: &str,
    task_id: &str,
    attempt_id: &str,
    evidence_refs: &Value,
    note: &str,
) -> Staged {
    let Some(attempt) = Attempt::read(tx, task_id, attempt_id)? else {
        return Ok(Err(DomainError::not_found()));
    };
    if attempt.owner != actor {
        return Ok(Err(claim_not_current()));
    }
    let now = UtcInstant::now(tx)?;
    let late = !attempt.live(&now);
    let (vault_id, _) = read_identity(tx)?;
    if let Err(error) = validate_exact_refs(tx, &vault_id, evidence_refs)? {
        return Ok(Err(error));
    }
    // The attempt supplies immutable owner attribution. Reports remain in append order.
    tx.execute(
        "INSERT INTO attempt_evidence (attempt_id, reported_at, note, evidence_refs, late)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            attempt_id,
            now.timestamp(),
            note,
            evidence_refs.to_string(),
            late
        ],
    )?;
    Ok(Ok((
        json!({
            "task_id": task_id, "attempt_id": attempt_id, "owner": attempt.owner, "note": note,
            "evidence_refs": evidence_refs, "late": late,
        }),
        None,
    )))
}

fn required_item(
    tx: &Transaction<'_>,
    id: &str,
    revision: Option<i64>,
) -> Result<Value, VaultError> {
    read_item(tx, id, revision)?
        .ok_or_else(|| vault_error(VaultErrorKind::Other, "attempt item revision is missing"))
}

fn task_id(revision: &Value) -> &str {
    revision["ref"]["id"].as_str().expect("stored Task ID")
}

fn settle(
    tx: &Transaction<'_>,
    actor: &str,
    task: Value,
    now: &UtcInstant,
    status: &str,
    note: Option<&str>,
) -> Result<(Value, i64), VaultError> {
    let (value, seq) = update_at(tx, actor, task, "state_change", &now.timestamp())?;
    if close_attempt(tx, task_id(&value), status, seq, note)? != 1 {
        return Err(vault_error(
            VaultErrorKind::Other,
            "claimed Task has no current attempt",
        ));
    }
    Ok((value, seq))
}

fn close_attempt(
    tx: &Transaction<'_>,
    task_id: &str,
    status: &str,
    seq: i64,
    note: Option<&str>,
) -> Result<usize, VaultError> {
    Ok(tx.execute(
        "UPDATE task_attempts SET status = ?2, closed_seq = ?3, close_note = ?4
         WHERE task_id = ?1 AND status = 'current'",
        params![task_id, status, seq, note],
    )?)
}

struct Candidate {
    task: Value,
    goal_id: String,
    goal_revision: i64,
}

impl Candidate {
    fn goal_ref(&self) -> Value {
        json!({"vault_id": self.task["vault_id"], "id": self.goal_id, "revision": self.goal_revision})
    }
}

fn eligible_task(
    tx: &Transaction<'_>,
    capabilities: &Value,
    goal_id: Option<&str>,
    now: &UtcInstant,
    task_ref: Option<&Value>,
) -> Result<Option<Candidate>, VaultError> {
    let mut query = tx.prepare(
        "SELECT task.id, task.revision, goal.id, goal.revision, task.item ->> '$.fields.not_before'
         FROM vault_events AS creation
         JOIN current_items AS current ON current.id = creation.id
         JOIN item_history AS task ON (task.id, task.revision) = (current.id, current.revision)
         JOIN current_items AS owner ON owner.id = task.item ->> '$.fields.goal_id'
         JOIN item_history AS goal ON (goal.id, goal.revision) = (owner.id, owner.revision)
         LEFT JOIN task_attempts AS attempt ON attempt.task_id = task.id AND attempt.status = 'current'
         WHERE creation.subject_type = 'item' AND creation.kind = 'task' AND creation.change = 'create'
           AND (?2 IS NULL OR owner.id = ?2)
           AND (?4 IS NULL OR (task.id = ?4 AND task.revision = ?5))
           AND goal.item ->> '$.kind' = 'goal'
           AND goal.item ->> '$.state' = 'active'
           AND (goal.item ->> '$.recovery' IS NULL OR json_type(goal.item, '$.recovery.required') = 'false')
           AND (task.item ->> '$.recovery' IS NULL OR json_type(task.item, '$.recovery.required') = 'false')
           AND (
               (task.item ->> '$.state' = 'ready' AND attempt.attempt_id IS NULL)
               OR
               (task.item ->> '$.state' = 'claimed' AND rtrim(attempt.expires_at, 'Z') <= ?1)
           )
           AND NOT EXISTS (
               SELECT 1 FROM json_each(task.item, '$.fields.required_capabilities') AS required
               WHERE NOT EXISTS (SELECT 1 FROM json_each(?3) AS provided WHERE provided.value = required.value)
           )
           AND NOT EXISTS (
               SELECT 1 FROM json_each(task.item, '$.fields.dependencies') AS dependency
               LEFT JOIN current_items AS prereq ON prereq.id = dependency.value
               LEFT JOIN item_history AS done ON (done.id, done.revision) = (prereq.id, prereq.revision)
               WHERE done.item ->> '$.state' IS NOT 'done'
                  OR done.item ->> '$.kind' IS NOT 'task'
                  OR done.item ->> '$.fields.goal_id' IS NOT owner.id
           )
         ORDER BY task.item ->> '$.fields.priority' DESC, creation.seq, task.id",
    )?;
    let mut rows = query.query(params![
        now.sort_key(),
        goal_id,
        capabilities.to_string(),
        task_ref.and_then(|reference| reference["id"].as_str()),
        task_ref.and_then(|reference| reference["revision"].as_i64()),
    ])?;
    while let Some(row) = rows.next()? {
        // SQLite date arithmetic rounds fractional seconds. Compare authored
        // timestamps in UTC at their original precision.
        if let Some(not_before) = row.get::<_, Option<String>>(4)?
            && UtcInstant::parse(&not_before).is_none_or(|instant| &instant > now)
        {
            continue;
        }
        let task_id: String = row.get(0)?;
        let task = read_item(tx, &task_id, Some(row.get(1)?))?.ok_or_else(|| {
            vault_error(VaultErrorKind::Other, "eligible Task revision is missing")
        })?;
        return Ok(Some(Candidate {
            task,
            goal_id: row.get(2)?,
            goal_revision: row.get(3)?,
        }));
    }
    Ok(None)
}

fn claim_token() -> Result<String, VaultError> {
    // Use OS entropy for the bearer token and fail if it is unavailable.
    let mut bytes = [0; 32];
    random_bytes(&mut bytes)?;
    let mut token = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(token, "{byte:02x}").expect("writing to a String is infallible");
    }
    Ok(token)
}

#[cfg(unix)]
fn random_bytes(bytes: &mut [u8]) -> io::Result<()> {
    use std::{fs::File, io::Read};
    File::open("/dev/urandom")?.read_exact(bytes)
}

#[cfg(windows)]
fn random_bytes(bytes: &mut [u8]) -> io::Result<()> {
    #[link(name = "bcryptprimitives")]
    unsafe extern "system" {
        fn ProcessPrng(data: *mut u8, len: usize) -> i32;
    }
    // The buffer is valid and writable for its full length.
    if unsafe { ProcessPrng(bytes.as_mut_ptr(), bytes.len()) } == 0 {
        return Err(io::Error::other("could not obtain randomness from Windows"));
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn random_bytes(_: &mut [u8]) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "OS randomness is unavailable",
    ))
}
