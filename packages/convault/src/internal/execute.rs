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
    const STUB: &'static str = include_str!("execute/ctx.pyi");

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
