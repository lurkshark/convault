use crate::internal::Vault;
use crate::{AddObservation, Mode, Observation, ObservationResult, Receipt, VaultError};

pub(super) fn add(
    _vault: &Vault,
    _actor: &str,
    _mode: Mode,
    _args: AddObservation,
) -> Result<ObservationResult, VaultError> {
    Err(unimplemented_error())
}

pub(super) fn read(
    _vault: &Vault,
    _item_id: &str,
    _revision: Option<u64>,
) -> Result<Observation, VaultError> {
    Err(unimplemented_error())
}

pub(super) fn receipt(
    _vault: &Vault,
    _actor: &str,
    _request_id: &str,
) -> Result<Option<Receipt>, VaultError> {
    Err(unimplemented_error())
}

fn unimplemented_error() -> VaultError {
    VaultError::Storage(std::io::Error::other("observation storage is not implemented").into())
}
