//! Public API for vault.

use std::error::Error;
use std::fmt;
use std::path::Path;

mod internal;

/// An opaque identity assigned by the host when a vault is initialized.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultId(String);

impl VaultId {
    /// Returns the opaque value for use across process boundaries.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An opaque epoch identifying the vault's change log.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChangeLogEpoch(String);

impl ChangeLogEpoch {
    /// Returns the opaque value for use across process boundaries.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A handle bound to an explicitly selected local vault.
#[derive(Debug)]
pub struct Vault {
    inner: internal::Vault,
}

impl Vault {
    /// Initializes a local vault at the supplied directory.
    pub fn initialize(directory: &Path) -> Result<Self, VaultError> {
        internal::initialize(directory).map(|inner| Self { inner })
    }

    /// Opens the vault at the supplied directory.
    pub fn open(directory: &Path) -> Result<Self, VaultError> {
        internal::open(directory).map(|inner| Self { inner })
    }

    /// Returns the selected vault's ID.
    pub fn id(&self) -> &VaultId {
        &self.inner.id
    }

    /// Returns the selected vault's change-log epoch.
    pub fn change_log_epoch(&self) -> &ChangeLogEpoch {
        &self.inner.change_log_epoch
    }
}

/// A failure to initialize or open a vault.
#[derive(Debug)]
#[non_exhaustive]
pub enum VaultError {
    /// The supplied directory has no initialized vault.
    MissingVault,
    /// The vault operation failed in the storage layer.
    Storage(Box<dyn Error + Send + Sync>),
}

impl fmt::Display for VaultError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingVault => {
                formatter.write_str("no initialized vault at the supplied directory")
            }
            Self::Storage(error) => write!(formatter, "vault storage error: {error}"),
        }
    }
}

impl Error for VaultError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::MissingVault => None,
            Self::Storage(error) => Some(error.as_ref()),
        }
    }
}
