use serde_json::{Map, Value};
use vault::VaultSession;

use crate::execution_report::report;
use crate::{ExecutionError, GuestStubs, InvocationMetadata, InvocationReport, Limits, Runtime};

pub(super) fn execute(
    runtime: &mut Runtime,
    session: &VaultSession<'_>,
    source: &str,
    args: Map<String, Value>,
    limits: Limits,
) -> InvocationReport {
    InvocationReport {
        execution: runtime.execute_with_receipts(session, source, args, limits),
        metadata: pending_metadata(),
    }
}

pub(super) fn run(
    _runtime: &mut Runtime,
    _session: &VaultSession<'_>,
    _alias: &str,
    _args: Map<String, Value>,
    _expected_revision: Option<u64>,
    _limits: Limits,
) -> InvocationReport {
    InvocationReport {
        execution: report(
            Err(ExecutionError {
                code: "NOT_IMPLEMENTED",
                message: "saved procedure invocation is pending implementation".into(),
                details: Map::new(),
                stdout: String::new(),
            }),
            Vec::new(),
        ),
        metadata: pending_metadata(),
    }
}

pub(super) fn guest_stubs() -> GuestStubs {
    GuestStubs {
        context: String::new(),
        prelude: String::new(),
    }
}

fn pending_metadata() -> InvocationMetadata {
    InvocationMetadata {
        invocation_id: String::new(),
        procedures: Vec::new(),
        host_calls: 0,
        returned_bytes: 0,
        result_bytes: 0,
    }
}
