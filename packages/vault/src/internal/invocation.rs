use std::fmt;
use std::time::Instant;

use crate::{
    AddObservation, CommitReceipt, Mode, ObservationResult, VaultError, internal, observation,
};

/// Operations bound to one vault and one caller.
#[derive(Debug)]
pub struct VaultSession<'vault> {
    pub(super) vault: &'vault internal::Vault,
    pub(super) actor: &'vault str,
    pub(super) mode: Mode,
    pub(super) invocation: Option<Invocation<'vault>>,
}

pub(super) struct Invocation<'invocation> {
    pub(super) deadline: Instant,
    pub(super) on_commit: &'invocation (dyn Fn(CommitReceipt) + Sync),
}

impl fmt::Debug for Invocation<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Invocation")
            .field("deadline", &self.deadline)
            .finish_non_exhaustive()
    }
}

pub(super) fn session<'vault>(
    vault: &'vault internal::Vault,
    actor: &'vault str,
    mode: Mode,
) -> VaultSession<'vault> {
    VaultSession {
        vault,
        actor,
        mode,
        invocation: None,
    }
}

pub(super) fn bind<'invocation>(
    session: &'invocation VaultSession<'_>,
    deadline: Instant,
    on_commit: &'invocation (dyn Fn(CommitReceipt) + Sync),
) -> VaultSession<'invocation> {
    VaultSession {
        invocation: Some(Invocation {
            deadline,
            on_commit,
        }),
        ..*session
    }
}

pub(super) fn add_observation(
    session: &VaultSession<'_>,
    args: AddObservation,
) -> Result<ObservationResult, VaultError> {
    observation::add(session, args)
}

impl VaultSession<'_> {
    pub(crate) fn with_read<T>(
        &self,
        read: impl FnOnce(&rusqlite::Connection) -> Result<T, VaultError>,
    ) -> Result<T, VaultError> {
        let deadline = self
            .invocation
            .as_ref()
            .map(|invocation| invocation.deadline);
        self.vault.with_database(deadline, |database| {
            let result = read(database)?;
            internal::check_deadline(deadline)?;
            Ok(result)
        })
    }
}

pub(super) fn read_item(
    session: &VaultSession<'_>,
    id: &str,
    revision: Option<u64>,
) -> Result<crate::Observation, VaultError> {
    session.with_read(|db| internal::record_store::read_observation(db, id, revision))
}

pub(super) fn get_receipt(
    session: &VaultSession<'_>,
    id: &str,
) -> Result<Option<crate::Receipt>, VaultError> {
    session.with_read(|db| observation::receipt(db, session.actor, id))
}
