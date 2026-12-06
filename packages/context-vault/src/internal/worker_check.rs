use std::{io, path::Path};

pub(super) async fn verify_worker(worker: &Path) -> io::Result<String> {
    crate::internal::validate_worker(worker).await
}
