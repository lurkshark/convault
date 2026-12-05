//! Disposable planner stubs for fail-first evals.

use std::io;

use crate::internal::storage_error;
use crate::*;

fn unavailable<T>(operation: &str) -> Result<T, VaultError> {
    Err(storage_error(io::Error::other(format!(
        "{operation} is awaiting implementation"
    ))))
}

pub(super) fn ingest_trigger(
    _: &VaultSession<'_>,
    _: IngestTrigger,
) -> Result<IngestResult, VaultError> {
    unavailable("ingest_trigger")
}

pub(super) fn create_assessment(
    _: &VaultSession<'_>,
    _: CreateAssessment,
) -> Result<CreateResult<Assessment>, VaultError> {
    unavailable("create_assessment")
}

pub(super) fn create_policy_item(
    _: &VaultSession<'_>,
    _: CreatePolicyItem,
) -> Result<CreateResult<PolicyItem>, VaultError> {
    unavailable("create_policy_item")
}

pub(super) fn update_policy_item(
    _: &VaultSession<'_>,
    _: UpdatePolicyItem,
) -> Result<EditResult<PolicyItem>, VaultError> {
    unavailable("update_policy_item")
}

pub(super) fn ensure_goal(
    _: &VaultSession<'_>,
    _: EnsureGoal,
) -> Result<EnsureResult<Goal>, VaultError> {
    unavailable("ensure_goal")
}

pub(super) fn ensure_task(
    _: &VaultSession<'_>,
    _: EnsureTask,
) -> Result<EnsureResult<Task>, VaultError> {
    unavailable("ensure_task")
}

pub(super) fn record_triage(
    _: &VaultSession<'_>,
    _: RecordTriage,
) -> Result<EditResult<Trigger>, VaultError> {
    unavailable("record_triage")
}

pub(super) fn update_item(
    _: &VaultSession<'_>,
    _: UpdateItem,
) -> Result<EditResult<Record>, VaultError> {
    unavailable("update_item")
}

pub(super) fn read_item(_: &VaultSession<'_>, _: ReadItem) -> Result<Record, VaultError> {
    unavailable("read_item")
}

pub(super) fn list_items(_: &VaultSession<'_>, _: ListItems) -> Result<ItemPage, VaultError> {
    unavailable("list_items")
}

pub(super) fn changes(_: &VaultSession<'_>, _: Changes) -> Result<ChangePage, VaultError> {
    unavailable("changes")
}

pub(super) fn get_receipt(
    _: &VaultSession<'_>,
    _: &str,
) -> Result<Option<RequestReceipt>, VaultError> {
    unavailable("get_receipt")
}
