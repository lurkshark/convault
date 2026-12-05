use std::{
    future::pending,
    path::Path,
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use monty_types::{CallArgs, ExcType};
use serde_json::{Map, Value, json};

use crate::{
    ExecutionFailure, ExecutionFailureStatus, ExecutionOptions, ExecutionReport, FixtureErrorKind,
    MutationReceipt, VaultError, VaultErrorKind, VaultGrant,
    internal::{self, Callback, GuestArgs, GuestModule, GuestProgram},
    limits::{CallBudget, ExecutionError, operation_reply},
    store::{DomainError, Mutation, MutationResult, Store},
};

#[path = "execute/arguments.rs"]
mod arguments;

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
    if options.actor.trim().is_empty() {
        report.outcome = Err(failure("VALIDATION_ERROR", "actor must not be blank"));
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
        let (status, code) = if let Some(id) = stopped.unresolved_request_id {
            report.unresolved_request_ids.push(id);
            (ExecutionFailureStatus::Unknown, "UNKNOWN")
        } else {
            (ExecutionFailureStatus::NotCommitted, "NOT_COMMITTED")
        };
        report.outcome = Err(ExecutionFailure {
            status,
            code: code.into(),
            message: stopped.message,
        });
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
    message: String,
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

def create_item(*, kind: str, title: str, body: str, fields: dict[str, Any], request_id: str, tags: list[str] | None = None, summary: str | None = None, state: str | None = None, work_key: str | None = None, related_to: list[str] | None = None) -> dict[str, Any]: ...
def set_state(item_id: str, state: str, *, expected_revision: int, request_id: str, note: str = "", replacement_ref: dict[str, Any] | None = None, revoke_claim: bool = False, reconcile: bool = False) -> dict[str, Any]: ...
def get_item(item_id: str, *, revision: int | None = None) -> dict[str, Any]: ...
def get_receipt(request_id: str) -> dict[str, Any]: ...
def changes(subscription: str, *, filters: dict[str, Any], cursor: str | None = None, after_seq: int = 0, limit: int = 50) -> dict[str, Any]: ...
"#;

    const FUNCTIONS: &'static [(&'static str, &'static str)] = &[
        ("create_item", "vault.create_item"),
        ("set_state", "vault.set_state"),
        ("get_item", "vault.get_item"),
        ("get_receipt", "vault.get_receipt"),
        ("changes", "vault.changes"),
    ];

    async fn call(&mut self, name: &str, args: &CallArgs) -> Result<Callback, ExecutionError> {
        let Some(operation) = Operation::from_name(name) else {
            return Ok(Callback::Unknown);
        };
        let reply = if self.options.grants.contains(&operation.grant()) {
            match arguments::parse(operation, args).await {
                Ok(call) => self.dispatch(call)?,
                Err(error) => error.envelope(),
            }
        } else {
            denied().envelope()
        };
        Ok(Callback::Reply(
            operation_reply(Ok(reply), ExcType::ValueError).await?,
        ))
    }
}

impl Dispatch<'_> {
    fn dispatch(&mut self, call: Call) -> Result<Value, ExecutionError> {
        let actor = self.options.actor;
        let read = match call {
            Call::Mutate {
                request_id,
                mutation,
            } => {
                return match self
                    .store
                    .mutate(actor, &request_id, mutation, self.options.fault)
                {
                    Ok(MutationResult::Success(stored)) => {
                        let reply = stored.envelope();
                        self.receipts.push(stored.receipt);
                        Ok(reply)
                    }
                    Ok(MutationResult::Rejected(error)) => Ok(error.envelope()),
                    Ok(MutationResult::NotCommitted(message)) => self.stop(message, None),
                    Ok(MutationResult::Unknown(message)) => self.stop(message, Some(request_id)),
                    Err(error) => store_error(error),
                };
            }
            Call::GetItem { id, revision } => self.store.get_item(&id, revision),
            Call::GetReceipt { request_id } => match self.store.get_receipt(actor, &request_id) {
                Ok(Some(stored)) => {
                    let grant = Operation::mutation_grant(&stored.receipt.operation);
                    if !grant.is_some_and(|grant| self.options.grants.contains(&grant)) {
                        return Ok(denied().envelope());
                    }
                    Ok(Some(stored.as_value()))
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            },
            Call::Changes {
                subscription,
                limit,
            } => self.store.first_changes(&subscription, limit).map(Some),
        };
        match read {
            Ok(Some(value)) => Ok(json!({"ok": true, "value": value, "receipt": null})),
            Ok(None) => {
                Ok(DomainError::new("NOT_FOUND", "requested record was not found").envelope())
            }
            Err(error) => store_error(error),
        }
    }

    fn stop(
        &mut self,
        message: String,
        unresolved_request_id: Option<String>,
    ) -> Result<Value, ExecutionError> {
        self.stopped = Some(StoppedMutation {
            message,
            unresolved_request_id,
        });
        Err("execution stopped at a mutation boundary".into())
    }
}

fn denied() -> DomainError {
    DomainError::new(
        "CAPABILITY_DENIED",
        "operation requires a grant from the host",
    )
}

fn store_error(error: VaultError) -> Result<Value, ExecutionError> {
    if error.kind() == VaultErrorKind::Busy {
        Ok(DomainError::new("BUSY", "vault lock exceeded its wait budget").envelope())
    } else {
        Err(error.into())
    }
}

#[derive(Clone, Copy)]
enum Operation {
    CreateItem,
    SetState,
    GetItem,
    GetReceipt,
    Changes,
}

impl Operation {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "vault.create_item" => Self::CreateItem,
            "vault.set_state" => Self::SetState,
            "vault.get_item" => Self::GetItem,
            "vault.get_receipt" => Self::GetReceipt,
            "vault.changes" => Self::Changes,
            _ => return None,
        })
    }

    fn grant(self) -> VaultGrant {
        match self {
            Self::CreateItem | Self::SetState => VaultGrant::Work,
            Self::GetItem | Self::GetReceipt | Self::Changes => VaultGrant::Read,
        }
    }

    fn mutation_grant(name: &str) -> Option<VaultGrant> {
        match name {
            "create_item" => Some(Self::CreateItem.grant()),
            "set_state" => Some(Self::SetState.grant()),
            _ => None,
        }
    }
}

enum Call {
    Mutate {
        request_id: String,
        mutation: Mutation,
    },
    GetItem {
        id: String,
        revision: Option<i64>,
    },
    GetReceipt {
        request_id: String,
    },
    Changes {
        subscription: String,
        limit: i64,
    },
}
