use super::*;

// The guest would print and commit if it ran with any of the unused bindings.
const MUTATE_WITHOUT_ARGS: &str = r#"
import ctx
print("guest started")
ctx.create_item(kind="observation", title="Evidence", body="Unused binding",
                fields={}, request_id="unused-binding")
42
"#;
const AFTER_RESULT: &str = "résultat\n";

#[tokio::test]
async fn test_cv_016_execute_rejects_invalid_bound_numbers_before_guest_effects() {
    let case = CaptureCase::new();
    VaultStore::initialize(&case.vault).unwrap();

    for args in [
        json!(1.0),
        json!({"unused": [{"number": 9223372036854775808_u64}]}),
        serde_json::from_str("-9223372036854775809").unwrap(),
        json!([{"unused": -1.5}]),
    ] {
        let report = case
            .execute(MUTATE_WITHOUT_ARGS, &args, None, FixtureLimits::default())
            .await;
        assert!(report.outcome.is_err(), "accepted {args}: {report:?}");
        assert_rust_failure(&report, ExecutionFailureStatus::Failed, "");
        let failure = report.outcome.unwrap_err();
        assert!(!failure.code.is_empty());
        assert!(!failure.message.is_empty());
        assert!(report.receipts.is_empty(), "{args}");
        assert!(report.unresolved_request_ids.is_empty(), "{args}");
    }
    assert_binding_left_no_mutation(&case).await;
}

#[tokio::test]
async fn test_cv_016_cli_rejects_invalid_bound_numbers_before_guest_effects() {
    let case = CaptureCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let program = case.write_file("py", MUTATE_WITHOUT_ARGS);

    // Use the original JSON tokens so the lower overflow and exponent reach the CLI parser.
    for args in [
        r#"{"unused": [{"number": 9223372036854775808}]}"#,
        r#"[{"unused": -9223372036854775809}]"#,
        r#"{"unused": [1.5]}"#,
        "1e0",
    ] {
        let args_file = case.write_file("json", args);
        let output =
            run(&mut case.command_with_args_file(ACTOR, "work", &program, &args_file)).await;
        let report = failed_value_report(&output, args);
        assert_eq!(report["prints"], "", "{args}");
        assert_empty_array(&report["receipts"]);
        assert_empty_array(&report["unresolved_request_ids"]);
    }
    assert_binding_left_no_mutation(&case).await;
}

async fn assert_binding_left_no_mutation(case: &CaptureCase) {
    let receipt = case.receipt(ACTOR, "read,work", "unused-binding").await;
    assert_domain_error(&receipt, "NOT_FOUND");
    assert!(case.events().await.is_empty());
}

#[tokio::test]
async fn test_cv_016_cli_tuple_result_retains_prints_and_commit() {
    let case = CaptureCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let source = result_after_capture("{'nested': [(1, None)]}");
    let output = case
        .script(ACTOR, "work", &source, &capture_args(REQUEST))
        .await;
    let report = failed_value_report(&output, "a nested tuple");
    assert_eq!(report["prints"], AFTER_RESULT);
    assert_empty_array(&report["unresolved_request_ids"]);
    let durable = recovered_capture(&case).await;
    assert_eq!(report["receipts"], json!([durable]));
}

fn failed_value_report(output: &Output, subject: &str) -> Value {
    let report = execution_json(output);
    assert_eq!(report["status"], "failed", "accepted {subject}: {report}");
    assert!(!output.status.success(), "{subject}: {report}");
    assert!(report.get("value").is_none(), "{subject}: {report}");
    assert_nonempty_string(&report["error"]["code"]);
    assert_nonempty_string(&report["error"]["message"]);
    report
}

#[tokio::test]
async fn test_cv_016_execute_float_result_retains_prints_and_commit() {
    assert_rejected_results(&["{'nested': [1.0]}", "-1.5"]).await;
}

#[tokio::test]
async fn test_cv_016_execute_integer_overflow_retains_prints_and_commit() {
    assert_rejected_results(&["[{'nested': 2**63}]", "-(2**63) - 1"]).await;
}

#[tokio::test]
async fn test_cv_016_execute_rejects_non_plain_containers_and_keys() {
    assert_rejected_results(&[
        "[{1: 'text'}]",
        "{'nested': {1, 2}}",
        "[b'evidence']",
        "(1, None)",
    ])
    .await;
}

fn result_after_capture(expression: &str) -> String {
    format!("{CREATE}\nresult = {expression}\nprint('résultat')\nresult")
}

async fn assert_rejected_results(expressions: &[&str]) {
    for expression in expressions {
        let case = CaptureCase::new();
        VaultStore::initialize(&case.vault).unwrap();
        let report = case
            .execute(
                &result_after_capture(expression),
                &capture_args(REQUEST),
                None,
                FixtureLimits {
                    max_print_bytes: AFTER_RESULT.len(),
                    ..FixtureLimits::default()
                },
            )
            .await;
        assert!(report.outcome.is_err(), "accepted {expression}: {report:?}");
        assert_rust_failure(&report, ExecutionFailureStatus::Failed, AFTER_RESULT);
        assert!(report.unresolved_request_ids.is_empty(), "{expression}");
        let [receipt] = report.receipts.as_slice() else {
            panic!("{expression}: expected the committed capture receipt, got {report:?}");
        };
        assert_confirmed_receipt(receipt, REQUEST);
        let durable = recovered_capture(&case).await;
        assert_eq!(receipt.commit_seq, durable["commit_seq"].as_u64());
    }
}

async fn recovered_capture(case: &CaptureCase) -> Value {
    let recovered = case.receipt(ACTOR, "read,work", REQUEST).await;
    assert_eq!(recovered["ok"].as_bool(), Some(true), "{recovered}");
    let stored = &recovered["value"];
    let value = &stored["value"];
    assert_eq!(value["item"]["body"], BODY);
    let exact = completed(case.script(ACTOR, "read", EXACT, &value["ref"]).await);
    assert_read(
        &exact["value"],
        &json!({"ref": value["ref"], "item": value["item"]}),
    );
    stored["receipt"].clone()
}

#[tokio::test]
async fn test_cv_016_round_trips_nested_plain_values_and_signed_endpoints() {
    let case = CaptureCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let args = json!([null, true, false, {"café": [i64::MIN, i64::MAX, "a\n\"b", {}, []]}]);
    let expected = json!({"bound": args, "computed": [i64::MIN, i64::MAX]});
    let source = "{'bound': args, 'computed': [-(2**63), 2**63 - 1]}";

    let report = case
        .execute(
            source,
            &args,
            None,
            FixtureLimits {
                max_args_bytes: serde_json::to_vec(&args).unwrap().len(),
                max_result_bytes: serde_json::to_vec(&expected).unwrap().len(),
                max_result_depth: 4,
                ..FixtureLimits::default()
            },
        )
        .await;
    let value = report
        .outcome
        .expect("plain values within inclusive limits");
    assert_eq!(value, expected);
    assert_eq!(value["bound"][3]["café"][0].as_i64(), Some(i64::MIN));
    assert_eq!(value["bound"][3]["café"][1].as_i64(), Some(i64::MAX));
    assert_eq!(value["computed"][0].as_i64(), Some(i64::MIN));
    assert_eq!(value["computed"][1].as_i64(), Some(i64::MAX));

    let cli = completed(case.script(ACTOR, "", source, &args).await);
    assert_eq!(cli["value"], expected);
    assert_empty_array(&cli["receipts"]);
}
