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
