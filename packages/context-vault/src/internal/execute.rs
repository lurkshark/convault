use std::{
    future::pending,
    path::Path,
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use monty_types::{CallArgs, ExcType};
use serde_json::Value;

use crate::{
    ExecutionFailure, ExecutionFailureStatus, ExecutionOptions, ExecutionReport, FixtureErrorKind,
    MutationReceipt,
    dispatch::{self, Operation, arguments},
    internal::{self, Callback, GuestArgs, GuestModule, GuestProgram},
    limits::{ExecutionError, operation_reply},
    store::Store,
};

pub(super) async fn run(
    store: &mut Store,
    worker: &Path,
    source: &str,
    args: &Value,
    options: ExecutionOptions<'_>,
) -> ExecutionReport {
    let mut report = ExecutionReport {
        execution_id: execution_id(),
        prints: String::new(),
        receipts: Vec::new(),
        unresolved_request_ids: Vec::new(),
        outcome: Ok(Value::Null),
    };
    if let Err(error) = dispatch::validate_actor(options.actor) {
        report.outcome = Err(error);
        return report;
    }

    let mut dispatch = Dispatch {
        store,
        options,
        receipts: &mut report.receipts,
        stopped: None,
    };
    let result = internal::run_session(
        worker,
        GuestProgram {
            source,
            args: GuestArgs::Json(args),
            type_check: true,
        },
        options.limits,
        &mut dispatch,
        Some(&mut report.prints),
        (None, pending()),
    )
    .await;

    // The session can reach its deadline during cleanup. Preserve the dispatch outcome.
    if let Some(stopped) = dispatch.stopped {
        report
            .unresolved_request_ids
            .extend(stopped.unresolved_request_id);
        report.outcome = Err(stopped.failure);
        return report;
    }

    report.outcome = result.map_err(|error| {
        let code = match error.kind() {
            FixtureErrorKind::Typing => "TYPING_ERROR",
            FixtureErrorKind::Worker => "WORKER_ERROR",
            FixtureErrorKind::Limit(_) => "BUDGET_EXCEEDED",
            _ => "EXECUTION_ERROR",
        };
        // The worker's diagnostic can contain guest-computed strings.
        let message = error.to_string();
        failure(code, &message[..message.floor_char_boundary(4096)])
    });
    report
}

fn execution_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("exec-{}-{timestamp}-{sequence}", process::id())
}

fn failure(code: &str, message: &str) -> ExecutionFailure {
    ExecutionFailure {
        status: ExecutionFailureStatus::Failed,
        code: code.into(),
        message: message.into(),
    }
}

struct StoppedMutation {
    failure: ExecutionFailure,
    unresolved_request_id: Option<String>,
}

struct Dispatch<'a> {
    store: &'a mut Store,
    options: ExecutionOptions<'a>,
    receipts: &'a mut Vec<MutationReceipt>,
    stopped: Option<StoppedMutation>,
}

impl GuestModule for Dispatch<'_> {
    const STUB: &'static str = r#"
from typing import Any

def apply_batch(operations: list[dict[str, Any]], *, request_id: str) -> dict[str, Any]: ...
def create_item(*, kind: str, title: str, body: str, fields: dict[str, Any], request_id: str, tags: list[str] | None = None, summary: str | None = None, state: str | None = None, work_key: str | None = None, related_to: list[str] | None = None) -> dict[str, Any]: ...
def set_state(item_id: str, state: str, *, expected_revision: int, request_id: str, note: str = "", replacement_ref: dict[str, Any] | None = None, revoke_claim: bool = False, reconcile: bool = False) -> dict[str, Any]: ...
def get_item(item_id: str, *, revision: int | None = None) -> dict[str, Any]: ...
def get_context(item_id: str, *, max_bytes: int = 65536, summary: bool = False) -> dict[str, Any]: ...
def lookup_work(kind: str, work_key: str, *, goal_id: str | None = None) -> dict[str, Any]: ...
def revise_item(item_id: str, *, expected_revision: int, changes: dict[str, Any], request_id: str) -> dict[str, Any]: ...
def list_items(*, filters: dict[str, Any] | None = None, limit: int = 50, cursor: str | None = None, with_check_time: bool = False) -> dict[str, Any]: ...
def list_links(item_id: str, *, direction: str = "both", limit: int = 50, cursor: str | None = None) -> dict[str, Any]: ...
def read_guidance(*, revision: int | None = None, with_check_time: bool = False) -> dict[str, Any]: ...
def save_script(alias: str, *, expected_revision: int, description: str, code: str, max_capabilities: list[str], request_id: str, args_schema: dict[str, Any] | None = None) -> dict[str, Any]: ...
def read_script(alias: str, *, revision: int | None = None) -> dict[str, Any]: ...
def list_scripts(*, limit: int = 50, cursor: str | None = None) -> dict[str, Any]: ...
def read_text(path: str | dict[str, Any], *, start_line: int = 1, max_lines: int = 200, max_bytes: int = 32768, cursor: str | None = None) -> dict[str, Any]: ...
def list_paths(pattern: str = "/*", *, limit: int = 50, cursor: str | None = None) -> dict[str, Any]: ...
def search_text(query: str, *, filters: dict[str, Any] | None = None, limit: int = 50, cursor: str | None = None) -> dict[str, Any]: ...
def revise_guidance(*, expected_revision: int, body: str, request_id: str) -> dict[str, Any]: ...
def peek_next_task(*, capabilities: list[str], goal_id: str | None = None, summary: bool = False) -> dict[str, Any]: ...
def claim_next_task(*, capabilities: list[str], request_id: str, goal_id: str | None = None, lease_seconds: int = 600, task_ref: dict[str, Any] | None = None) -> dict[str, Any]: ...
def get_claim_status(task_id: str, attempt_id: str) -> dict[str, Any]: ...
def renew_claim(task_id: str, *, attempt_id: str, token: str, request_id: str, lease_seconds: int = 600) -> dict[str, Any]: ...
def release_claim(task_id: str, *, attempt_id: str, token: str, disposition: str, note: str, request_id: str) -> dict[str, Any]: ...
def complete_task(task_id: str, *, attempt_id: str, token: str, expected_revision: int, result_note: str, result_refs: list[dict[str, Any]], request_id: str) -> dict[str, Any]: ...
def finish_goal(goal_id: str, *, expected_revision: int, expected_guidance_revision: int, completion_note: str, result_refs: list[dict[str, Any]], request_id: str) -> dict[str, Any]: ...
def report_attempt_evidence(task_id: str, *, attempt_id: str, evidence_refs: list[dict[str, Any]], note: str, request_id: str) -> dict[str, Any]: ...
def get_source_progress(source_id: str, *, stream: str, purpose: str, parameters: dict[str, Any], include_scans: bool = False) -> dict[str, Any]: ...
def record_scan(report: dict[str, Any], *, request_id: str) -> dict[str, Any]: ...
def record_review(review: dict[str, Any], *, request_id: str) -> dict[str, Any]: ...
def list_reviews(*, concern_id: str | None = None, input_id: str | None = None, due_before: str | None = None, limit: int = 50, cursor: str | None = None, with_check_time: bool = False) -> dict[str, Any]: ...
def get_receipt(request_id: str) -> dict[str, Any]: ...
def changes(subscription: str, *, filters: dict[str, Any], cursor: str | None = None, after_seq: int = 0, limit: int = 50) -> dict[str, Any]: ...
def get_checkpoint(consumer: str, *, filters: dict[str, Any], processor_version: str) -> dict[str, Any]: ...
def put_checkpoint(consumer: str, *, expected_version: int, filters: dict[str, Any], processor_version: str, cursor: str, request_id: str, reset_reason: str | None = None) -> dict[str, Any]: ...
"#;

    const FUNCTIONS: &'static [(&'static str, &'static str)] = &[
        ("apply_batch", "vault.apply_batch"),
        ("create_item", "vault.create_item"),
        ("set_state", "vault.set_state"),
        ("get_item", "vault.get_item"),
        ("get_context", "vault.get_context"),
        ("lookup_work", "vault.lookup_work"),
        ("revise_item", "vault.revise_item"),
        ("list_items", "vault.list_items"),
        ("list_links", "vault.list_links"),
        ("read_guidance", "vault.read_guidance"),
        ("save_script", "vault.save_script"),
        ("read_script", "vault.read_script"),
        ("list_scripts", "vault.list_scripts"),
        ("read_text", "vault.read_text"),
        ("list_paths", "vault.list_paths"),
        ("search_text", "vault.search_text"),
        ("revise_guidance", "vault.revise_guidance"),
        ("peek_next_task", "vault.peek_next_task"),
        ("claim_next_task", "vault.claim_next_task"),
        ("get_claim_status", "vault.get_claim_status"),
        ("renew_claim", "vault.renew_claim"),
        ("release_claim", "vault.release_claim"),
        ("complete_task", "vault.complete_task"),
        ("finish_goal", "vault.finish_goal"),
        ("report_attempt_evidence", "vault.report_attempt_evidence"),
        ("get_source_progress", "vault.get_source_progress"),
        ("record_scan", "vault.record_scan"),
        ("record_review", "vault.record_review"),
        ("list_reviews", "vault.list_reviews"),
        ("get_receipt", "vault.get_receipt"),
        ("changes", "vault.changes"),
        ("get_checkpoint", "vault.get_checkpoint"),
        ("put_checkpoint", "vault.put_checkpoint"),
    ];

    async fn call(&mut self, name: &str, args: &CallArgs) -> Result<Callback, ExecutionError> {
        let Some(operation) = name.strip_prefix("vault.").and_then(Operation::from_name) else {
            return Ok(Callback::Unknown);
        };
        let reply = match arguments::decode(operation, args).await {
            Err(error) => error.envelope(),
            Ok(arguments) => {
                let request_id = arguments
                    .get("request_id")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                match dispatch::call(
                    self.store,
                    operation,
                    arguments,
                    self.options.actor,
                    self.options.grants,
                    self.options.fault,
                ) {
                    Ok((reply, receipt)) => {
                        self.receipts.extend(receipt);
                        reply
                    }
                    Err(failure) => {
                        let unresolved_request_id = (failure.status
                            == ExecutionFailureStatus::Unknown)
                            .then_some(request_id)
                            .flatten();
                        self.stopped = Some(StoppedMutation {
                            failure,
                            unresolved_request_id,
                        });
                        return Err("execution stopped at a vault operation boundary".into());
                    }
                }
            }
        };
        Ok(Callback::Reply(
            operation_reply(Ok(reply), ExcType::ValueError).await?,
        ))
    }
}
