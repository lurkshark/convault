use std::sync::Mutex;

use serde_json::json;
use serde_json::{Map, Value};
use vault::{CommitReceipt, VaultSession};

use crate::internal::limit_error;
use crate::{CommitStatus, Execution, ExecutionError, ExecutionReport, Limits, Runtime};

const MAX_MUTATIONS: usize = 128;
const MAX_RECEIPT_BYTES: usize = 64 * 1024;

pub(super) fn execute(
    runtime: &mut Runtime,
    session: &VaultSession<'_>,
    source: &str,
    args: Map<String, Value>,
    limits: Limits,
) -> ExecutionReport {
    runtime
        .inner
        .execute_with_receipts(session, source, args, limits)
}

pub(crate) fn report(
    result: Result<Execution, ExecutionError>,
    receipts: Vec<CommitReceipt>,
) -> ExecutionReport {
    let commit_status = if receipts.is_empty() {
        CommitStatus::None
    } else if result.is_ok() {
        CommitStatus::Committed
    } else {
        CommitStatus::Partial
    };
    ExecutionReport {
        result,
        commit_status,
        receipts,
    }
}

#[derive(Default)]
pub(crate) struct CommitLog(Mutex<Commits>);

#[derive(Default)]
struct Commits {
    receipts: Vec<CommitReceipt>,
    mutations: usize,
    bytes: usize,
    pending_bytes: usize,
}

impl CommitLog {
    pub(crate) fn before_mutation(
        &self,
        operation: &'static str,
        request_id: &str,
    ) -> Result<(), ExecutionError> {
        let mut log = self.0.lock().expect("commit log is available");
        if log.mutations == MAX_MUTATIONS {
            return Err(limit_error("mutations", "mutation call limit exceeded"));
        }
        let remaining = MAX_RECEIPT_BYTES - log.bytes;
        let exhausted = || limit_error("receipts", "commit references exceeded their byte limit");
        if request_id.len() > remaining {
            return Err(exhausted());
        }
        // Reserve the longer spelling until the vault reports whether this was
        // a replay. Include the array brackets or the inter-entry comma.
        let bytes = json!({
            "operation": operation, "request_id": request_id, "committed": true, "replayed": false
        })
        .to_string()
        .len()
            + if log.receipts.is_empty() { 2 } else { 1 };
        if bytes > remaining {
            return Err(exhausted());
        }
        log.pending_bytes = bytes;
        log.mutations += 1;
        Ok(())
    }

    pub(crate) fn record(&self, receipt: CommitReceipt) {
        let mut log = self.0.lock().expect("commit log is available");
        log.bytes += log.pending_bytes - usize::from(receipt.replayed);
        log.receipts.push(receipt);
    }

    pub(crate) fn was_replayed(&self) -> Option<bool> {
        let log = self.0.lock().expect("commit log is available");
        log.receipts.last().map(|receipt| receipt.replayed)
    }

    pub(crate) fn into_receipts(self) -> Vec<CommitReceipt> {
        self.0
            .into_inner()
            .expect("commit log is available")
            .receipts
    }
}
