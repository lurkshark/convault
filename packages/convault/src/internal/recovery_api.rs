use std::path::Path;

use crate::{VaultError, store::Store};

pub(super) fn backup(store: &Store, output: &Path) -> Result<(), VaultError> {
    store.backup(output)
}

pub(super) fn restore(vault: &Path, input: &Path) -> Result<Store, VaultError> {
    Store::restore(vault, input)
}
