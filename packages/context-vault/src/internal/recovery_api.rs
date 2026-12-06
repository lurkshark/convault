use std::{io, path::Path};

use crate::{VaultError, store::Store};

pub(super) fn backup(_store: &Store, _output: &Path) -> Result<(), VaultError> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "backup unavailable").into())
}

pub(super) fn restore(_vault: &Path, _input: &Path) -> Result<Store, VaultError> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "restore unavailable").into())
}
