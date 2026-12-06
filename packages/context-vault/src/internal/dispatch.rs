use serde_json::{Map, Value, json};

use crate::{
    ExecutionFailure, ExecutionFailureStatus, ExecutionFault, MutationReceipt, VaultError,
    VaultErrorKind, VaultGrant,
    store::{
        CheckpointDefinition, DomainError, Kind, Mutation, MutationRequest, MutationResult, Store,
        files::{Directory, ReadTarget, TextSlice},
        scripts,
    },
};

#[path = "execute/arguments.rs"]
pub(super) mod arguments;

pub(super) fn run(
    store: &mut Store,
    operation: &str,
    arguments: &Value,
    actor: &str,
    grants: &[VaultGrant],
) -> Result<Value, ExecutionFailure> {
    validate_actor(actor)?;
    let Some(operation) = Operation::from_name(operation) else {
        return Ok(DomainError::validation("unknown vault operation").envelope());
    };
    let Some(arguments) = arguments.as_object() else {
        return Ok(DomainError::validation("expected an object of named arguments").envelope());
    };
    if matches!(operation, Operation::ApplyBatch) {
        if let Err(error) = arguments::validate_batch_input(arguments) {
            return Ok(error.envelope());
        }
    } else if !arguments::bounded_plain(arguments) {
        return Ok(DomainError::validation("expected bounded plain arguments").envelope());
    }
    call(store, operation, arguments.clone(), actor, grants, None).map(|(value, _)| value)
}

pub(super) fn validate_actor(actor: &str) -> Result<(), ExecutionFailure> {
    if actor.trim().is_empty() {
        return Err(failure(
            ExecutionFailureStatus::Failed,
            "VALIDATION_ERROR",
            "actor must not be blank".into(),
        ));
    }
    Ok(())
}

pub(super) fn call(
    store: &mut Store,
    operation: Operation,
    arguments: Map<String, Value>,
    actor: &str,
    grants: &[VaultGrant],
    fault: Option<ExecutionFault<'_>>,
) -> Result<(Value, Option<MutationReceipt>), ExecutionFailure> {
    let grant = if matches!(operation, Operation::ApplyBatch) {
        None
    } else {
        let grant = operation.grant(&arguments);
        if !grants.contains(&grant) {
            return Ok((denied().envelope(), None));
        }
        Some(grant)
    };
    let call = match arguments::parse(operation, arguments) {
        Ok(call) => call,
        Err(error) => return Ok((error.envelope(), None)),
    };

    let read = match call {
        Call::Mutate {
            request_id,
            mutation,
        } => {
            if let Mutation::SaveScript { definition, .. } = &mutation
                && !definition["max_capabilities"]
                    .as_array()
                    .expect("validated capability list")
                    .iter()
                    .all(|capability| {
                        capability
                            .as_str()
                            .and_then(scripts::grant_named)
                            .is_some_and(|grant| grants.contains(&grant))
                    })
            {
                return Ok((denied().envelope(), None));
            }
            return mutated(store.mutate(
                actor,
                &request_id,
                MutationRequest::Single(mutation, grant.expect("standalone grant")),
                grants,
                fault,
            ));
        }
        Call::ApplyBatch { request_id, batch } => {
            return mutated(store.mutate(
                actor,
                &request_id,
                MutationRequest::Batch(batch),
                grants,
                fault,
            ));
        }
        Call::GetItem { id, revision } => store.get_item(&id, revision),
        Call::GetContext {
            id,
            kind,
            max_bytes,
            summary,
        } => {
            return queried(store.get_context(&id, kind, max_bytes, summary));
        }
        Call::GetSourceProgress {
            scope,
            include_scans,
        } => {
            return queried(store.get_source_progress(&scope, include_scans));
        }
        Call::ListReviews {
            concern_id,
            input_id,
            due_before,
            limit,
            cursor,
            with_check_time,
        } => {
            return queried(store.list_reviews(
                concern_id.as_deref(),
                input_id.as_deref(),
                due_before.as_deref(),
                limit,
                cursor.as_deref(),
                with_check_time,
            ));
        }
        Call::LookupWork {
            kind,
            work_key,
            goal_id,
        } => store.lookup_work(kind, &work_key, goal_id.as_deref()),
        Call::ListItems {
            filters,
            limit,
            cursor,
            with_check_time,
        } => {
            return queried(store.list_items(&filters, limit, cursor.as_deref(), with_check_time));
        }
        Call::ListLinks {
            id,
            direction,
            limit,
            cursor,
        } => {
            return queried(store.list_links(&id, &direction, limit, cursor.as_deref()));
        }
        Call::ReadGuidance {
            revision,
            with_check_time,
        } => {
            return queried(store.read_guidance(revision, with_check_time));
        }
        Call::ReadScript { alias, revision } => store.read_script(&alias, revision),
        Call::ListScripts { limit, cursor } => {
            return queried(store.list_scripts(limit, cursor.as_deref()));
        }
        Call::ReadText { target, slice } => return queried(store.read_text(&target, &slice)),
        Call::ListPaths {
            directory,
            limit,
            cursor,
        } => {
            return queried(store.list_paths(directory, limit, cursor.as_deref()));
        }
        Call::SearchText {
            query,
            kind,
            limit,
            cursor,
        } => {
            return queried(store.search_text(&query, kind, limit, cursor.as_deref()));
        }
        Call::PeekNextTask {
            capabilities,
            goal_id,
            summary,
        } => {
            return queried(
                store
                    .peek_next_task(&capabilities, goal_id.as_deref(), summary)
                    .map(Ok),
            );
        }
        Call::GetClaimStatus {
            task_id,
            attempt_id,
        } => store.get_claim_status(&task_id, &attempt_id, actor),
        Call::GetReceipt { request_id } => match store.get_receipt(actor, &request_id) {
            Ok(Some(stored)) if !stored.authorized(grants) => {
                return Ok((denied().envelope(), None));
            }
            Ok(stored) => Ok(stored.map(|stored| stored.as_value())),
            Err(error) => Err(error),
        },
        Call::Changes {
            subscription,
            filters,
            after_seq,
            cursor,
            limit,
        } => {
            return queried(store.changes(
                &subscription,
                &filters,
                after_seq,
                cursor.as_deref(),
                limit,
            ));
        }
        Call::GetCheckpoint { definition } => return queried(store.get_checkpoint(&definition)),
    };
    queried(read.map(|value| value.ok_or_else(DomainError::not_found)))
}

fn mutated(
    result: Result<MutationResult, VaultError>,
) -> Result<(Value, Option<MutationReceipt>), ExecutionFailure> {
    match result {
        Ok(MutationResult::Success(stored)) => Ok((stored.envelope(), Some(stored.receipt))),
        Ok(MutationResult::Rejected(error)) => Ok((error.envelope(), None)),
        Ok(MutationResult::NotCommitted(message)) => Err(failure(
            ExecutionFailureStatus::NotCommitted,
            "NOT_COMMITTED",
            message,
        )),
        Ok(MutationResult::Unknown(message)) => {
            Err(failure(ExecutionFailureStatus::Unknown, "UNKNOWN", message))
        }
        Err(error) => store_error(error),
    }
}

fn queried(
    result: Result<Result<Value, DomainError>, VaultError>,
) -> Result<(Value, Option<MutationReceipt>), ExecutionFailure> {
    match result {
        Ok(Ok(value)) => Ok((read_envelope(value), None)),
        Ok(Err(error)) => Ok((error.envelope(), None)),
        Err(error) => store_error(error),
    }
}

pub(super) fn read_envelope(value: Value) -> Value {
    json!({"ok": true, "value": value, "receipt": null})
}

pub(crate) fn denied() -> DomainError {
    DomainError::new(
        "CAPABILITY_DENIED",
        "operation requires a grant from the host",
    )
}

fn store_error(error: VaultError) -> Result<(Value, Option<MutationReceipt>), ExecutionFailure> {
    if error.kind() == VaultErrorKind::Busy {
        Ok((
            DomainError::new("BUSY", "vault lock exceeded its wait budget").envelope(),
            None,
        ))
    } else {
        Err(failure(
            ExecutionFailureStatus::Failed,
            "STORE_ERROR",
            error.to_string(),
        ))
    }
}

fn failure(status: ExecutionFailureStatus, code: &str, message: String) -> ExecutionFailure {
    ExecutionFailure {
        status,
        code: code.into(),
        message: message[..message.floor_char_boundary(4096)].into(),
    }
}

#[derive(Clone, Copy)]
pub(super) enum Operation {
    ApplyBatch,
    CreateItem,
    SetState,
    ReviseItem,
    GetItem,
    GetContext,
    LookupWork,
    ListItems,
    ListLinks,
    ReadGuidance,
    SaveScript,
    ReadScript,
    ListScripts,
    ReadText,
    ListPaths,
    SearchText,
    ReviseGuidance,
    PeekNextTask,
    ClaimNextTask,
    GetClaimStatus,
    RenewClaim,
    ReleaseClaim,
    CompleteTask,
    FinishGoal,
    ReportAttemptEvidence,
    GetSourceProgress,
    RecordScan,
    RecordReview,
    ListReviews,
    GetReceipt,
    Changes,
    GetCheckpoint,
    PutCheckpoint,
}

impl Operation {
    pub(super) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "apply_batch" => Self::ApplyBatch,
            "create_item" => Self::CreateItem,
            "set_state" => Self::SetState,
            "revise_item" => Self::ReviseItem,
            "get_item" => Self::GetItem,
            "get_context" => Self::GetContext,
            "lookup_work" => Self::LookupWork,
            "list_items" => Self::ListItems,
            "list_links" => Self::ListLinks,
            "read_guidance" => Self::ReadGuidance,
            "save_script" => Self::SaveScript,
            "read_script" => Self::ReadScript,
            "list_scripts" => Self::ListScripts,
            "read_text" => Self::ReadText,
            "list_paths" => Self::ListPaths,
            "search_text" => Self::SearchText,
            "revise_guidance" => Self::ReviseGuidance,
            "peek_next_task" => Self::PeekNextTask,
            "claim_next_task" => Self::ClaimNextTask,
            "get_claim_status" => Self::GetClaimStatus,
            "renew_claim" => Self::RenewClaim,
            "release_claim" => Self::ReleaseClaim,
            "complete_task" => Self::CompleteTask,
            "finish_goal" => Self::FinishGoal,
            "report_attempt_evidence" => Self::ReportAttemptEvidence,
            "get_source_progress" => Self::GetSourceProgress,
            "record_scan" => Self::RecordScan,
            "record_review" => Self::RecordReview,
            "list_reviews" => Self::ListReviews,
            "get_receipt" => Self::GetReceipt,
            "changes" => Self::Changes,
            "get_checkpoint" => Self::GetCheckpoint,
            "put_checkpoint" => Self::PutCheckpoint,
            _ => return None,
        })
    }

    fn allowed_in_batch(self) -> bool {
        matches!(
            self,
            Self::CreateItem
                | Self::ReviseItem
                | Self::SetState
                | Self::CompleteTask
                | Self::FinishGoal
                | Self::ReportAttemptEvidence
                | Self::RecordScan
                | Self::RecordReview
                | Self::PutCheckpoint
        )
    }

    fn grant(self, arguments: &Map<String, Value>) -> VaultGrant {
        let kind = match self {
            Self::CreateItem => arguments
                .get("kind")
                .and_then(Value::as_str)
                .and_then(Kind::from_name),
            // Item IDs have host-assigned prefixes bound to their kind.
            Self::SetState | Self::ReviseItem => arguments
                .get("item_id")
                .and_then(Value::as_str)
                .and_then(Kind::from_id),
            Self::ApplyBatch => unreachable!("batch grants come from its children"),
            Self::ReviseGuidance => return VaultGrant::Policy,
            Self::ClaimNextTask
            | Self::RenewClaim
            | Self::ReleaseClaim
            | Self::CompleteTask
            | Self::FinishGoal
            | Self::RecordScan
            | Self::RecordReview
            | Self::SaveScript
            | Self::PutCheckpoint
            | Self::ReportAttemptEvidence => return VaultGrant::Work,
            _ => return VaultGrant::Read,
        };
        match kind {
            Some(Kind::Source | Kind::Concern) => VaultGrant::Policy,
            _ => VaultGrant::Work,
        }
    }
}

enum Call {
    ApplyBatch {
        request_id: String,
        batch: arguments::Batch,
    },
    Mutate {
        request_id: String,
        mutation: Mutation,
    },
    GetItem {
        id: String,
        revision: Option<i64>,
    },
    GetContext {
        id: String,
        kind: Kind,
        max_bytes: u64,
        summary: bool,
    },
    GetSourceProgress {
        scope: Value,
        include_scans: bool,
    },
    ListReviews {
        concern_id: Option<String>,
        input_id: Option<String>,
        due_before: Option<String>,
        limit: usize,
        cursor: Option<String>,
        with_check_time: bool,
    },
    LookupWork {
        kind: Kind,
        work_key: String,
        goal_id: Option<String>,
    },
    ListItems {
        filters: Map<String, Value>,
        limit: usize,
        cursor: Option<String>,
        with_check_time: bool,
    },
    ListLinks {
        id: String,
        direction: String,
        limit: usize,
        cursor: Option<String>,
    },
    ReadGuidance {
        revision: Option<i64>,
        with_check_time: bool,
    },
    ReadScript {
        alias: String,
        revision: Option<i64>,
    },
    ListScripts {
        limit: usize,
        cursor: Option<String>,
    },
    ReadText {
        target: ReadTarget,
        slice: TextSlice,
    },
    ListPaths {
        directory: Directory,
        limit: usize,
        cursor: Option<String>,
    },
    SearchText {
        query: String,
        kind: Option<Kind>,
        limit: usize,
        cursor: Option<String>,
    },
    PeekNextTask {
        capabilities: Value,
        goal_id: Option<String>,
        summary: bool,
    },
    GetClaimStatus {
        task_id: String,
        attempt_id: String,
    },
    GetReceipt {
        request_id: String,
    },
    Changes {
        subscription: String,
        filters: Map<String, Value>,
        after_seq: i64,
        cursor: Option<String>,
        limit: i64,
    },
    GetCheckpoint {
        definition: CheckpointDefinition,
    },
}
