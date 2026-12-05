use std::sync::OnceLock;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use vault::{
    CheckOutcome, ItemPage, ItemState, ListItems, Mode, PROCEDURE_API_VERSION, ProcedureRevision,
    ProcedureSummary, ReadItem, Record, RecordKind, VaultError, VaultSession,
};

use super::context::{CallError, deferred_page};

pub(super) fn definitions() -> &'static [ProcedureRevision] {
    static DEFINITIONS: OnceLock<[ProcedureRevision; 6]> = OnceLock::new();
    DEFINITIONS.get_or_init(|| [
        definition(
            "builtin.inbox",
            "List triggers needing initial or revised triage, their goal links, and active concerns.",
            Mode::Read,
            r#"import context
context.list_inbox(cursor=args.get('cursor'), limit=args.get('limit', 50))
"#,
            json!({"cursor": {"type": ["string", "null"]}, "limit": {"type": "integer"}}),
            &[],
        ),
        definition(
            "builtin.worker.next",
            "Atomically claim one eligible task and retrieve its mandatory guidance. Use a new request ID for each new poll.",
            Mode::Work,
            r#"import context
claim = context.claim_next_task(capabilities=args.get('capabilities'),
                                lease_seconds=args.get('lease_seconds', 600),
                                request_id=args['request_id'])
result = {'status': 'idle'}
if claim is not None:
    brief = context.get_task_context(claim['task']['id'], args.get('max_bytes', 24000))
    result = {'status': 'claimed', 'claim': claim, 'context': brief}
result
"#,
            json!({
                "request_id": {"type": "string"},
                "capabilities": {"type": ["array", "null"], "items": {"type": "string"}},
                "lease_seconds": {"type": "integer"},
                "max_bytes": {"type": "integer"},
            }),
            &["request_id"],
        ),
        definition(
            "builtin.goal.brief",
            "Retrieve a bounded goal brief with criteria, task progress, assessments, and evidence.",
            Mode::Read,
            r#"import context
context.get_goal_context(args['goal_id'], args.get('max_bytes', 24000))
"#,
            json!({"goal_id": {"type": "string"}, "max_bytes": {"type": "integer"}}),
            &["goal_id"],
        ),
        definition(
            "builtin.assessment.brief",
            "Retrieve a bounded Assessment brief with scope, uncertainty, and exact basis revisions.",
            Mode::Read,
            r#"import context
context.get_assessment_context(args['assessment_id'], args.get('max_bytes', 24000))
"#,
            json!({"assessment_id": {"type": "string"}, "max_bytes": {"type": "integer"}}),
            &["assessment_id"],
        ),
        definition(
            "builtin.changed",
            "Read a bounded page of semantic changes, optionally filtered by kind.",
            Mode::Read,
            r#"import context
context.changes(after=args.get('after'), through=args.get('through'),
                kinds=args.get('kinds'), limit=args.get('limit', 100))
"#,
            json!({
                "after": {"type": ["string", "null"]},
                "through": {"type": ["string", "null"]},
                "kinds": {"type": ["array", "null"], "items": {"type": "string"}},
                "limit": {"type": "integer"},
            }),
            &[],
        ),
        definition(
            "builtin.review_due",
            "Find deferred triggers due for review and observations with a contradicted freshness check. A later confirmed freshness check of the same content revision clears the signal.",
            Mode::Read,
            r#"import context
context.list_due_reviews(due_at=args.get('due_at'), cursor=args.get('cursor'),
                         limit=args.get('limit', 50))
"#,
            json!({
                "due_at": {"type": ["string", "null"]},
                "cursor": {"type": ["string", "null"]},
                "limit": {"type": "integer"},
            }),
            &[],
        ),
    ])
}

fn definition(
    alias: &str,
    description: &str,
    mode: Mode,
    code: &str,
    properties: Value,
    required: &[&str],
) -> ProcedureRevision {
    ProcedureRevision {
        summary: ProcedureSummary {
            alias: alias.into(),
            description: description.into(),
            parameters: json!({
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false,
            }),
            mode,
            api_version: PROCEDURE_API_VERSION.into(),
            revision: 1,
            source_hash: format!("{:x}", Sha256::digest(code.as_bytes())),
            created_by: "builtin".into(),
            updated_by: "builtin".into(),
            created_at: "2026-12-05T00:00:00Z".into(),
            updated_at: "2026-12-05T00:00:00Z".into(),
        },
        code: code.into(),
    }
}

pub(super) fn inbox(
    session: &VaultSession<'_>,
    cursor: Option<&str>,
    limit: usize,
) -> Result<Value, CallError> {
    let (triggers, concerns) = positions("inbox", cursor)?;
    let triggers = scan_items(session, triggers, limit, RecordKind::Trigger, None)?;
    let concerns = scan_items(
        session,
        concerns,
        limit,
        RecordKind::Concern,
        Some(ItemState::Active),
    )?;
    let mut selected = Vec::new();
    for item in triggers.items {
        let Record::Trigger(trigger) = session.read_record(ReadItem {
            item_id: item.id.clone(),
            revision: Some(item.revision),
        })?
        else {
            unreachable!("trigger listing contains triggers");
        };
        let triage = trigger.payload.triage;
        if triage.as_ref().is_none_or(|review| {
            trigger
                .payload
                .observation_ids
                .iter()
                .any(|id| !review.reviewed_observation_ids.contains(id))
        }) {
            let mut entry = serde_json::to_value(item)?;
            entry["goal_ids"] = json!(triage.map(|review| review.goal_ids).unwrap_or_default());
            selected.push(entry);
        }
    }
    let next = continuation("inbox", triggers.next_cursor, concerns.next_cursor);
    Ok(json!({
        "triggers": selected,
        "concerns": concerns.items,
        "has_more": next.is_some(),
        "next_cursor": next,
    }))
}

pub(super) fn review_due(
    session: &VaultSession<'_>,
    due_at: Option<i128>,
    cursor: Option<&str>,
    limit: usize,
) -> Result<Value, CallError> {
    let (deferred, observations) = positions("review_due", cursor)?;
    let deferred = match deferred {
        Position::Done => empty_page(),
        position => deferred_page(session, due_at, position.cursor(), limit)?,
    };
    let observations = scan_items(session, observations, limit, RecordKind::Observation, None)?;
    let mut stale = Vec::new();
    for item in observations.items {
        let reports = session.list_check_reports(&item.id, item.content_revision)?;
        let freshness = reports.iter().rev().find(|report| {
            report.scope == "freshness" && report.outcome != CheckOutcome::Inconclusive
        });
        if freshness.is_some_and(|report| report.outcome == CheckOutcome::Contradicted) {
            stale.push(item);
        }
    }
    let next = continuation("review_due", deferred.next_cursor, observations.next_cursor);
    Ok(json!({
        "deferred_triggers": deferred.items,
        "stale_observations": stale,
        "has_more": next.is_some(),
        "next_cursor": next,
    }))
}

enum Position<'a> {
    Start,
    After(&'a str),
    Done,
}

impl<'a> Position<'a> {
    fn cursor(&self) -> Option<&'a str> {
        match *self {
            Self::After(cursor) => Some(cursor),
            Self::Start | Self::Done => None,
        }
    }
}

fn positions<'a>(
    scope: &str,
    cursor: Option<&'a str>,
) -> Result<(Position<'a>, Position<'a>), VaultError> {
    let Some(cursor) = cursor else {
        return Ok((Position::Start, Position::Start));
    };
    let invalid = || VaultError::ValidationError { field: "cursor" };
    let (kind, positions) = cursor.split_once('|').ok_or_else(invalid)?;
    let (first, second) = positions.split_once('|').ok_or_else(invalid)?;
    if kind != scope || (first.is_empty() && second.is_empty()) || second.contains('|') {
        return Err(invalid());
    }
    fn position(cursor: &str) -> Position<'_> {
        if cursor.is_empty() {
            Position::Done
        } else {
            Position::After(cursor)
        }
    }
    Ok((position(first), position(second)))
}

fn continuation(scope: &str, first: Option<String>, second: Option<String>) -> Option<String> {
    (first.is_some() || second.is_some()).then(|| {
        format!(
            "{scope}|{}|{}",
            first.unwrap_or_default(),
            second.unwrap_or_default()
        )
    })
}

fn scan_items(
    session: &VaultSession<'_>,
    position: Position<'_>,
    limit: usize,
    kind: RecordKind,
    state: Option<ItemState>,
) -> Result<ItemPage, VaultError> {
    if matches!(position, Position::Done) {
        return Ok(empty_page());
    }
    session.list_items(ListItems {
        kind: Some(kind),
        state,
        cursor: position.cursor().map(str::to_owned),
        limit,
        ..ListItems::default()
    })
}

fn empty_page() -> ItemPage {
    ItemPage {
        items: Vec::new(),
        next_cursor: None,
        has_more: false,
    }
}
