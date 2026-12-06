use std::collections::BTreeMap;

use context_vault::{
    FixtureErrorKind, FixtureLimit, FixtureLimits, FixtureOperations, run_fixture,
    run_fixture_with_operations,
};
use serde_json::{Value, json};

use super::{assert_execution_failure, matching_worker};

#[derive(Debug, PartialEq)]
enum Call {
    Add(String),
    Read(String),
}

#[derive(Default)]
struct RecordingOperations {
    calls: Vec<Call>,
    added: Value,
    read: Value,
}

impl FixtureOperations for RecordingOperations {
    fn add_observation(&mut self, body: &str) -> Result<Value, String> {
        self.calls.push(Call::Add(body.into()));
        Ok(self.added.clone())
    }

    fn read_record(&mut self, record_id: &str) -> Result<Value, String> {
        self.calls.push(Call::Read(record_id.into()));
        Ok(self.read.clone())
    }
}

#[tokio::test]
async fn test_cv_006_checked_program_uses_supplied_operations() {
    let body = "## Caller observation\nCafé \"evidence\"\\\n";
    let record_id = "obs_caller_é";
    let args = BTreeMap::from([("body".into(), body.into())]);
    let mut operations = RecordingOperations {
        added: json!({"id": record_id, "tags": ["caller", "checked"]}),
        read: json!({
            "id": record_id,
            "body": body,
            "revision": u64::MAX,
            "details": [i64::MIN, -12.5, true, false, null],
            "provenance": {"source": {"id": "src_caller", "metadata": {}}},
        }),
        ..RecordingOperations::default()
    };
    let source = r#"
import ctx

added = ctx.fixture_add_observation(args["body"])
record = ctx.fixture_read_record(added["id"])
{
    "added": added,
    "read": record,
    "exact_revision": record["revision"] == 18446744073709551615,
    "source": (record["provenance"]["source"]["id"], None),
}
"#;

    let result = run_fixture_with_operations(
        &matching_worker(),
        source,
        &args,
        true,
        FixtureLimits::default(),
        &mut operations,
    )
    .await
    .expect("checked round trip using the caller's operations");

    assert_eq!(
        operations.calls,
        [Call::Add(body.into()), Call::Read(record_id.into())]
    );
    assert_eq!(result["read"]["revision"].as_u64(), Some(u64::MAX));
    assert_eq!(result["read"]["details"][0].as_i64(), Some(i64::MIN));
    assert!(result["read"]["details"][1].is_f64());
    assert_eq!(
        result,
        json!({
            "added": operations.added,
            "read": operations.read,
            "exact_revision": true,
            "source": ["src_caller", null],
        }),
    );
}

#[tokio::test]
async fn test_cv_006_checked_invalid_argument_prevents_dispatch() {
    let source = r#"
import ctx
ctx.fixture_add_observation("valid body")
ctx.fixture_read_record(17)
"#;
    let mut operations = RecordingOperations::default();
    let result = run_fixture_with_operations(
        &matching_worker(),
        source,
        &BTreeMap::new(),
        true,
        FixtureLimits::default(),
        &mut operations,
    )
    .await;

    assert_execution_failure(result, FixtureErrorKind::Typing);
    assert!(operations.calls.is_empty(), "{:?}", operations.calls);
}

#[tokio::test]
async fn test_cv_006_unchecked_invalid_calls_and_unknown_callback_prevent_dispatch() {
    let worker = matching_worker();
    let args = BTreeMap::from([("body".into(), "é".repeat(2049))]);
    for (call, kind) in [
        (
            "ctx.fixture_add_observation(17)",
            FixtureErrorKind::CallbackType,
        ),
        (
            "ctx.fixture_read_record([])",
            FixtureErrorKind::CallbackType,
        ),
        (
            "ctx.fixture_add_observation(body='body')",
            FixtureErrorKind::CallbackType,
        ),
        ("ctx.fixture_read_record()", FixtureErrorKind::CallbackType),
        (
            "ctx.fixture_add_observation(args['body'])",
            FixtureErrorKind::Execution,
        ),
        (
            "fixture_not_registered('body')",
            FixtureErrorKind::UnknownCallback,
        ),
    ] {
        let mut operations = RecordingOperations::default();
        let result = run_fixture_with_operations(
            &worker,
            &format!("import ctx\n{call}"),
            &args,
            false,
            FixtureLimits::default(),
            &mut operations,
        )
        .await;

        assert_execution_failure(result, kind);
        assert!(
            operations.calls.is_empty(),
            "{call}: {:?}",
            operations.calls
        );
    }
}

#[tokio::test]
async fn test_cv_006_bounds_bytes_of_an_unused_add_reply() {
    let worker = matching_worker();
    let source = "import ctx\nctx.fixture_add_observation('body')\n0";
    let args = BTreeMap::new();
    let limits = FixtureLimits {
        max_result_bytes: 1,
        ..FixtureLimits::default()
    };
    let escaped = "é\n\\\u{1}";
    let mut reply = json!({"escaped\"key": escaped});
    let bytes = serde_json::to_vec(&reply).unwrap().len();
    let padding = "x".repeat(FixtureLimits::default().max_result_bytes - bytes);
    reply["escaped\"key"] = json!(format!("{escaped}{padding}"));
    let mut operations = RecordingOperations {
        added: reply,
        ..RecordingOperations::default()
    };

    let result = run_fixture_with_operations(&worker, source, &args, true, limits, &mut operations)
        .await
        .expect("add reply fits the inclusive compact JSON budget");
    assert_eq!(result, json!(0));

    operations.added["escaped\"key"] = json!(format!("{escaped}{padding}x"));
    assert_execution_failure(
        run_fixture_with_operations(&worker, source, &args, true, limits, &mut operations).await,
        FixtureErrorKind::Limit(FixtureLimit::ResultBytes),
    );
    assert_eq!(
        operations.calls,
        [Call::Add("body".into()), Call::Add("body".into())]
    );
}

#[tokio::test]
async fn test_cv_006_bounds_depth_of_an_unused_read_reply() {
    let worker = matching_worker();
    let source = r#"
import ctx
added = ctx.fixture_add_observation("body")
ctx.fixture_read_record(added["id"])
0
"#;
    let args = BTreeMap::new();
    let mut entry = json!(1);
    for _ in 0..FixtureLimits::default().max_result_depth - 1 {
        entry = Value::Array(vec![entry]);
    }
    let mut operations = RecordingOperations {
        added: json!({"id": "obs_fixture"}),
        read: json!({"entry": &entry}),
        ..RecordingOperations::default()
    };
    let limits = FixtureLimits {
        max_result_depth: 0,
        ..FixtureLimits::default()
    };
    let result = run_fixture_with_operations(&worker, source, &args, true, limits, &mut operations)
        .await
        .expect("read reply fits the inclusive nesting budget with root at depth zero");
    assert_eq!(result, json!(0));

    operations.read = json!({"entry": [entry]});
    assert_execution_failure(
        run_fixture_with_operations(&worker, source, &args, true, limits, &mut operations).await,
        FixtureErrorKind::Limit(FixtureLimit::ResultDepth),
    );
    assert_eq!(
        operations.calls,
        [
            Call::Add("body".into()),
            Call::Read("obs_fixture".into()),
            Call::Add("body".into()),
            Call::Read("obs_fixture".into()),
        ]
    );
}

#[tokio::test]
async fn test_cv_006_preserves_guest_json_value_restrictions() {
    let worker = matching_worker();
    let args = BTreeMap::new();
    for source in [
        "{1: 'value'}",
        "{1, 2}",
        "float('inf')",
        "float('nan')",
        "2**64",
        "-2**63 - 1",
    ] {
        assert_execution_failure(
            run_fixture(&worker, source, &args, false).await,
            FixtureErrorKind::Execution,
        );
    }
}
