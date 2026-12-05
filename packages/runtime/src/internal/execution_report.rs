use serde_json::{Map, Value};
use vault::VaultSession;

use crate::{CommitStatus, ExecutionReport, Limits, Runtime};

pub(super) fn execute(
    runtime: &mut Runtime,
    session: &VaultSession<'_>,
    source: &str,
    args: Map<String, Value>,
    limits: Limits,
) -> ExecutionReport {
    // Evals stub: run the existing guest session with empty accounting.
    ExecutionReport {
        result: runtime.execute(session, source, args, limits),
        commit_status: CommitStatus::None,
        receipts: Vec::new(),
    }
}
