use serde_json::{Map, Value};
use vault::VaultSession;

use crate::internal::{Program, signatures};
use crate::{GuestStubs, InvocationReport, Limits, Runtime};

pub(super) fn execute(
    runtime: &mut Runtime,
    session: &VaultSession<'_>,
    source: &str,
    args: Map<String, Value>,
    limits: Limits,
) -> InvocationReport {
    runtime
        .inner
        .invoke(session, Program::Source(source), args, limits)
}

pub(super) fn run(
    runtime: &mut Runtime,
    session: &VaultSession<'_>,
    alias: &str,
    args: Map<String, Value>,
    expected_revision: Option<u64>,
    limits: Limits,
) -> InvocationReport {
    runtime.inner.invoke(
        session,
        Program::Saved {
            alias,
            expected_revision,
        },
        args,
        limits,
    )
}

pub(super) fn guest_stubs() -> GuestStubs {
    signatures::guest_stubs()
}
