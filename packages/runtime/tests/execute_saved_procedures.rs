mod support;

#[path = "execute_saved_procedures/builtins.rs"]
mod builtins;
#[path = "execute_saved_procedures/procedures.rs"]
mod procedures;
#[path = "execute_saved_procedures/retrieval.rs"]
mod retrieval;

use runtime::{InvocationReport, Limits, Runtime};
use serde_json::{Value, json};
use support::{TestDirectory, object};
use vault::{AddObservation, SourceRef, VaultSession};

const ACTOR: &str = "worker:checkout";

fn observation(key: &str, body: &str) -> AddObservation {
    AddObservation {
        title: format!("Checkout trace {key}"),
        body: body.into(),
        source: SourceRef {
            service: "test-runner".into(),
            namespace: "checkout".into(),
            object_type: "trace".into(),
            object_id: key.into(),
        },
        source_version: Some("initial".into()),
        capture_selector: "full".into(),
        captured_at: None,
        source_occurred_at: None,
        source_url: None,
        is_partial: false,
        request_id: key.into(),
    }
}

fn exec(
    runtime: &mut Runtime,
    session: &VaultSession<'_>,
    source: &str,
    args: Value,
) -> InvocationReport {
    runtime.execute_with_metadata(session, source, object(args), Limits::default())
}

fn run(
    runtime: &mut Runtime,
    session: &VaultSession<'_>,
    alias: &str,
    args: Value,
) -> InvocationReport {
    runtime.run(session, alias, object(args), None, Limits::default())
}
