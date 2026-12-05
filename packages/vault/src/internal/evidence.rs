use std::collections::HashSet;
use std::time::SystemTime;

use rusqlite::{TransactionBehavior, params};

use crate::internal::{
    check_deadline, record_store,
    requests::{Write, sha256},
    storage_error, time,
};
use crate::planner::{
    cursor_prefix, cursor_value, mutate, require_kind, required, summary_page, validate_limit,
};
use crate::{
    CheckReport, ItemPage, Materialization, MaterializationEvent, MaterializationReport,
    RecordCheck, RecordKind, SearchText, VaultError, VaultSession,
};

pub(super) fn search_text(
    session: &VaultSession<'_>,
    args: SearchText,
) -> Result<ItemPage, VaultError> {
    validate_limit(args.limit)?;
    required("query", &args.query)?;
    if args.query.contains('\0') {
        return Err(VaultError::ValidationError { field: "query" });
    }
    let filters =
        serde_json::to_vec(&(&args.query, args.kind, &args.goal_id)).map_err(storage_error)?;
    let prefix = format!("{}{}:", cursor_prefix(session, "search"), sha256(&filters));
    let after = cursor_value(args.cursor.as_deref(), &prefix, "cursor")?.unwrap_or_default();
    // Quote the search text so punctuation is interpreted by the tokenizer.
    let phrase = format!("\"{}\"", args.query.replace('"', "\"\""));
    let items =
        session.with_read(|db| record_store::search_summaries(db, &args, after, &phrase))?;
    Ok(summary_page(items, args.limit, |item| {
        format!("{prefix}{}", item.id)
    }))
}

pub(super) fn register_materialization(
    session: &VaultSession<'_>,
    invocation_id: &str,
    content: Materialization,
) -> Result<(), VaultError> {
    required("invocation_id", invocation_id)?;
    required("item_id", &content.item_id)?;
    required("operation", &content.operation)?;
    if content
        .line_range
        .is_some_and(|range| range.start_line == 0 || range.start_line > range.end_line)
    {
        return Err(VaultError::ValidationError {
            field: "line_range",
        });
    }
    let returned_at = SystemTime::now();
    let deadline = session
        .invocation
        .as_ref()
        .map(|invocation| invocation.deadline);
    session.vault.with_database(deadline, |database| {
        let transaction = database
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        check_deadline(deadline)?;
        record_store::read(&transaction, &content.item_id, Some(content.revision))?;
        let returned_at = time::utc_timestamp(&transaction, returned_at)?;
        let content = serde_json::to_string(&content).map_err(storage_error)?;
        transaction
            .execute(
                "INSERT INTO materialization_events (actor, invocation_id, returned_at, content_json)
                 VALUES (?1, ?2, ?3, ?4)",
                params![session.actor, invocation_id, returned_at, content],
            )
            .map_err(storage_error)?;
        check_deadline(deadline)?;
        transaction.commit().map_err(storage_error)
    })
}

pub(super) fn materializations(
    session: &VaultSession<'_>,
    invocation_id: &str,
) -> Result<MaterializationReport, VaultError> {
    required("invocation_id", invocation_id)?;
    session.with_read(|database| {
        let mut statement = database
            .prepare(
                "SELECT returned_at, content_json FROM materialization_events
                 WHERE actor = ?1 AND invocation_id = ?2 ORDER BY sequence",
            )
            .map_err(storage_error)?;
        let mut rows = statement
            .query(params![session.actor, invocation_id])
            .map_err(storage_error)?;
        let mut events = Vec::new();
        while let Some(row) = rows.next().map_err(storage_error)? {
            let json: String = row.get(1).map_err(storage_error)?;
            events.push(MaterializationEvent {
                actor: session.actor.into(),
                invocation_id: invocation_id.into(),
                returned_at: row.get(0).map_err(storage_error)?,
                content: serde_json::from_str(&json).map_err(storage_error)?,
            });
        }
        let distinct_revisions = events
            .iter()
            .map(|event| (event.content.item_id.as_str(), event.content.revision))
            .collect::<HashSet<_>>()
            .len();
        Ok(MaterializationReport {
            events,
            distinct_revisions,
        })
    })
}

pub(super) fn record_check(
    session: &VaultSession<'_>,
    args: RecordCheck,
) -> Result<CheckReport, VaultError> {
    mutate(session, "record_check", &args.request_id, &args, |write| {
        apply_record_check(write, &args)
    })
}

pub(crate) fn apply_record_check(
    write: &Write<'_, '_>,
    args: &RecordCheck,
) -> Result<CheckReport, VaultError> {
    required("item_id", &args.item_id)?;
    required("method", &args.method)?;
    required("scope", &args.scope)?;
    required("note", &args.note)?;
    let content_revision = record_store::require_content_revision(
        write.database,
        &args.item_id,
        args.expected_content_revision,
    )?;
    if args.evidence_ids.is_empty() {
        return Err(VaultError::ValidationError {
            field: "evidence_ids",
        });
    }
    for id in &args.evidence_ids {
        require_kind(write.database, id, RecordKind::Observation, "evidence_ids")?;
    }
    let report = CheckReport {
        item_id: args.item_id.clone(),
        content_revision: args.expected_content_revision,
        outcome: args.outcome,
        method: args.method.clone(),
        scope: args.scope.clone(),
        evidence_ids: args.evidence_ids.clone(),
        note: args.note.clone(),
        actor: write.actor.into(),
        reported_at: write.timestamp.into(),
    };
    let json = serde_json::to_string(&report).map_err(storage_error)?;
    write
        .database
        .execute(
            "INSERT INTO check_reports (item_id, content_revision, report_json) VALUES (?1, ?2, ?3)",
            params![report.item_id, content_revision, json],
        )
        .map_err(storage_error)?;
    Ok(report)
}

pub(super) fn list_check_reports(
    session: &VaultSession<'_>,
    item_id: &str,
    content_revision: u64,
) -> Result<Vec<CheckReport>, VaultError> {
    required("item_id", item_id)?;
    session.with_read(|database| {
        let revision = record_store::require_content_revision(database, item_id, content_revision)?;
        let mut statement = database
            .prepare(
                "SELECT report_json FROM check_reports
                 WHERE item_id = ?1 AND content_revision = ?2 ORDER BY sequence",
            )
            .map_err(storage_error)?;
        let mut rows = statement
            .query(params![item_id, revision])
            .map_err(storage_error)?;
        let mut reports = Vec::new();
        while let Some(row) = rows.next().map_err(storage_error)? {
            let json: String = row.get(0).map_err(storage_error)?;
            reports.push(serde_json::from_str(&json).map_err(storage_error)?);
        }
        Ok(reports)
    })
}
