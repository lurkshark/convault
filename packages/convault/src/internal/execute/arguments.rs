use monty_types::CallArgs;
use serde_json::{Map, Value, json};

use crate::{
    FixtureErrorKind, FixtureLimit, FixtureLimits,
    limits::{CallBudget, ExecutionError, execution_error_kind},
    store::{CheckpointDefinition, ClaimAuthority, DomainError, Kind, Mutation, scripts},
};

use super::{Call, Directory, Operation, ReadTarget, TextSlice};

#[path = "batch.rs"]
mod batch;
#[path = "script_schema.rs"]
mod script_schema;
pub(super) use batch::validate_input as validate_batch_input;
pub(crate) use batch::{Batch, charge_result as charge_batch_result};

const MAX_AUTHORED_BODY_BYTES: usize = 256 * 1024;

fn signature(operation: Operation) -> (&'static [&'static str], &'static [&'static str]) {
    match operation {
        Operation::ApplyBatch => (&["operations"], &["request_id"]),
        Operation::CreateItem => (
            &[],
            &[
                "kind",
                "title",
                "body",
                "fields",
                "request_id",
                "tags",
                "summary",
                "state",
                "work_key",
                "related_to",
            ],
        ),
        Operation::SetState => (
            &["item_id", "state"],
            &[
                "expected_revision",
                "request_id",
                "note",
                "replacement_ref",
                "revoke_claim",
                "reconcile",
            ],
        ),
        Operation::ReviseItem => (
            &["item_id"],
            &["expected_revision", "changes", "request_id"],
        ),
        Operation::GetItem => (&["item_id"], &["revision"]),
        Operation::GetContext => (&["item_id"], &["max_bytes", "summary"]),
        Operation::LookupWork => (&["kind", "work_key"], &["goal_id"]),
        Operation::ListItems => (&[], &["filters", "limit", "cursor", "with_check_time"]),
        Operation::ListLinks => (&["item_id"], &["direction", "limit", "cursor"]),
        Operation::ReadGuidance => (&[], &["revision", "with_check_time"]),
        Operation::SaveScript => (
            &["alias"],
            &[
                "expected_revision",
                "description",
                "code",
                "max_capabilities",
                "request_id",
                "args_schema",
            ],
        ),
        Operation::ReadScript => (&["alias"], &["revision"]),
        Operation::ListScripts => (&[], &["limit", "cursor"]),
        Operation::ReadText => (
            &["path"],
            &["start_line", "max_lines", "max_bytes", "cursor"],
        ),
        Operation::ListPaths => (&["pattern"], &["limit", "cursor"]),
        Operation::SearchText => (&["query"], &["filters", "limit", "cursor"]),
        Operation::ReviseGuidance => (&[], &["expected_revision", "body", "request_id"]),
        Operation::PeekNextTask => (&[], &["capabilities", "goal_id", "summary"]),
        Operation::ClaimNextTask => (
            &[],
            &[
                "capabilities",
                "request_id",
                "goal_id",
                "lease_seconds",
                "task_ref",
            ],
        ),
        Operation::GetClaimStatus => (&["task_id", "attempt_id"], &[]),
        Operation::RenewClaim => (
            &["task_id"],
            &["attempt_id", "token", "request_id", "lease_seconds"],
        ),
        Operation::ReleaseClaim => (
            &["task_id"],
            &["attempt_id", "token", "disposition", "note", "request_id"],
        ),
        Operation::CompleteTask => (
            &["task_id"],
            &[
                "attempt_id",
                "token",
                "expected_revision",
                "result_note",
                "result_refs",
                "request_id",
            ],
        ),
        Operation::FinishGoal => (
            &["goal_id"],
            &[
                "expected_revision",
                "expected_guidance_revision",
                "completion_note",
                "result_refs",
                "request_id",
            ],
        ),
        Operation::ReportAttemptEvidence => (
            &["task_id"],
            &["attempt_id", "evidence_refs", "note", "request_id"],
        ),
        Operation::GetSourceProgress => (
            &["source_id"],
            &["stream", "purpose", "parameters", "include_scans"],
        ),
        Operation::RecordScan => (&["report"], &["request_id"]),
        Operation::RecordReview => (&["review"], &["request_id"]),
        Operation::ListReviews => (
            &[],
            &[
                "concern_id",
                "input_id",
                "due_before",
                "limit",
                "cursor",
                "with_check_time",
            ],
        ),
        Operation::GetReceipt => (&["request_id"], &[]),
        Operation::Changes => (
            &["subscription"],
            &["filters", "cursor", "after_seq", "limit"],
        ),
        Operation::GetCheckpoint => (&["consumer"], &["filters", "processor_version"]),
        Operation::PutCheckpoint => (
            &["consumer"],
            &[
                "expected_version",
                "filters",
                "processor_version",
                "cursor",
                "request_id",
                "reset_reason",
            ],
        ),
    }
}

pub(crate) async fn decode(
    operation: Operation,
    args: &CallArgs,
) -> Result<Map<String, Value>, DomainError> {
    let (positional, keywords) = signature(operation);
    if args.args().len() > positional.len()
        || args.kwargs().len() > positional.len() + keywords.len()
    {
        return Err(invalid("unexpected arguments"));
    }
    let mut budget = CallBudget::new();
    let mut values = Map::new();
    for (name, arg) in positional.iter().copied().zip(args.args()) {
        let value = budget
            .decode(arg)
            .await
            .map_err(|error| decode_error(operation, error))?;
        values.insert(name.into(), value);
    }
    for (name, arg) in args.kwargs() {
        let name = name
            .as_str()
            .ok_or_else(|| invalid("argument name must be a string"))?;
        if !(keywords.contains(&name) || positional.contains(&name)) || values.contains_key(name) {
            return Err(invalid("unexpected or duplicate argument"));
        }
        let value = budget
            .decode(arg)
            .await
            .map_err(|error| decode_error(operation, error))?;
        values.insert(name.into(), value);
    }
    if matches!(operation, Operation::ApplyBatch) {
        validate_batch_input(&values)?;
    }
    Ok(values)
}

fn decode_error(operation: Operation, error: ExecutionError) -> DomainError {
    if matches!(operation, Operation::ApplyBatch)
        && execution_error_kind(error.as_ref())
            == FixtureErrorKind::Limit(FixtureLimit::ResultBytes)
    {
        return batch::input_budget_exceeded();
    }
    invalid("expected bounded plain arguments")
}

pub(super) fn bounded_plain(arguments: &Map<String, Value>) -> bool {
    // Count named values as the guest decoder does, with depth zero per value.
    let limits = FixtureLimits::default();
    let mut remaining = limits.max_result_bytes;
    for (key, value) in arguments {
        let Some(rest) = remaining.checked_sub(json_string_size(key)) else {
            return false;
        };
        remaining = rest;
        if !charge_value(value, 0, limits.max_result_depth, &mut remaining) {
            return false;
        }
    }
    true
}

fn charge_value(value: &Value, depth: usize, max_depth: usize, remaining: &mut usize) -> bool {
    charge_plain_value(value, depth, max_depth, remaining).is_ok()
}

#[derive(Debug)]
enum PlainError {
    Shape,
    Bytes,
}

fn charge_bytes(remaining: &mut usize, bytes: usize) -> Result<(), PlainError> {
    *remaining = remaining.checked_sub(bytes).ok_or(PlainError::Bytes)?;
    Ok(())
}

fn charge_plain_value(
    value: &Value,
    depth: usize,
    max_depth: usize,
    remaining: &mut usize,
) -> Result<(), PlainError> {
    if depth > max_depth {
        return Err(PlainError::Shape);
    }
    let bytes = match value {
        Value::Null => 4,
        Value::Bool(true) => 4,
        Value::Bool(false) => 5,
        Value::Number(number) if number.is_i64() => number.to_string().len(),
        Value::Number(_) => return Err(PlainError::Shape),
        Value::String(text) => json_string_size(text),
        Value::Array(items) => 2 + items.len().saturating_sub(1),
        Value::Object(fields) => {
            return charge_plain_object(fields, depth + 1, max_depth, remaining);
        }
    };
    charge_bytes(remaining, bytes)?;
    if let Value::Array(items) = value {
        for item in items {
            charge_plain_value(item, depth + 1, max_depth, remaining)?;
        }
    }
    Ok(())
}

fn charge_plain_object(
    fields: &Map<String, Value>,
    field_depth: usize,
    max_depth: usize,
    remaining: &mut usize,
) -> Result<(), PlainError> {
    charge_bytes(remaining, 2 + fields.len().saturating_sub(1))?;
    for (key, value) in fields {
        charge_bytes(remaining, 1 + json_string_size(key))?;
        charge_plain_value(value, field_depth, max_depth, remaining)?;
    }
    Ok(())
}

fn json_string_size(text: &str) -> usize {
    text.len()
        + 2
        + text
            .bytes()
            .map(|byte| match byte {
                b'"' | b'\\' | 8 | b'\t' | b'\n' | 12 | b'\r' => 1,
                0..=31 => 5,
                _ => 0,
            })
            .sum::<usize>()
}

fn validate_names(operation: Operation, values: &Map<String, Value>) -> Result<(), DomainError> {
    let (positional, keywords) = signature(operation);
    if values
        .keys()
        .any(|name| !(positional.contains(&name.as_str()) || keywords.contains(&name.as_str())))
    {
        return Err(invalid("unexpected argument"));
    }
    Ok(())
}

pub(super) fn parse(operation: Operation, values: Map<String, Value>) -> Result<Call, DomainError> {
    validate_names(operation, &values)?;
    if matches!(operation, Operation::ApplyBatch) {
        return batch::parse(values);
    }
    let mut args = Arguments(values);
    match operation {
        Operation::GetItem => Ok(Call::GetItem {
            id: args.item_id()?,
            revision: args.revision()?,
        }),
        Operation::GetContext => {
            let id = args.item_id()?;
            let kind = Kind::from_id(&id)
                .filter(|kind| matches!(kind, Kind::Task | Kind::Concern | Kind::Goal))
                .ok_or_else(|| invalid("expected a Task, Concern, or Goal ID"))?;
            let max_bytes = args.integer_or_default("max_bytes", 65_536)?;
            let summary = args.optional_flag("summary")?;
            if summary && kind != Kind::Concern {
                return Err(invalid("context summary requires a Concern ID"));
            }
            Ok(Call::GetContext {
                id,
                kind,
                summary,
                max_bytes: u64::try_from(max_bytes)
                    .map_err(|_| invalid("max_bytes must be nonnegative"))?,
            })
        }
        Operation::LookupWork => lookup_work(args),
        Operation::ListItems => Ok(Call::ListItems {
            filters: filters(args.take("filters"))?,
            limit: args.page_limit()?,
            cursor: args.cursor()?,
            with_check_time: args.optional_flag("with_check_time")?,
        }),
        Operation::ListLinks => {
            let direction = args.0.remove("direction").unwrap_or_else(|| json!("both"));
            let direction = direction
                .as_str()
                .filter(|value| matches!(*value, "inbound" | "outbound" | "both"))
                .ok_or_else(|| invalid("direction must be inbound, outbound, or both"))?;
            Ok(Call::ListLinks {
                id: args.item_id()?,
                direction: direction.into(),
                limit: args.page_limit()?,
                cursor: args.cursor()?,
            })
        }
        Operation::ReadGuidance => Ok(Call::ReadGuidance {
            revision: args.revision()?,
            with_check_time: args.optional_flag("with_check_time")?,
        }),
        Operation::ReadScript => Ok(Call::ReadScript {
            alias: args.script_alias()?,
            revision: args.revision()?,
        }),
        Operation::ListScripts => Ok(Call::ListScripts {
            limit: args.page_limit()?,
            cursor: args.cursor()?,
        }),
        Operation::ReadText => read_text(args),
        Operation::ListPaths => {
            let pattern = args.0.remove("pattern").unwrap_or_else(|| json!("/*"));
            Ok(Call::ListPaths {
                directory: Directory::parse(
                    pattern
                        .as_str()
                        .ok_or_else(|| invalid("expected a virtual directory pattern"))?,
                )?,
                limit: args.page_limit()?,
                cursor: args.cursor()?,
            })
        }
        Operation::SearchText => search_text(args),
        Operation::PeekNextTask => {
            let (capabilities, goal_id) = task_selection(&mut args)?;
            Ok(Call::PeekNextTask {
                capabilities,
                goal_id,
                summary: args.optional_flag("summary")?,
            })
        }
        Operation::GetClaimStatus => Ok(Call::GetClaimStatus {
            task_id: args.task_id()?,
            attempt_id: args.required_string("attempt_id")?,
        }),
        Operation::GetSourceProgress => get_source_progress(args),
        Operation::ListReviews => list_reviews(args),
        Operation::GetReceipt => Ok(Call::GetReceipt {
            request_id: args.required_string("request_id")?,
        }),
        Operation::Changes => changes(args),
        Operation::GetCheckpoint => Ok(Call::GetCheckpoint {
            definition: checkpoint_definition(&mut args)?,
        }),
        _ => Ok(Call::Mutate {
            request_id: args.required_string("request_id")?,
            mutation: parse_mutation(operation, args)?,
        }),
    }
}

fn read_text(mut args: Arguments) -> Result<Call, DomainError> {
    let target = match args.take("path") {
        Value::String(path) => ReadTarget::parse(&path)?,
        reference => {
            exact_ref(&reference, None)?;
            ReadTarget::History {
                id: reference["id"].as_str().expect("validated item ID").into(),
                revision: positive_revision(&reference["revision"])?,
                vault_id: reference["vault_id"].as_str().map(str::to_owned),
            }
        }
    };
    let cursor = args.cursor()?;
    if cursor.is_some() && args.0.contains_key("start_line") {
        return Err(invalid("cursor and start_line are mutually exclusive"));
    }
    Ok(Call::ReadText {
        target,
        slice: TextSlice {
            start_line: args.positive_integer("start_line", 1)?,
            max_lines: args.positive_integer("max_lines", 200)?,
            max_bytes: args.positive_integer("max_bytes", 32_768)?,
            cursor,
        },
    })
}

fn search_text(mut args: Arguments) -> Result<Call, DomainError> {
    let kind = match args.take("filters") {
        Value::Null => None,
        Value::Object(filters) if filters.is_empty() => None,
        Value::Object(filters) if filters.len() == 1 => Some(
            filters
                .get("kind")
                .and_then(Value::as_str)
                .and_then(Kind::from_name)
                .ok_or_else(|| invalid("invalid search kind filter"))?,
        ),
        _ => return Err(invalid("search filters may specify only kind")),
    };
    Ok(Call::SearchText {
        query: args.required_string("query")?,
        kind,
        limit: args.page_limit()?,
        cursor: args.cursor()?,
    })
}

fn parse_mutation(operation: Operation, mut args: Arguments) -> Result<Mutation, DomainError> {
    match operation {
        Operation::CreateItem => create(args),
        Operation::SetState => set_state(args),
        Operation::ReviseItem => revise(args),
        Operation::SaveScript => save_script(args),
        Operation::ReviseGuidance => {
            let Value::String(body) = args.take("body") else {
                return Err(invalid("guidance body must be a string"));
            };
            if body.len() > 32 * 1024 {
                return Err(invalid("guidance body exceeds 32 KiB"));
            }
            Ok(Mutation::ReviseGuidance {
                expected_revision: args.expected_revision()?,
                body,
            })
        }
        Operation::ClaimNextTask => {
            let (capabilities, goal_id) = task_selection(&mut args)?;
            let task_ref = match args.take("task_ref") {
                Value::Null => None,
                reference => {
                    exact_ref(&reference, Some(Kind::Task))?;
                    Some(reference)
                }
            };
            Ok(Mutation::ClaimNextTask {
                capabilities,
                goal_id,
                lease_seconds: args.lease_seconds()?,
                task_ref,
            })
        }
        Operation::RenewClaim | Operation::ReleaseClaim | Operation::CompleteTask => {
            settle_attempt(operation, args)
        }
        Operation::FinishGoal => finish_goal(args),
        Operation::ReportAttemptEvidence => Ok(Mutation::ReportAttemptEvidence {
            task_id: args.task_id()?,
            attempt_id: args.required_string("attempt_id")?,
            evidence_refs: exact_refs(args.take("evidence_refs"), None)?,
            note: args.required_string("note")?,
        }),
        Operation::RecordScan => record_scan(args),
        Operation::RecordReview => record_review(args),
        Operation::PutCheckpoint => put_checkpoint(args),
        _ => Err(invalid("expected a mutation operation")),
    }
}

fn save_script(mut args: Arguments) -> Result<Mutation, DomainError> {
    let alias = args.script_alias()?;
    if scripts::is_reserved(&alias) {
        return Err(invalid("builtin script aliases are reserved"));
    }
    let expected_revision = args
        .take("expected_revision")
        .as_i64()
        .filter(|revision| *revision >= 0)
        .ok_or_else(|| invalid("expected_revision must be a nonnegative integer"))?;
    let Value::String(description) = args.take("description") else {
        return Err(invalid("script description must be a string"));
    };
    let Value::String(code) = args.take("code") else {
        return Err(invalid("script code must be a string"));
    };
    if code.len() > FixtureLimits::default().max_source_bytes {
        return Err(invalid("script source exceeds 64 KiB"));
    }
    let max_capabilities = canonical_set(args.take("max_capabilities"), 3, |value| {
        value.as_str().and_then(scripts::grant_named).is_some()
    })?;
    let args_schema = args.take("args_schema");
    if !script_schema::validate(&args_schema, None) {
        return Err(invalid(
            "args_schema must use the supported object schema subset within 8 KiB and eight levels",
        ));
    }
    Ok(Mutation::SaveScript {
        expected_revision,
        definition: json!({
            "alias": alias, "description": description, "code": code,
            "max_capabilities": max_capabilities, "args_schema": args_schema,
        }),
    })
}

fn get_source_progress(mut args: Arguments) -> Result<Call, DomainError> {
    let include_scans = args.optional_flag("include_scans")?;
    let mut scope = Value::Object(args.0);
    if !id_of_kind(&scope["source_id"], Kind::Source) {
        return Err(invalid("expected a Source ID"));
    }
    validate_scan_scope(&scope)?;
    scope.sort_all_objects();
    Ok(Call::GetSourceProgress {
        scope,
        include_scans,
    })
}

fn validate_scan_scope(scope: &Value) -> Result<(), DomainError> {
    if !nonempty_string(&scope["stream"])
        || !matches!(scope["purpose"].as_str(), Some("routine" | "investigation"))
        || !scope["parameters"].is_object()
    {
        return Err(invalid("invalid scan stream, purpose, or parameters"));
    }
    // Leave room for the receipt lookup wrapper around the historical parameters.
    let mut remaining = usize::MAX;
    if !charge_value(
        &scope["parameters"],
        4,
        FixtureLimits::default().max_result_depth,
        &mut remaining,
    ) {
        return Err(invalid("scan parameters exceed the nesting limit"));
    }
    Ok(())
}

fn record_scan(mut args: Arguments) -> Result<Mutation, DomainError> {
    let mut report = args.take("report");
    let fields = report
        .as_object()
        .ok_or_else(|| invalid("report must be an object"))?;
    if fields.keys().any(|key| {
        !matches!(
            key.as_str(),
            "source_ref"
                | "stream"
                | "purpose"
                | "parameters"
                | "outcome"
                | "coverage"
                | "observation_refs"
                | "diagnostic"
                | "progress"
        )
    }) {
        return Err(invalid("unexpected scan report field"));
    }
    validate_scan_scope(&report)?;
    if !report["source_ref"].is_null() {
        exact_ref(&report["source_ref"], Some(Kind::Source))?;
    }
    if !matches!(
        report["outcome"].as_str(),
        Some("complete" | "partial" | "unavailable")
    ) || !report["coverage"]
        .as_str()
        .is_some_and(|text| !text.trim().is_empty())
        || !(report["diagnostic"].is_null() || report["diagnostic"].is_string())
    {
        return Err(invalid("invalid scan outcome, coverage, or diagnostic"));
    }
    let refs = report["observation_refs"]
        .as_array()
        .ok_or_else(|| invalid("observation_refs must be a list"))?;
    for reference in refs {
        exact_ref(reference, Some(Kind::Observation))?;
    }
    let progress = &report["progress"];
    if !progress.is_null() {
        if report["source_ref"].is_null() || report["outcome"] == "unavailable" {
            return Err(invalid(
                "scan advancement requires a Source and available coverage",
            ));
        }
        validate_scan_advancement(progress)?;
    }
    report.sort_all_objects();
    Ok(Mutation::RecordScan { report })
}

fn validate_scan_advancement(progress: &Value) -> Result<(), DomainError> {
    let mode = progress["progress_mode"].as_str();
    let cursor = progress.get("cursor_after");
    if !progress.as_object().is_some_and(|fields| fields.len() == 4)
        || !progress["expected_progress_revision"]
            .as_i64()
            .is_some_and(|revision| revision >= 0)
        || !cursor.is_some_and(|cursor| cursor.is_null() || cursor.is_string())
        || !matches!(mode, Some("continue" | "restart" | "backfill" | "boundary"))
        || !progress["progress_note"]
            .as_str()
            .is_some_and(|note| mode == Some("continue") || !note.trim().is_empty())
    {
        return Err(invalid(
            "invalid scan progress revision, cursor, mode, or note",
        ));
    }
    Ok(())
}

fn record_review(mut args: Arguments) -> Result<Mutation, DomainError> {
    let mut review = args.take("review");
    let Some(fields) = review.as_object() else {
        return Err(invalid("review must be an object"));
    };
    if fields.keys().any(|key| {
        !matches!(
            key.as_str(),
            "concern_ref"
                | "input_refs"
                | "decision"
                | "goal_refs"
                | "rationale"
                | "review_after"
                | "supersedes_review_ids"
        )
    }) {
        return Err(invalid("unexpected review field"));
    }
    exact_ref(&review["concern_ref"], Some(Kind::Concern))?;
    if !review["rationale"]
        .as_str()
        .is_some_and(|text| !text.trim().is_empty())
    {
        return Err(invalid("review rationale must be nonblank"));
    }

    review["input_refs"] = exact_refs(review["input_refs"].take(), None)?;
    review["goal_refs"] = exact_refs(review["goal_refs"].take(), Some(Kind::Goal))?;
    review["supersedes_review_ids"] =
        canonical_set(review["supersedes_review_ids"].take(), 200, |id| {
            id.as_str().is_some_and(|id| !id.trim().is_empty())
        })?;
    let has_goals = review["goal_refs"]
        .as_array()
        .is_some_and(|refs| !refs.is_empty());
    let review_after = review.get("review_after");
    let valid = match review["decision"].as_str() {
        Some("goals") => has_goals && review_after.is_none(),
        Some("no_action") => !has_goals && review_after.is_none(),
        Some("defer") => {
            !has_goals
                && review_after
                    .and_then(Value::as_str)
                    .is_some_and(is_utc_timestamp)
        }
        _ => false,
    };
    if !valid {
        return Err(invalid(
            "invalid decision, resulting Goals, or review_after",
        ));
    }
    Ok(Mutation::RecordReview { review })
}

fn list_reviews(mut args: Arguments) -> Result<Call, DomainError> {
    let concern_id = match args.take("concern_id") {
        Value::Null => None,
        id if id_of_kind(&id, Kind::Concern) => id.as_str().map(str::to_owned),
        _ => return Err(invalid("expected a Concern ID")),
    };
    let input_id = match args.take("input_id") {
        Value::Null => None,
        Value::String(id) if is_item_id(&id) => Some(id),
        _ => return Err(invalid("invalid input item ID")),
    };
    let due_before = match args.take("due_before") {
        Value::Null => None,
        Value::String(cutoff) if is_utc_timestamp(&cutoff) => Some(cutoff),
        _ => return Err(invalid("due_before must be an RFC 3339 UTC timestamp")),
    };
    Ok(Call::ListReviews {
        concern_id,
        input_id,
        due_before,
        limit: args.page_limit()?,
        cursor: args.cursor()?,
        with_check_time: args.optional_flag("with_check_time")?,
    })
}

fn task_selection(args: &mut Arguments) -> Result<(Value, Option<String>), DomainError> {
    let capabilities = canonical_set(args.take("capabilities"), 64, |entry| {
        bounded_string(entry, 1, 256)
    })?;
    let goal_id = match args.take("goal_id") {
        Value::Null => None,
        goal_id if id_of_kind(&goal_id, Kind::Goal) => {
            Some(goal_id.as_str().expect("validated Goal ID").into())
        }
        _ => return Err(invalid("expected a Goal ID")),
    };
    Ok((capabilities, goal_id))
}

fn settle_attempt(operation: Operation, mut args: Arguments) -> Result<Mutation, DomainError> {
    let claim = ClaimAuthority {
        task_id: args.task_id()?,
        attempt_id: args.required_string("attempt_id")?,
        token: args.required_string("token")?,
    };
    let mutation = match operation {
        Operation::RenewClaim => Mutation::RenewClaim {
            claim,
            lease_seconds: args.lease_seconds()?,
        },
        Operation::ReleaseClaim => {
            let disposition = args.required_string("disposition")?;
            if !matches!(disposition.as_str(), "ready" | "blocked") {
                return Err(invalid("disposition must be ready or blocked"));
            }
            let note = args.required_string("note")?;
            if note.trim().is_empty() || note.len() > 2048 {
                return Err(invalid(
                    "release note must be nonblank and at most 2048 bytes",
                ));
            }
            Mutation::ReleaseClaim {
                claim,
                disposition,
                note,
            }
        }
        Operation::CompleteTask => {
            let result_note = args.required_string("result_note")?;
            if !item_body_fits(&result_note) {
                return Err(invalid("result note exceeds the authored body limit"));
            }
            Mutation::CompleteTask {
                claim,
                expected_revision: args.expected_revision()?,
                result_note,
                result_refs: exact_refs(args.take("result_refs"), None)?,
            }
        }
        _ => unreachable!("only claim settlement operations use this parser"),
    };
    Ok(mutation)
}

fn finish_goal(mut args: Arguments) -> Result<Mutation, DomainError> {
    let goal_id = args.take("goal_id");
    if !id_of_kind(&goal_id, Kind::Goal) {
        return Err(invalid("expected a Goal ID"));
    }
    let completion_note = args.required_string("completion_note")?;
    if completion_note.trim().is_empty() || !item_body_fits(&completion_note) {
        return Err(invalid(
            "completion note must be nonblank and within the authored body limit",
        ));
    }
    Ok(Mutation::FinishGoal {
        goal_id: goal_id.as_str().expect("validated Goal ID").into(),
        expected_revision: args.expected_revision()?,
        expected_guidance_revision: positive_revision(&args.take("expected_guidance_revision"))?,
        completion_note,
        result_refs: exact_refs(args.take("result_refs"), None)?,
    })
}

pub(crate) fn parse_legacy_mutation(
    operation: &str,
    request_id: &str,
    stored_arguments: Value,
) -> Result<Mutation, DomainError> {
    let operation = Operation::from_name(operation).ok_or_else(|| invalid("unknown operation"))?;
    // Persisted arguments include normalized defaults and an outer object. The
    // original call's byte budget does not apply to this representation.
    let mut remaining = usize::MAX;
    if !charge_value(&stored_arguments, 0, usize::MAX, &mut remaining) {
        return Err(invalid("expected plain arguments"));
    }
    let Value::Object(mut values) = stored_arguments else {
        return Err(invalid("expected an object of named arguments"));
    };
    if values
        .insert("request_id".into(), json!(request_id))
        .is_some()
    {
        return Err(invalid("unexpected request ID in stored arguments"));
    }
    // Parsing restores current set order, including V3's raw-byte-sorted strings.
    let Call::Mutate { mutation, .. } = parse(operation, values)? else {
        return Err(invalid("receipt must refer to a mutation"));
    };
    Ok(mutation)
}

fn invalid(message: &'static str) -> DomainError {
    DomainError::validation(message)
}

struct Arguments(Map<String, Value>);

impl Arguments {
    fn optional_flag(&mut self, key: &str) -> Result<bool, DomainError> {
        match self.0.remove(key) {
            None => Ok(false),
            Some(Value::Bool(flag)) => Ok(flag),
            _ => Err(invalid("read projection flags must be boolean")),
        }
    }

    fn take(&mut self, key: &str) -> Value {
        self.0.remove(key).unwrap_or(Value::Null)
    }

    fn required_string(&mut self, key: &str) -> Result<String, DomainError> {
        match self.take(key) {
            Value::String(string) if !string.is_empty() => Ok(string),
            _ => Err(invalid("expected a nonempty string")),
        }
    }

    fn item_id(&mut self) -> Result<String, DomainError> {
        let id = self.required_string("item_id")?;
        if !is_item_id(&id) {
            return Err(invalid("invalid item ID"));
        }
        Ok(id)
    }

    fn task_id(&mut self) -> Result<String, DomainError> {
        let id = self.take("task_id");
        if !id_of_kind(&id, Kind::Task) {
            return Err(invalid("expected a Task ID"));
        }
        Ok(id.as_str().expect("validated Task ID").into())
    }

    fn script_alias(&mut self) -> Result<String, DomainError> {
        let alias = self.required_string("alias")?;
        if !scripts::valid_alias(&alias) {
            return Err(invalid("invalid script alias"));
        }
        Ok(alias)
    }

    fn revision(&mut self) -> Result<Option<i64>, DomainError> {
        match self.take("revision") {
            Value::Null => Ok(None),
            value => positive_revision(&value).map(Some),
        }
    }

    fn expected_revision(&mut self) -> Result<i64, DomainError> {
        positive_revision(&self.take("expected_revision"))
    }

    fn integer_or_default(&mut self, key: &str, default: i64) -> Result<i64, DomainError> {
        match self.0.remove(key) {
            None => Ok(default),
            Some(value) => value.as_i64().ok_or_else(|| invalid("expected an integer")),
        }
    }

    fn lease_seconds(&mut self) -> Result<i64, DomainError> {
        let lease_seconds = self.integer_or_default("lease_seconds", 600)?;
        if !(60..=3600).contains(&lease_seconds) {
            return Err(invalid("lease_seconds must be from 60 to 3600"));
        }
        Ok(lease_seconds)
    }

    fn positive_integer(&mut self, key: &str, default: i64) -> Result<i64, DomainError> {
        let integer = self.integer_or_default(key, default)?;
        if integer <= 0 {
            return Err(invalid("text slice limits and start_line must be positive"));
        }
        Ok(integer)
    }

    fn page_limit(&mut self) -> Result<usize, DomainError> {
        let limit = self.integer_or_default("limit", 50)?;
        if !(1..=200).contains(&limit) {
            return Err(invalid("page limit must be from 1 to 200"));
        }
        Ok(limit as usize)
    }

    fn cursor(&mut self) -> Result<Option<String>, DomainError> {
        match self.take("cursor") {
            Value::Null => Ok(None),
            Value::String(cursor) if !cursor.is_empty() => Ok(Some(cursor)),
            _ => Err(invalid("invalid list cursor")),
        }
    }
}

fn create(mut args: Arguments) -> Result<Mutation, DomainError> {
    let kind = Kind::from_name(&args.required_string("kind")?)
        .ok_or_else(|| invalid("unknown item kind"))?;
    let state = match args.take("state") {
        Value::Null => kind.initial_state().into(),
        Value::String(state) if kind.valid_initial_state(&state) => state,
        _ => return Err(invalid("invalid initial state for item kind")),
    };
    let work_key = args.take("work_key");
    if (kind.is_work() && !bounded_string(&work_key, 1, 512))
        || (!kind.is_work() && !work_key.is_null())
    {
        return Err(invalid("invalid work key for item kind"));
    }
    let mut intent = json!({
        "kind": kind.name(), "state": state,
        "title": authored_title(args.take("title"))?,
        "body": authored_body(args.take("body"))?,
        "fields": authored_fields(kind, args.take("fields"))?,
        "tags": tags(args.take("tags"))?,
        "related_to": related_to(args.take("related_to"))?,
    });
    let summary = summary(args.take("summary"))?;
    if !summary.is_null() {
        intent["summary"] = summary;
    }
    if kind.is_work() {
        intent["work_key"] = work_key;
    }
    Ok(Mutation::CreateItem { kind, intent })
}

fn lookup_work(mut args: Arguments) -> Result<Call, DomainError> {
    let kind = Kind::from_name(&args.required_string("kind")?)
        .filter(|kind| kind.is_work())
        .ok_or_else(|| invalid("expected Goal or Task kind"))?;
    let work_key = args.required_string("work_key")?;
    if work_key.chars().count() > 512 {
        return Err(invalid("invalid work key"));
    }
    let goal_id = match args.take("goal_id") {
        Value::Null if kind == Kind::Goal => None,
        goal_id if kind == Kind::Task && id_of_kind(&goal_id, Kind::Goal) => {
            Some(goal_id.as_str().expect("validated Goal ID").into())
        }
        _ => return Err(invalid("lookup requires a Goal ID only for Task keys")),
    };
    Ok(Call::LookupWork {
        kind,
        work_key,
        goal_id,
    })
}

fn revise(mut args: Arguments) -> Result<Mutation, DomainError> {
    let id = args.item_id()?;
    let kind = Kind::from_id(&id).ok_or_else(|| invalid("unknown item ID prefix"))?;
    let Value::Object(mut changes) = args.take("changes") else {
        return Err(invalid("changes must be an object"));
    };
    for (key, value) in &mut changes {
        *value = match key.as_str() {
            "tags" if value.is_array() => tags(value.take())?,
            "related_to" if value.is_array() => related_to(value.take())?,
            "title" if kind != Kind::Observation => authored_title(value.take())?,
            "body" if kind != Kind::Observation => authored_body(value.take())?,
            "summary" if kind != Kind::Observation => summary(value.take())?,
            "fields" if kind != Kind::Observation => authored_fields(kind, value.take())?,
            _ => return Err(invalid("unexpected or immutable edit field")),
        };
    }
    Ok(Mutation::ReviseItem {
        id,
        expected_revision: args.expected_revision()?,
        changes,
    })
}

fn set_state(mut args: Arguments) -> Result<Mutation, DomainError> {
    let id = args.item_id()?;
    let kind = Kind::from_id(&id).ok_or_else(|| invalid("unknown item ID prefix"))?;
    let state = args.required_string("state")?;
    if !kind.valid_state(&state) {
        return Err(invalid("invalid state for item kind"));
    }
    let Value::String(note) = args.0.remove("note").unwrap_or_else(|| json!("")) else {
        return Err(invalid("state change note must be a string"));
    };
    let Value::Bool(revoke_claim) = args.0.remove("revoke_claim").unwrap_or(json!(false)) else {
        return Err(invalid("revoke_claim must be a boolean"));
    };
    let Value::Bool(reconcile) = args.0.remove("reconcile").unwrap_or(json!(false)) else {
        return Err(invalid("reconcile must be a boolean"));
    };
    if (revoke_claim
        && (kind != Kind::Task || !matches!(state.as_str(), "ready" | "blocked" | "cancelled")))
        || (reconcile
            && (revoke_claim
                || !matches!(kind, Kind::Goal | Kind::Task)
                || note.trim().is_empty()
                || note.len() > 4096))
    {
        return Err(invalid("invalid state change options"));
    }
    let replacement_ref = args.take("replacement_ref");
    if !replacement_ref.is_null() {
        if kind != Kind::Assessment || state != "superseded" {
            return Err(invalid(
                "replacement_ref is only available when superseding an Assessment",
            ));
        }
        exact_ref(&replacement_ref, Some(Kind::Assessment))?;
    }
    Ok(Mutation::SetState {
        id,
        expected_revision: args.expected_revision()?,
        state,
        note,
        replacement_ref,
        revoke_claim,
        reconcile,
    })
}

fn authored_title(value: Value) -> Result<Value, DomainError> {
    bounded_string(&value, 1, 512)
        .then_some(value)
        .ok_or_else(|| invalid("invalid title"))
}

fn authored_body(value: Value) -> Result<Value, DomainError> {
    value
        .as_str()
        .is_some_and(|text| !text.is_empty() && item_body_fits(text))
        .then_some(value)
        .ok_or_else(|| invalid("invalid item body"))
}

pub(crate) fn item_body_fits(body: &str) -> bool {
    body.len() <= MAX_AUTHORED_BODY_BYTES
}

fn summary(value: Value) -> Result<Value, DomainError> {
    (value.is_null() || bounded_string(&value, 0, 2048))
        .then_some(value)
        .ok_or_else(|| invalid("invalid summary"))
}

fn bounded_string(value: &Value, min: usize, max: usize) -> bool {
    value
        .as_str()
        .is_some_and(|text| (min..=max).contains(&text.chars().count()))
}

fn tags(value: Value) -> Result<Value, DomainError> {
    optional_set(value, 32, |tag| bounded_string(tag, 1, 64))
}

fn related_to(value: Value) -> Result<Value, DomainError> {
    optional_set(value, 200, |id| id.as_str().is_some_and(is_item_id))
}

fn optional_set(
    value: Value,
    limit: usize,
    valid: impl Fn(&Value) -> bool,
) -> Result<Value, DomainError> {
    if value.is_null() {
        return Ok(json!([]));
    }
    canonical_set(value, limit, valid)
}

fn canonical_set(
    value: Value,
    limit: usize,
    valid: impl Fn(&Value) -> bool,
) -> Result<Value, DomainError> {
    let Value::Array(mut items) = value else {
        return Err(invalid("expected a list"));
    };
    if !items.iter().all(valid) {
        return Err(invalid("invalid set member"));
    }
    items.iter_mut().for_each(Value::sort_all_objects);
    items.sort_by_cached_key(Value::to_string);
    items.dedup();
    if items.len() > limit {
        return Err(invalid("too many distinct set members"));
    }
    Ok(Value::Array(items))
}

fn authored_fields(kind: Kind, value: Value) -> Result<Value, DomainError> {
    let Value::Object(mut fields) = value else {
        return Err(invalid("item fields must be an object"));
    };
    let (required, optional): (&[&str], &[&str]) = match kind {
        Kind::Source => (&["scope", "capability_hints"], &[]),
        Kind::Observation => {
            observation_fields(&mut fields)?;
            return Ok(Value::Object(fields));
        }
        Kind::Concern => (&["source_ids", "scope"], &[]),
        Kind::Assessment => (&["basis"], &["as_of"]),
        Kind::Goal => (&["concern_refs", "basis"], &[]),
        Kind::Task => (
            &[
                "goal_id",
                "dependencies",
                "basis",
                "required_capabilities",
                "priority",
            ],
            &["not_before"],
        ),
    };
    if required.iter().any(|key| !fields.contains_key(*key))
        || fields
            .keys()
            .any(|key| !(required.contains(&key.as_str()) || optional.contains(&key.as_str())))
    {
        return Err(invalid("missing or unexpected authored field"));
    }

    for (key, value) in &mut fields {
        let valid = match key.as_str() {
            "scope" => value.is_object(),
            "goal_id" => id_of_kind(value, Kind::Goal),
            "priority" => value.as_i64().is_some_and(|n| (-1000..=1000).contains(&n)),
            "not_before" if value.is_null() => true,
            "as_of" | "not_before" => value.as_str().is_some_and(is_utc_timestamp),
            "capability_hints" | "required_capabilities" => {
                *value = canonical_set(value.take(), 64, |entry| bounded_string(entry, 1, 256))?;
                true
            }
            "source_ids" | "dependencies" => {
                let target = if key == "source_ids" {
                    Kind::Source
                } else {
                    Kind::Task
                };
                *value = canonical_set(value.take(), 200, |entry| id_of_kind(entry, target))?;
                true
            }
            "basis" | "concern_refs" => {
                let target = (key == "concern_refs").then_some(Kind::Concern);
                *value = exact_refs(value.take(), target)?;
                true
            }
            _ => false,
        };
        if !valid {
            return Err(invalid("invalid authored field value"));
        }
    }
    // Null and omission both mean there is no scheduling constraint.
    if fields.get("not_before") == Some(&Value::Null) {
        fields.remove("not_before");
    }
    Ok(Value::Object(fields))
}

fn id_of_kind(value: &Value, kind: Kind) -> bool {
    value
        .as_str()
        .is_some_and(|id| is_item_id(id) && Kind::from_id(id) == Some(kind))
}

fn exact_ref(value: &Value, kind: Option<Kind>) -> Result<(), DomainError> {
    if value.as_object().is_some_and(|reference| {
        reference.len() == 3
            && nonempty_string(&value["vault_id"])
            && value["id"].as_str().is_some_and(|id| {
                is_item_id(id) && kind.is_none_or(|kind| Kind::from_id(id) == Some(kind))
            })
            && positive_revision(&value["revision"]).is_ok()
    }) {
        Ok(())
    } else {
        Err(invalid("invalid exact item reference"))
    }
}

fn exact_refs(value: Value, kind: Option<Kind>) -> Result<Value, DomainError> {
    canonical_set(value, 200, |entry| exact_ref(entry, kind).is_ok())
}

fn positive_revision(value: &Value) -> Result<i64, DomainError> {
    value
        .as_i64()
        .filter(|revision| *revision > 0)
        .ok_or_else(|| invalid("revision must be a positive integer"))
}

fn filters(value: Value) -> Result<Map<String, Value>, DomainError> {
    let mut filters = match value {
        Value::Null => return Ok(Map::new()),
        Value::Object(filters) => filters,
        _ => return Err(invalid("filters must be an object")),
    };
    let kind = match filters.get("kind") {
        None => None,
        Some(value) => Some(
            value
                .as_str()
                .and_then(Kind::from_name)
                .ok_or_else(|| invalid("invalid kind filter"))?,
        ),
    };
    for (key, value) in &mut filters {
        let valid = match key.as_str() {
            "kind" => true,
            "state" => value.as_str().is_some_and(|state| {
                kind.map_or_else(
                    || Kind::ALL.iter().any(|kind| kind.valid_state(state)),
                    |kind| kind.valid_state(state),
                )
            }),
            "goal_id" => id_of_kind(value, Kind::Goal),
            "source_id" => id_of_kind(value, Kind::Source),
            "related_to" => value.as_str().is_some_and(is_item_id),
            "work_key" => bounded_string(value, 1, 512),
            "service" | "namespace" | "object_type" | "external_id" | "provider_version"
            | "selector" => nonempty_string(value),
            "tags_all" if value.is_array() => {
                *value = tags(value.take())?;
                true
            }
            _ => false,
        };
        if !valid {
            return Err(invalid("unknown or invalid item filter"));
        }
    }
    if filters
        .get("tags_all")
        .is_some_and(|tags| tags.as_array().is_some_and(Vec::is_empty))
    {
        filters.remove("tags_all");
    }
    Ok(filters)
}

fn observation_fields(fields: &mut Map<String, Value>) -> Result<(), DomainError> {
    if fields.keys().any(|key| {
        !matches!(
            key.as_str(),
            "origin" | "source_ref" | "observed_at" | "capture_key"
        )
    }) {
        return Err(invalid("unexpected Observation field"));
    }
    if fields.contains_key("origin") && fields.contains_key("capture_key") {
        return Err(invalid("origin and capture_key are mutually exclusive"));
    }
    if let Some(origin) = fields.get_mut("origin") {
        let Some(origin) = origin.as_object_mut() else {
            return Err(invalid("origin must be an external object reference"));
        };
        let required = ["service", "namespace", "object_type", "external_id"];
        if required.iter().any(|key| !origin.contains_key(*key))
            || origin.iter().any(|(key, value)| {
                !(required.contains(&key.as_str())
                    || matches!(key.as_str(), "provider_version" | "selector"))
                    || !nonempty_string(value)
            })
        {
            return Err(invalid("invalid external object reference"));
        }
        origin.entry("selector").or_insert_with(|| json!("whole"));
    }
    if let Some(source_ref) = fields.get("source_ref") {
        exact_ref(source_ref, Some(Kind::Source))?;
    }
    if fields
        .get("capture_key")
        .is_some_and(|key| !nonempty_string(key))
    {
        return Err(invalid("capture_key must be a nonempty string"));
    }
    if fields
        .get("observed_at")
        .is_some_and(|value| !value.as_str().is_some_and(is_utc_timestamp))
    {
        return Err(invalid("observed_at must be an RFC 3339 UTC timestamp"));
    }
    Ok(())
}

fn nonempty_string(value: &Value) -> bool {
    value.as_str().is_some_and(|text| !text.is_empty())
}

pub(crate) fn is_item_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() > 4
        && bytes[..3].iter().all(u8::is_ascii_lowercase)
        && bytes[3] == b'_'
        && bytes[4..]
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

pub(crate) fn is_utc_timestamp(value: &str) -> bool {
    let Some(timestamp) = value
        .strip_suffix(['Z', 'z'])
        .or_else(|| value.strip_suffix("+00:00"))
    else {
        return false;
    };
    let [
        y1,
        y2,
        y3,
        y4,
        b'-',
        m1,
        m2,
        b'-',
        d1,
        d2,
        b'T' | b't',
        h1,
        h2,
        b':',
        min1,
        min2,
        b':',
        s1,
        s2,
        fraction @ ..,
    ] = timestamp.as_bytes()
    else {
        return false;
    };
    let digits = [y1, y2, y3, y4, m1, m2, d1, d2, h1, h2, min1, min2, s1, s2];
    if !digits.into_iter().all(u8::is_ascii_digit) {
        return false;
    }
    let pair = |first: &u8, second: &u8| (first - b'0') * 10 + (second - b'0');
    let year = u16::from(pair(y1, y2)) * 100 + u16::from(pair(y3, y4));
    let days = match pair(m1, m2) {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&pair(d1, d2))
        && pair(h1, h2) < 24
        && pair(min1, min2) < 60
        && pair(s1, s2) <= 60
        && (fraction.is_empty()
            || (fraction.len() > 1
                && fraction[0] == b'.'
                && fraction[1..].iter().all(u8::is_ascii_digit)))
}

fn changes(mut args: Arguments) -> Result<Call, DomainError> {
    let subscription = args.required_string("subscription")?;
    let cursor = match args.take("cursor") {
        Value::Null => None,
        Value::String(cursor) if !cursor.is_empty() => Some(cursor),
        _ => return Err(invalid("invalid changes cursor")),
    };
    if cursor.is_some() && args.0.contains_key("after_seq") {
        return Err(invalid(
            "changes cursor and after_seq are mutually exclusive",
        ));
    }
    let limit = args.integer_or_default("limit", 50)?;
    let after_seq = args.integer_or_default("after_seq", 0)?;
    if after_seq < 0 || !(1..=200).contains(&limit) {
        return Err(invalid(
            "changes requires a nonnegative after_seq and a limit from 1 to 200",
        ));
    }
    Ok(Call::Changes {
        subscription,
        filters: change_filters(args.take("filters"))?,
        after_seq,
        cursor,
        limit,
    })
}

fn change_filters(value: Value) -> Result<Map<String, Value>, DomainError> {
    if !value.is_object() {
        return Err(invalid("filters must be an object"));
    }
    filters(value)
}

fn checkpoint_definition(args: &mut Arguments) -> Result<CheckpointDefinition, DomainError> {
    let definition = CheckpointDefinition {
        consumer: args.required_string("consumer")?,
        filters: change_filters(args.take("filters"))?,
        processor_version: args.required_string("processor_version")?,
    };
    if definition.consumer.trim().is_empty() || definition.processor_version.trim().is_empty() {
        return Err(invalid("consumer and processor_version must be nonblank"));
    }
    Ok(definition)
}

fn put_checkpoint(mut args: Arguments) -> Result<Mutation, DomainError> {
    let definition = checkpoint_definition(&mut args)?;
    let expected_version = args
        .take("expected_version")
        .as_i64()
        .filter(|version| *version >= 0)
        .ok_or_else(|| invalid("expected_version must be a nonnegative integer"))?;
    let reset_reason = match args.take("reset_reason") {
        Value::Null => None,
        Value::String(reason) if !reason.trim().is_empty() => Some(reason),
        _ => return Err(invalid("reset_reason must be nonblank when supplied")),
    };
    Ok(Mutation::PutCheckpoint {
        definition,
        expected_version,
        cursor: args.required_string("cursor")?,
        reset_reason,
    })
}
