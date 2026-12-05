use std::path::Path;
use std::time::Duration;

use crate::{Vault, VaultError, internal};

#[path = "continuation/batch.rs"]
mod batch;
#[path = "continuation/feed.rs"]
mod feed;
#[path = "continuation/records.rs"]
mod records;

pub(super) use crate::work_service::{
    read_live_claim, release_claim, renew_claim, report_attempt_evidence, set_task_state,
};
pub(super) use batch::apply_batch;
pub(super) use feed::{checkpoint_consumer, get_consumer_checkpoint};
pub(super) use records::{
    link_items, list_deferred_triggers, list_revisions, read_state_reason, set_assessment_state,
    set_observation_state,
};

pub(super) fn open_with_lock_wait(
    directory: &Path,
    lock_wait: Duration,
) -> Result<Vault, VaultError> {
    internal::open_with_lock_wait(directory, lock_wait).map(|inner| Vault { inner })
}
