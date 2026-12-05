use crate::{
    CheckReport, ItemPage, Materialization, MaterializationReport, RecordCheck, SearchText,
    VaultError, VaultSession, internal::storage_error,
};

pub(super) fn search_text(_: &VaultSession<'_>, _: SearchText) -> Result<ItemPage, VaultError> {
    pending()
}

pub(super) fn register_materialization(
    _: &VaultSession<'_>,
    _: &str,
    _: Materialization,
) -> Result<(), VaultError> {
    pending()
}

pub(super) fn materializations(
    _: &VaultSession<'_>,
    _: &str,
) -> Result<MaterializationReport, VaultError> {
    pending()
}

pub(super) fn record_check(
    _: &VaultSession<'_>,
    _: RecordCheck,
) -> Result<CheckReport, VaultError> {
    pending()
}

pub(super) fn list_check_reports(
    _: &VaultSession<'_>,
    _: &str,
    _: u64,
) -> Result<Vec<CheckReport>, VaultError> {
    pending()
}

fn pending<T>() -> Result<T, VaultError> {
    Err(storage_error(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "vault evidence operation is not implemented",
    )))
}
