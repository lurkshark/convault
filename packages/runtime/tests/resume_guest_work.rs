mod support;

#[path = "resume_guest_work/accounting.rs"]
mod accounting;
#[path = "resume_guest_work/operations.rs"]
mod operations;

use runtime::{Execution, ExecutionError, Limits, Runtime};
use serde_json::{Value, json};
use support::{TestDirectory, object};
use vault::{AddObservation, EnsureGoal, EnsureTask, Goal, SourceRef, Task, VaultSession};

const ACTOR: &str = "worker:checkout";

fn run(
    runtime: &mut Runtime,
    session: &VaultSession<'_>,
    source: &str,
    args: Value,
) -> Result<Execution, ExecutionError> {
    runtime.execute(session, source, object(args), Limits::default())
}

fn capture(key: &str) -> AddObservation {
    AddObservation {
        title: "Checkout regression trace".into(),
        body: "The retry preserved the gateway response.".into(),
        source: SourceRef {
            service: "local-tool".into(),
            namespace: "checkout".into(),
            object_type: "test-run".into(),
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

fn capture_fields(key: &str) -> Value {
    let capture = capture(key);
    json!({
        "title": capture.title, "body": capture.body, "source": capture.source,
        "source_version": capture.source_version,
    })
}

fn goal(session: &VaultSession<'_>) -> Goal {
    session
        .ensure_goal(EnsureGoal {
            dedupe_key: "checkout".into(),
            title: "Verify the checkout retry".into(),
            outcome: "Recover safely from an empty gateway response".into(),
            acceptance_criteria: vec!["The regression test passes".into()],
            rationale: String::new(),
            trigger_ids: None,
            concern_ids: None,
            observation_ids: None,
            assessment_refs: None,
            request_id: "seed-goal".into(),
        })
        .unwrap()
        .item
}

fn task(session: &VaultSession<'_>, goal: &Goal) -> Task {
    session
        .ensure_task(EnsureTask {
            goal_id: goal.id.clone(),
            dedupe_key: "verify".into(),
            title: "Run the checkout regression test".into(),
            action: "Exercise an empty gateway response".into(),
            expected_result: "A trace captures the retry".into(),
            depends_on: None,
            required_capabilities: None,
            priority: 0,
            not_before: None,
            request_id: "seed-task".into(),
        })
        .unwrap()
        .item
}
