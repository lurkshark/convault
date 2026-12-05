use vault::VaultSession;

use crate::ViewError;

pub(super) fn read_text(
    _session: &VaultSession<'_>,
    _invocation_id: &str,
    _path: &str,
    _start_line: usize,
    _end_line: Option<usize>,
) -> Result<String, ViewError> {
    Ok(String::new())
}
