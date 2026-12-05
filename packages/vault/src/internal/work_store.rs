use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Serialize, de::DeserializeOwned};

use crate::{Task, TaskAttempt, VaultError};

use super::{storage_error, time::compare_utc};

pub(crate) fn create_schema(database: &Transaction<'_>) -> Result<(), VaultError> {
    database
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS work_revisions (
                item_id TEXT NOT NULL,
                revision INTEGER NOT NULL,
                details_json TEXT NOT NULL,
                PRIMARY KEY (item_id, revision),
                FOREIGN KEY (item_id, revision) REFERENCES record_versions (item_id, revision)
            );
            CREATE TABLE IF NOT EXISTS task_attempts (
                task_id TEXT NOT NULL REFERENCES record_heads (item_id),
                attempt INTEGER NOT NULL,
                attempt_json TEXT NOT NULL,
                token_hash TEXT,
                goal_content_revision INTEGER NOT NULL,
                PRIMARY KEY (task_id, attempt)
            );
            CREATE UNIQUE INDEX IF NOT EXISTS task_live_attempt
                ON task_attempts (task_id) WHERE token_hash IS NOT NULL;",
        )
        .map_err(storage_error)
}

pub(crate) fn next_task(
    database: &Connection,
    capabilities: &[String],
    now: &str,
) -> Result<Option<(Task, u64)>, VaultError> {
    let capabilities = serde_json::to_string(capabilities).map_err(storage_error)?;
    let mut statement = database
        .prepare(
            "SELECT task.record_json, json_extract(goal.record_json, '$.content_revision')
             FROM record_heads head
             JOIN record_versions task ON (task.item_id, task.revision) = (head.item_id, head.revision)
             JOIN record_versions original ON original.sequence = (
                 SELECT min(sequence) FROM record_versions WHERE item_id = head.item_id
             )
             JOIN record_heads owner ON owner.item_id = json_extract(task.record_json, '$.payload.goal_id')
             JOIN record_versions goal ON (goal.item_id, goal.revision) = (owner.item_id, owner.revision)
             LEFT JOIN task_attempts live ON live.task_id = head.item_id AND live.token_hash IS NOT NULL
             WHERE head.kind = 'task' AND owner.kind = 'goal'
               AND json_extract(goal.record_json, '$.state') = 'active'
               AND (json_extract(task.record_json, '$.state') = 'ready'
                    OR (json_extract(task.record_json, '$.state') = 'claimed'
                        AND json_extract(live.attempt_json, '$.expires_at') <= ?1))
               AND NOT EXISTS (
                   SELECT 1 FROM json_each(task.record_json, '$.payload.required_capabilities') required
                   WHERE NOT EXISTS (SELECT 1 FROM json_each(?2) offered WHERE offered.value = required.value)
               )
               AND NOT EXISTS (
                   SELECT 1 FROM json_each(task.record_json, '$.payload.depends_on') dependency
                   WHERE NOT EXISTS (
                       SELECT 1 FROM record_heads prior
                       JOIN record_versions version
                         ON (version.item_id, version.revision) = (prior.item_id, prior.revision)
                       WHERE prior.item_id = dependency.value AND prior.kind = 'task'
                         AND json_extract(version.record_json, '$.state') = 'done'
                   )
               )
             ORDER BY json_extract(task.record_json, '$.payload.priority') DESC, original.sequence, head.item_id",
        )
        .map_err(storage_error)?;
    let mut rows = statement
        .query(params![now, capabilities])
        .map_err(storage_error)?;
    while let Some(row) = rows.next().map_err(storage_error)? {
        let json: String = row.get(0).map_err(storage_error)?;
        let task: Task = serde_json::from_str(&json).map_err(storage_error)?;
        if task
            .payload
            .not_before
            .as_deref()
            .is_none_or(|due| !compare_utc(due, now).is_gt())
        {
            let content_revision = row.get::<_, i64>(1).map_err(storage_error)?;
            return Ok(Some((
                task,
                u64::try_from(content_revision).map_err(storage_error)?,
            )));
        }
    }
    Ok(None)
}

pub(crate) fn has_open_tasks(database: &Connection, goal_id: &str) -> Result<bool, VaultError> {
    database
        .query_row(
            "SELECT EXISTS (
                SELECT 1 FROM record_heads head
                JOIN record_versions task ON (task.item_id, task.revision) = (head.item_id, head.revision)
                WHERE head.kind = 'task' AND json_extract(task.record_json, '$.payload.goal_id') = ?1
                  AND json_extract(task.record_json, '$.state') NOT IN ('done', 'cancelled')
            )",
            [goal_id],
            |row| row.get(0),
        )
        .map_err(storage_error)
}

pub(crate) fn save_details(
    database: &Transaction<'_>,
    item_id: &str,
    revision: u64,
    details: &impl Serialize,
) -> Result<(), VaultError> {
    let revision = i64::try_from(revision).map_err(storage_error)?;
    let json = serde_json::to_string(details).map_err(storage_error)?;
    database
        .execute(
            "INSERT INTO work_revisions (item_id, revision, details_json) VALUES (?1, ?2, ?3)",
            params![item_id, revision, json],
        )
        .map_err(storage_error)?;
    Ok(())
}

pub(crate) fn read_details<T: DeserializeOwned>(
    database: &Connection,
    item_id: &str,
    revision: u64,
) -> Result<Option<T>, VaultError> {
    let revision = i64::try_from(revision).map_err(storage_error)?;
    // A later edit to the planner definition inherits the last execution or resolution.
    let json: Option<String> = database
        .query_row(
            "SELECT details_json FROM work_revisions WHERE item_id = ?1 AND revision <= ?2
             ORDER BY revision DESC LIMIT 1",
            params![item_id, revision],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)?;
    json.map(|json| serde_json::from_str(&json).map_err(storage_error))
        .transpose()
}

pub(crate) fn completed_artifacts(
    database: &Connection,
    task_id: &str,
) -> Result<Vec<serde_json::Map<String, serde_json::Value>>, VaultError> {
    let json: Option<String> = database
        .query_row(
            "SELECT json_extract(attempt_json, '$.external_refs') FROM task_attempts
             WHERE task_id = ?1 AND json_extract(attempt_json, '$.outcome') = 'succeeded'
             ORDER BY attempt DESC LIMIT 1",
            [task_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)?;
    json.map(|json| serde_json::from_str(&json).map_err(storage_error))
        .transpose()
        .map(Option::unwrap_or_default)
}

pub(crate) fn attempts(
    database: &Connection,
    task_id: &str,
) -> Result<Vec<TaskAttempt>, VaultError> {
    let mut statement = database
        .prepare("SELECT attempt_json FROM task_attempts WHERE task_id = ?1 ORDER BY attempt")
        .map_err(storage_error)?;
    let mut rows = statement.query([task_id]).map_err(storage_error)?;
    let mut attempts = Vec::new();
    while let Some(row) = rows.next().map_err(storage_error)? {
        let json: String = row.get(0).map_err(storage_error)?;
        attempts.push(serde_json::from_str(&json).map_err(storage_error)?);
    }
    Ok(attempts)
}

pub(crate) struct LiveAttempt {
    pub attempt: TaskAttempt,
    pub token_hash: String,
    pub goal_content_revision: u64,
}

pub(crate) fn live_attempt(
    database: &Connection,
    task_id: &str,
) -> Result<Option<LiveAttempt>, VaultError> {
    let row: Option<(String, String, i64)> = database
        .query_row(
            "SELECT attempt_json, token_hash, goal_content_revision FROM task_attempts
             WHERE task_id = ?1 AND token_hash IS NOT NULL",
            [task_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(storage_error)?;
    row.map(|(json, token_hash, goal_content_revision)| {
        Ok(LiveAttempt {
            attempt: serde_json::from_str(&json).map_err(storage_error)?,
            token_hash,
            goal_content_revision: u64::try_from(goal_content_revision).map_err(storage_error)?,
        })
    })
    .transpose()
}

pub(crate) fn insert_attempt(
    database: &Transaction<'_>,
    live: &LiveAttempt,
) -> Result<(), VaultError> {
    let number = i64::try_from(live.attempt.attempt).map_err(storage_error)?;
    let goal_revision = i64::try_from(live.goal_content_revision).map_err(storage_error)?;
    let json = serde_json::to_string(&live.attempt).map_err(storage_error)?;
    database
        .execute(
            "INSERT INTO task_attempts (task_id, attempt, attempt_json, token_hash, goal_content_revision)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![live.attempt.task_id, number, json, live.token_hash, goal_revision],
        )
        .map_err(storage_error)?;
    Ok(())
}

pub(crate) fn save_attempt(
    database: &Transaction<'_>,
    attempt: &TaskAttempt,
) -> Result<(), VaultError> {
    let number = i64::try_from(attempt.attempt).map_err(storage_error)?;
    let json = serde_json::to_string(attempt).map_err(storage_error)?;
    database
        .execute(
            "UPDATE task_attempts
             SET attempt_json = ?3, token_hash = CASE WHEN ?4 THEN NULL ELSE token_hash END
             WHERE task_id = ?1 AND attempt = ?2",
            params![attempt.task_id, number, json, attempt.outcome.is_some()],
        )
        .map_err(storage_error)?;
    Ok(())
}

pub(crate) fn find_attempt(
    database: &Connection,
    task_id: &str,
    attempt_id: &str,
) -> Result<Option<TaskAttempt>, VaultError> {
    let json: Option<String> = database
        .query_row(
            "SELECT attempt_json FROM task_attempts
             WHERE task_id = ?1 AND json_extract(attempt_json, '$.id') = ?2",
            params![task_id, attempt_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)?;
    json.map(|json| serde_json::from_str(&json).map_err(storage_error))
        .transpose()
}
