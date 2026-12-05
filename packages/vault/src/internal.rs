use std::io;
use std::path::Path;

use super::{ChangeLogEpoch, VaultError, VaultId};

#[derive(Debug)]
pub(super) struct Vault {
    pub(super) id: VaultId,
    pub(super) change_log_epoch: ChangeLogEpoch,
}

pub(super) fn initialize(_directory: &Path) -> Result<Vault, VaultError> {
    Err(VaultError::Storage(Box::new(io::Error::other(
        "vault initialization is not implemented",
    ))))
}

pub(super) fn open(_directory: &Path) -> Result<Vault, VaultError> {
    Err(VaultError::Storage(Box::new(io::Error::other(
        "vault opening is not implemented",
    ))))
}
