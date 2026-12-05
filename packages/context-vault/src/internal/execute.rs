use std::path::Path;

use serde_json::Value;

use crate::{ExecutionFailure, ExecutionFailureStatus, ExecutionOptions, ExecutionReport, store};

pub(super) async fn run(
    _store: &mut store::Store,
    _worker: &Path,
    _source: &str,
    _args: &Value,
    _options: ExecutionOptions<'_>,
) -> ExecutionReport {
    ExecutionReport {
        execution_id: String::new(),
        prints: String::new(),
        receipts: Vec::new(),
        unresolved_request_ids: Vec::new(),
        outcome: Err(ExecutionFailure {
            status: ExecutionFailureStatus::Failed,
            code: "UNIMPLEMENTED".into(),
            message: "vault execution is not implemented".into(),
        }),
    }
}
