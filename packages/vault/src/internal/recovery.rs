use std::path::Path;

use crate::{VaultError, internal};

pub(super) fn backup(_vault: &internal::Vault, _destination: &Path) -> Result<(), VaultError> {
    Err(internal::storage_error(std::io::Error::other(
        "vault backup is not implemented",
    )))
}

pub(super) fn restore(_backup: &Path, _directory: &Path) -> Result<internal::Vault, VaultError> {
    Err(internal::storage_error(std::io::Error::other(
        "vault restore is not implemented",
    )))
}
