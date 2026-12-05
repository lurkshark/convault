use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use vault::*;

mod support;

#[path = "continuation/batch.rs"]
mod batch;
#[path = "continuation/evidence.rs"]
mod evidence;
#[path = "continuation/feed.rs"]
mod feed;
#[path = "continuation/invocation.rs"]
mod invocation;
#[path = "continuation/limits.rs"]
mod limits;
#[path = "continuation/records.rs"]
mod records;
#[path = "continuation/work.rs"]
mod work;

use support::TestDirectory;

const WORKER: &str = "worker";
const PLANNER: &str = "planner";
const OTHER: &str = "other-worker";

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_735_689_600 + seconds)
}

fn decode<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).expect("decode public arguments or result")
}

fn fields(value: Value) -> Map<String, Value> {
    decode(value)
}

fn capture_fields(key: &str) -> Value {
    json!({
        "title": "Checkout verification",
        "body": "The synthetic checkout regression run passed.",
        "source": {
            "service": "local-tool", "namespace": "example/checkout",
            "object_type": "test-run", "object_id": key
        }
    })
}

fn capture(key: &str) -> AddObservation {
    let mut args = capture_fields(key);
    args["request_id"] = json!(key);
    decode(args)
}

fn goal_args(key: &str) -> EnsureGoal {
    decode(json!({
        "dedupe_key": key, "title": "Verify checkout",
        "outcome": "A verified retry path",
        "acceptance_criteria": ["Record the targeted regression result"],
        "request_id": key
    }))
}

fn task_args(goal: &Goal, key: &str) -> EnsureTask {
    decode(json!({
        "goal_id": goal.id, "dedupe_key": key, "title": key,
        "action": "Inspect the recorded checkout output", "expected_result": "A trace",
        "request_id": key
    }))
}

fn task_fixture(session: &VaultSession<'_>) -> (Goal, Task) {
    let goal = session.ensure_goal(goal_args("checkout")).unwrap().item;
    let task = session
        .ensure_task(task_args(&goal, "inspect"))
        .unwrap()
        .item;
    (goal, task)
}

fn claim_args(key: &str, lease_seconds: u64) -> ClaimNextTask {
    ClaimNextTask {
        capabilities: None,
        lease_seconds,
        request_id: key.into(),
    }
}

fn complete_args(claim: &ClaimResult, key: &str) -> CompleteTask {
    decode(json!({
        "task_id": claim.task.id, "claim_token": claim.claim.token,
        "result": {"summary": "The targeted regression passed."}, "request_id": key
    }))
}

fn exact(id: &str, revision: u64) -> ReadItem {
    ReadItem {
        item_id: id.into(),
        revision: Some(revision),
    }
}

fn current(session: &VaultSession<'_>, id: &str) -> Record {
    session
        .read_record(ReadItem {
            item_id: id.into(),
            revision: None,
        })
        .unwrap()
}

fn feed(session: &VaultSession<'_>) -> ChangePage {
    session.changes(Changes::default()).unwrap()
}

fn assert_no_receipt(session: &VaultSession<'_>, key: &str) {
    assert!(session.get_request_receipt(key).unwrap().is_none(), "{key}");
}

fn assert_receipt(
    session: &VaultSession<'_>,
    key: &str,
    actor: &str,
    operation: &str,
    result: &impl Serialize,
) {
    let receipt = session
        .get_request_receipt(key)
        .unwrap()
        .expect("committed receipt");
    assert_eq!(receipt.request_id, key);
    assert_eq!(receipt.actor, actor);
    assert_eq!(receipt.operation, operation);
    assert_eq!(receipt.result, serde_json::to_value(result).unwrap());
}

fn assert_revision_conflict<T: std::fmt::Debug>(
    result: Result<T, VaultError>,
    id: &str,
    expected: u64,
    actual: u64,
) {
    assert!(
        matches!(
            result,
            Err(VaultError::RevisionConflict { ref item_id, expected_revision, current_revision })
                if item_id == id && expected_revision == expected && current_revision == actual
        ),
        "{result:?}"
    );
}

fn assert_field<T>(result: Result<T, VaultError>, expected: &str) {
    let error = result.err();
    assert!(
        matches!(error, Some(VaultError::ValidationError { field }) if field == expected),
        "expected validation error for {expected}, got {error:?}"
    );
}
