use std::path::Path;

use crate::{VaultError, VaultErrorKind, VaultInfo};

pub(super) struct Store;

impl Store {
    pub(super) fn initialize(_vault: &Path) -> Result<Self, VaultError> {
        Err(unimplemented_store())
    }

    pub(super) fn open(_vault: &Path) -> Result<Self, VaultError> {
        Err(unimplemented_store())
    }

    pub(super) fn info(&self) -> Result<VaultInfo, VaultError> {
        Err(unimplemented_store())
    }
}

fn unimplemented_store() -> VaultError {
    VaultError {
        kind: VaultErrorKind::Other,
        source: "local vault store is unimplemented".into(),
    }
}
