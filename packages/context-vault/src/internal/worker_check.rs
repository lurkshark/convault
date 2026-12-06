use std::{io, path::Path};

pub(super) async fn verify_worker(_worker: &Path) -> io::Result<String> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "worker diagnostics unavailable",
    ))
}
