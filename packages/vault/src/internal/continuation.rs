use std::io;
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde_json::Value;

use crate::*;

fn missing<T>(operation: &str) -> Result<T, VaultError> {
    Err(internal::storage_error(io::Error::other(format!(
        "{operation} is pending implementation"
    ))))
}

pub(super) fn open_with_lock_wait(
    directory: &Path,
    _lock_wait: Duration,
) -> Result<Vault, VaultError> {
    Vault::open(directory)
}

pub(super) fn read_live_claim(
    _session: &VaultSession<'_>,
    _task_id: &str,
    _clock: &dyn Fn() -> SystemTime,
) -> Result<Option<ClaimSummary>, VaultError> {
    missing("read_live_claim")
}

pub(super) fn renew_claim(
    _session: &VaultSession<'_>,
    _args: RenewClaim,
    _clock: &dyn Fn() -> SystemTime,
) -> Result<ClaimSummary, VaultError> {
    missing("renew_claim")
}

pub(super) fn release_claim(
    _session: &VaultSession<'_>,
    _args: ReleaseClaim,
    _clock: &dyn Fn() -> SystemTime,
) -> Result<EditResult<Task>, VaultError> {
    missing("release_claim")
}

pub(super) fn report_attempt_evidence(
    _session: &VaultSession<'_>,
    _args: ReportAttemptEvidence,
    _clock: &dyn Fn() -> SystemTime,
) -> Result<AttemptEvidenceResult, VaultError> {
    missing("report_attempt_evidence")
}

pub(super) fn set_task_state(
    _session: &VaultSession<'_>,
    _args: SetTaskState,
) -> Result<EditResult<Task>, VaultError> {
    missing("set_task_state")
}

pub(super) fn list_revisions(
    _session: &VaultSession<'_>,
    _args: ListRevisions,
) -> Result<ItemPage, VaultError> {
    missing("list_revisions")
}

pub(super) fn list_deferred_triggers(
    _session: &VaultSession<'_>,
    _args: ListDeferredTriggers,
) -> Result<ItemPage, VaultError> {
    missing("list_deferred_triggers")
}

pub(super) fn set_observation_state(
    _session: &VaultSession<'_>,
    _args: SetObservationState,
) -> Result<EditResult<Observation>, VaultError> {
    missing("set_observation_state")
}

pub(super) fn set_assessment_state(
    _session: &VaultSession<'_>,
    _args: SetAssessmentState,
) -> Result<AssessmentStateResult, VaultError> {
    missing("set_assessment_state")
}

pub(super) fn link_items(
    _session: &VaultSession<'_>,
    _args: LinkItems,
) -> Result<EditResult<Record>, VaultError> {
    missing("link_items")
}

pub(super) fn read_state_reason(
    _session: &VaultSession<'_>,
    _args: ReadItem,
) -> Result<Option<String>, VaultError> {
    missing("read_state_reason")
}

pub(super) fn get_consumer_checkpoint(
    _session: &VaultSession<'_>,
    _consumer_id: &str,
) -> Result<Option<String>, VaultError> {
    missing("get_consumer_checkpoint")
}

pub(super) fn checkpoint_consumer(
    _session: &VaultSession<'_>,
    _args: CheckpointConsumer,
) -> Result<CheckpointResult, VaultError> {
    missing("checkpoint_consumer")
}

pub(super) fn apply_batch(
    _session: &VaultSession<'_>,
    _envelope: Value,
    _clock: &dyn Fn() -> SystemTime,
) -> Result<BatchResult, VaultError> {
    missing("apply_batch")
}
