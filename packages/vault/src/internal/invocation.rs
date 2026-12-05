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
}

pub(super) fn session<'vault>(
    vault: &'vault internal::Vault,
    actor: &'vault str,
    mode: Mode,
) -> VaultSession<'vault> {
    VaultSession { vault, actor, mode }
}

pub(super) fn bind<'invocation>(
    session: &'invocation VaultSession<'_>,
    _deadline: Instant,
    _on_commit: &'invocation (dyn Fn(CommitReceipt) + Sync),
) -> VaultSession<'invocation> {
    // Fail-first stub. Retain the existing session behavior until writes use the binding.
    VaultSession { ..*session }
}

pub(super) fn add_observation(
    session: &VaultSession<'_>,
    args: AddObservation,
) -> Result<ObservationResult, VaultError> {
    observation::add(session.vault, session.actor, session.mode, args)
}

pub(super) fn read_item(
    session: &VaultSession<'_>,
    id: &str,
    revision: Option<u64>,
) -> Result<crate::Observation, VaultError> {
    observation::read(session.vault, id, revision)
}
pub(super) fn get_receipt(
    session: &VaultSession<'_>,
    id: &str,
) -> Result<Option<crate::Receipt>, VaultError> {
    observation::receipt(session.vault, session.actor, id)
}
