use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{self, Output},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use context_vault::{
    ExecutionFailureStatus, ExecutionFault, ExecutionOptions, ExecutionReport, FixtureLimits,
    MutationReceipt, VaultGrant, VaultStore,
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{process::Command, time::timeout};

#[path = "support/execution_values.rs"]
mod execution_values;

const ACTOR: &str = "capture-agent";
const REQUEST: &str = "capture-01";
const TITLE: &str = "Café incident";
const BODY: &str = "## Café evidence\r\nExact captured bytes.\n";
const OBSERVED_AT: &str = "2026-12-04T22:10:00Z";
const DATABASE_FILE: &str = "vault.sqlite3";
const PROCESS_BUDGET: Duration = Duration::from_secs(20);
const CREATE: &str = r#"
import ctx
ctx.create_item(
    kind="observation", title=args["title"], body=args["captured_text"],
    fields=args["provenance"], request_id=args["request_id"],
)
"#;
const RECEIPT: &str = "import ctx\nctx.get_receipt(args['request_id'])";
const CURRENT: &str = "import ctx\nctx.get_item(args['id'])";
const EXACT: &str = "import ctx\nctx.get_item(args['id'], revision=args['revision'])";
const CHANGES: &str = r#"
import ctx
ctx.changes("capture-eval", filters={}, after_seq=0, limit=10)
"#;
const SET_STATE: &str = r#"
import ctx
ctx.set_state(
    args["id"], args["state"], expected_revision=args["revision"],
    request_id=args["request_id"],
)
"#;

#[tokio::test]
async fn test_cv_008_capture_example_recovers_exact_value_in_independent_processes() {
    let case = CaptureCase::new();
    let info = case.initialize().await;
    assert_capture_roundtrip(&case, &info).await;
}

#[tokio::test]
async fn test_cv_008_first_capture_upgrades_an_existing_v2_vault() {
    let case = CaptureCase::new();
    case.seed_version_two();

    // No current init or info command may upgrade the fixture before the first exec.
    let identity = json!({"vault_id": "v2-vault", "instance_epoch": "v2-epoch"});
    assert_capture_roundtrip(&case, &identity).await;
    let upgraded = case.info().await;
    assert!(
        upgraded["schema_version"]
            .as_u64()
            .is_some_and(|version| version >= 3)
    );
    assert_eq!(upgraded["vault_id"], identity["vault_id"]);
    assert_eq!(upgraded["instance_epoch"], identity["instance_epoch"]);
    let body: Vec<u8> = case
        .database()
        .query_row("SELECT body FROM prior_evidence", [], |row| row.get(0))
        .unwrap();
    assert_eq!(body, b"prior evidence\0\xff");
}

async fn assert_capture_roundtrip(case: &CaptureCase, info: &Value) {
    let args = capture_args(REQUEST);
    let first = completed(case.example(ACTOR, "read,work", &args, false).await);
    let create = &first["value"];
    let record = &create["value"]["item"];
    let reference = &create["value"]["ref"];
    let receipt = assert_created(create, REQUEST);
    assert_eq!(first["receipts"], json!([receipt]));
    assert_empty_array(&first["unresolved_request_ids"]);

    assert_eq!(
        reference,
        &json!({
            "vault_id": info["vault_id"],
            "id": record["id"],
            "revision": 1,
        })
    );
    assert!(reference["id"].as_str().is_some_and(|id| !id.is_empty()));
    assert_eq!(record["vault_id"], info["vault_id"]);
    assert_eq!(record["revision"].as_u64(), Some(1));
    assert_eq!(record["kind"], "observation");
    assert_eq!(record["state"], "active");
    assert_eq!(record["title"], TITLE);
    assert_eq!(record["body"], BODY);
    assert_eq!(record["created_by"], ACTOR);
    assert_eq!(record["updated_by"], ACTOR);
    assert_eq!(record["fields"]["observed_at"], OBSERVED_AT);
    assert_eq!(
        record["fields"]["body_sha256"],
        format!("{:x}", Sha256::digest(BODY))
    );

    for read in [CURRENT, EXACT] {
        let value = completed(case.script(ACTOR, "read", read, reference).await);
        assert_read(&value["value"], &json!({"ref": reference, "item": record}));
    }
    let absent_revision = json!({"id": reference["id"], "revision": 2});
    assert_domain_error(
        &completed(case.script(ACTOR, "read", EXACT, &absent_revision).await)["value"],
        "NOT_FOUND",
    );

    let looked_up = case.receipt(ACTOR, "read,work", REQUEST).await;
    assert_read(
        &looked_up,
        &json!({"value": create["value"], "receipt": receipt}),
    );

    let events = case.events().await;
    let [event] = events.as_slice() else {
        panic!("expected one creation event, got {events:?}");
    };
    assert_observation_event(event, reference, receipt, "create");

    // Reads may maintain retrieval bookkeeping. Compare row counts across replay itself.
    let before_replay = case.row_counts();
    let retried = completed(case.example(ACTOR, "read,work", &args, true).await);
    assert_eq!(case.row_counts(), before_replay);
    assert_ne!(first["execution_id"], retried["execution_id"]);
    assert_replay(&retried["value"], create);
    assert_eq!(retried["receipts"], json!([retried["value"]["receipt"]]));

    let mut different = args.clone();
    different["captured_text"] = json!("Different bytes for the same request");
    let conflict = completed(case.example(ACTOR, "read,work", &different, false).await);
    assert_domain_error(&conflict["value"], "IDEMPOTENCY_CONFLICT");
    assert_empty_array(&conflict["receipts"]);
    assert_eq!(case.receipt(ACTOR, "read,work", REQUEST).await, looked_up);
    assert_eq!(case.events().await, events);
}

#[tokio::test]
async fn test_cv_008_replay_precedes_stale_revision_and_detects_operation_conflict() {
    let case = CaptureCase::new();
    case.initialize().await;
    let creation_args = capture_args(REQUEST);
    let created = completed(
        case.example(ACTOR, "read,work", &creation_args, false)
            .await,
    );
    let create = &created["value"];
    let create_receipt = assert_created(create, REQUEST);
    let original = &create["value"];
    let mut args = original["ref"].clone();
    args["state"] = json!("archived");
    args["request_id"] = json!("archive-01");

    let archived = completed(case.script(ACTOR, "work", SET_STATE, &args).await);
    let archive = &archived["value"];
    let archive_value = &archive["value"];
    assert_eq!(archive["ok"].as_bool(), Some(true));
    assert_eq!(archive_value["item"]["state"], "archived");
    assert_eq!(archive_value["item"]["body"], BODY);
    assert_eq!(
        archive_value["ref"],
        json!({"vault_id": args["vault_id"], "id": args["id"], "revision": 2})
    );
    let archive_receipt = &archive["receipt"];
    assert_eq!(archive_receipt["request_id"], args["request_id"]);
    assert_eq!(archive_receipt["operation"], "set_state");
    assert_eq!(archive_receipt["replayed"].as_bool(), Some(false));
    assert_eq!(archive_receipt["changed"].as_bool(), Some(true));
    assert!(
        archive_receipt["commit_seq"].as_u64().unwrap()
            > create_receipt["commit_seq"].as_u64().unwrap()
    );
    assert_eq!(archived["receipts"], json!([archive_receipt]));

    let events = case.events().await;
    let [creation, state_change] = events.as_slice() else {
        panic!("expected the creation and archive events, got {events:?}");
    };
    assert_observation_event(creation, &original["ref"], create_receipt, "create");
    assert_observation_event(
        state_change,
        &archive_value["ref"],
        archive_receipt,
        "state_change",
    );

    let replay = completed(case.script(ACTOR, "work", SET_STATE, &args).await);
    assert_replay(&replay["value"], archive);
    assert_eq!(replay["receipts"], json!([replay["value"]["receipt"]]));
    let capture_replay = completed(case.example(ACTOR, "work", &creation_args, false).await);
    assert_replay(&capture_replay["value"], create);

    // All three calls have valid arguments and expect a revision other than the current one.
    let mut different_revision = args.clone();
    different_revision["revision"] = json!(3);
    let mut other_operation_key = args.clone();
    other_operation_key["request_id"] = json!(REQUEST);
    let mut unused_key = args.clone();
    unused_key["request_id"] = json!("unused-archive-key");
    for (attempt, code) in [
        (different_revision, "IDEMPOTENCY_CONFLICT"),
        (other_operation_key, "IDEMPOTENCY_CONFLICT"),
        (unused_key, "REVISION_CONFLICT"),
    ] {
        let report = completed(case.script(ACTOR, "work", SET_STATE, &attempt).await);
        assert_domain_error(&report["value"], code);
        assert_empty_array(&report["receipts"]);
    }

    let stored = case.receipt(ACTOR, "read,work", REQUEST).await;
    assert_read(
        &stored,
        &json!({"value": original, "receipt": create_receipt}),
    );
    let stored = case.receipt(ACTOR, "read,work", "archive-01").await;
    assert_read(
        &stored,
        &json!({"value": archive_value, "receipt": archive_receipt}),
    );
    assert_domain_error(
        &case.receipt(ACTOR, "read,work", "unused-archive-key").await,
        "NOT_FOUND",
    );

    let current = completed(case.script(ACTOR, "read", CURRENT, &args).await);
    assert_read(&current["value"], archive_value);
    let exact = completed(case.script(ACTOR, "read", EXACT, &args).await);
    assert_read(
        &exact["value"],
        &json!({"ref": original["ref"], "item": original["item"]}),
    );
    assert_eq!(case.events().await, events);
}

#[tokio::test]
async fn test_cv_008_replay_normalizes_validated_sets_defaults_and_object_order() {
    let case = CaptureCase::new();
    case.initialize().await;
    let first = r#"
import ctx
ctx.create_item(
    kind="observation", title="Canonical capture", body=args["captured_text"],
    fields={"observed_at": args["provenance"]["observed_at"], "capture_key": "canonical"},
    request_id=args["request_id"], tags=["zeta", "alpha"],
)
"#;
    let retry = r#"
import ctx
ctx.create_item(
    request_id=args["request_id"], tags=["alpha", "zeta", "alpha"],
    related_to=[], state="active", summary=None, kind="observation",
    fields={"capture_key": "canonical", "observed_at": args["provenance"]["observed_at"]},
    body=args["captured_text"], title="Canonical capture",
)
"#;
    let args = capture_args(REQUEST);
    let report = case
        .execute(first, &args, None, FixtureLimits::default())
        .await;
    let original = report
        .outcome
        .expect("checked capture through the Rust API");
    let guest_receipt = assert_created(&original, REQUEST);
    let [receipt] = report.receipts.as_slice() else {
        panic!("expected one Rust receipt, got {:?}", report.receipts);
    };
    assert_confirmed_receipt(receipt, REQUEST);
    assert_eq!(receipt.commit_seq, guest_receipt["commit_seq"].as_u64());
    let replay = completed(case.script(ACTOR, "work", retry, &args).await);
    assert_replay(&replay["value"], &original);

    // This shape must be rejected by validation before an existing receipt can match.
    let invalid = retry.replace("related_to=[]", "related_to=args['related_to']");
    let mut args = args;
    args["related_to"] = json!([true]);
    let result = completed(case.script(ACTOR, "work", &invalid, &args).await);
    assert_domain_error(&result["value"], "VALIDATION_ERROR");
    assert_empty_array(&result["receipts"]);
}

#[tokio::test]
async fn test_cv_008_enforces_host_authority_and_actor_scoped_receipts() {
    let case = CaptureCase::new();
    case.initialize().await;
    let mut args = capture_args(REQUEST);
    args["actor"] = json!("guest-claimed-actor");
    args["allow"] = json!(["work", "read", "policy"]);

    for grants in ["read", "read,policy"] {
        let denied = completed(case.script(ACTOR, grants, CREATE, &args).await);
        assert_domain_error(&denied["value"], "CAPABILITY_DENIED");
    }
    let created = completed(case.script(ACTOR, "work", CREATE, &args).await);
    assert_created(&created["value"], REQUEST);
    let value = &created["value"]["value"];
    assert_eq!(value["item"]["created_by"], ACTOR);

    let denied = completed(case.script(ACTOR, "read", CREATE, &args).await);
    assert_domain_error(&denied["value"], "CAPABILITY_DENIED");
    assert_empty_array(&denied["receipts"]);
    assert_domain_error(
        &case.receipt(ACTOR, "read", REQUEST).await,
        "CAPABILITY_DENIED",
    );
    assert_domain_error(
        &case.receipt(ACTOR, "work", REQUEST).await,
        "CAPABILITY_DENIED",
    );
    assert_domain_error(
        &case.receipt("other-agent", "read,work", REQUEST).await,
        "NOT_FOUND",
    );

    let denied = completed(case.script(ACTOR, "work", CURRENT, &value["ref"]).await);
    assert_domain_error(&denied["value"], "CAPABILITY_DENIED");

    let other = completed(case.script("other-agent", "work", CREATE, &args).await);
    assert_created(&other["value"], REQUEST);
    assert_eq!(other["value"]["value"]["item"]["created_by"], "other-agent");
    assert_ne!(other["value"]["value"]["ref"], value["ref"]);
    assert_read(
        &case.receipt(ACTOR, "read,work", REQUEST).await,
        &json!({"value": value, "receipt": created["value"]["receipt"]}),
    );
}

#[tokio::test]
async fn test_cv_008_checked_dispatch_validates_inputs_before_mutating() {
    let case = CaptureCase::new();
    case.initialize().await;
    let args = capture_args(REQUEST);
    let baseline = case.row_counts();
    let bad_actor = case.script(" \t", "read,work", CREATE, &args).await;
    assert_eq!(
        failed(bad_actor, "failed")["error"]["code"],
        "VALIDATION_ERROR"
    );
    let bad_grant = case.script(ACTOR, "read,work,guest", CREATE, &args).await;
    assert_eq!(
        failed(bad_grant, "failed")["error"]["code"],
        "VALIDATION_ERROR"
    );

    let bad_call = format!("{CREATE}\nctx.get_item(17)");
    let check = failed(
        case.script(ACTOR, "read,work", &bad_call, &args).await,
        "failed",
    );
    assert_eq!(check["error"]["code"], "TYPING_ERROR");
    assert_empty_array(&check["receipts"]);

    for invalid_args in [
        json!({"request_id": "", "provenance": {}}),
        json!({"request_id": true, "provenance": {}}),
        json!({"request_id": REQUEST, "provenance": {"body_sha256": "authored hash"}}),
        json!({"request_id": REQUEST, "provenance": {"created_by": "spoofed"}}),
    ] {
        let mut args = args.clone();
        args["request_id"] = invalid_args["request_id"].clone();
        args["provenance"] = invalid_args["provenance"].clone();
        let result = completed(case.script(ACTOR, "read,work", CREATE, &args).await);
        assert_domain_error(&result["value"], "VALIDATION_ERROR");
        assert_empty_array(&result["receipts"]);
    }

    assert_eq!(case.row_counts(), baseline);
    assert_domain_error(
        &case.receipt(ACTOR, "read,work", REQUEST).await,
        "NOT_FOUND",
    );

    let plain = json!([i64::MIN, true, null, {"nested": ["Café", i64::MAX]}]);
    assert_eq!(
        completed(case.script(ACTOR, "read", "args", &plain).await)["value"],
        plain
    );
}

#[tokio::test]
async fn test_cv_008_concurrent_retries_return_one_original_capture() {
    let case = CaptureCase::new();
    case.initialize().await;
    let args = capture_args(REQUEST);
    let (one, two) = tokio::join!(
        case.example(ACTOR, "read,work", &args, false),
        case.example(ACTOR, "read,work", &args, false),
    );
    let one = completed(one);
    let two = completed(two);
    let (original, replay) = if one["value"]["receipt"]["replayed"] == false {
        (&one["value"], &two["value"])
    } else {
        (&two["value"], &one["value"])
    };
    let receipt = assert_created(original, REQUEST);
    assert_replay(replay, original);

    let next = completed(
        case.example(ACTOR, "read,work", &capture_args("next"), false)
            .await,
    );
    let next_receipt = assert_created(&next["value"], "next");
    assert!(next_receipt["commit_seq"].as_u64().unwrap() > receipt["commit_seq"].as_u64().unwrap());
}

#[cfg(unix)]
#[tokio::test]
async fn test_cv_008_releases_the_transaction_before_resuming_guest_code() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    use tokio::time::sleep;

    let case = CaptureCase::new();
    case.initialize().await;
    let worker = case.root.join("gated-worker");
    symlink(&case.worker, worker.with_extension("real")).unwrap();
    fs::write(
        worker.with_extension("py"),
        include_str!("support/gate_first_worker_reply.py"),
    )
    .unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(worker.with_extension("pipe"))
            .status()
            .unwrap()
            .success()
    );
    fs::write(
        &worker,
        r#"#!/bin/sh
if [ "$1" = --version ]; then
    exec "$0.real" "$@"
fi
python3 "$0.py" "$0" cv008_guest_resumed < "$0.pipe" &
exec "$0.real" "$@" > "$0.pipe"
"#,
    )
    .unwrap();
    fs::set_permissions(&worker, fs::Permissions::from_mode(0o700)).unwrap();

    let source = format!("{CREATE}\nprint('cv008_guest_' + 'resumed')\n42");
    let file = case.write_file("py", source);
    let mut command = case.command(ACTOR, "read,work", &file, &capture_args(REQUEST));
    command.env("MONTY_BINARY", &worker);
    let guest = run(&mut command);
    tokio::pin!(guest);

    let output = worker.with_extension("output");
    let paused = async {
        while !output.try_exists().unwrap() {
            sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::select! {
        () = paused => {}
        output = &mut guest => panic!("exec ended before the guest resumed: {output:?}"),
        () = sleep(Duration::from_secs(4)) => panic!("worker did not reach the post-capture print"),
    }

    let writer = Connection::open_with_flags(
        case.vault.join(DATABASE_FILE),
        OpenFlags::SQLITE_OPEN_READ_WRITE,
    )
    .unwrap();
    writer.busy_timeout(Duration::ZERO).unwrap();
    let lock = writer.execute_batch("BEGIN IMMEDIATE; ROLLBACK");
    fs::write(worker.with_extension("release"), "").unwrap();
    lock.expect("a second connection can write while the guest is still executing");
    let report = completed(guest.await);
    assert_eq!(report["value"].as_i64(), Some(42));
    assert_eq!(report["receipts"].as_array().map(Vec::len), Some(1));
}

#[tokio::test]
async fn test_cv_009_precommit_fault_rolls_back_and_retry_can_create() {
    let case = CaptureCase::new();
    case.initialize().await;
    let baseline = case.row_counts();
    let args = capture_args(REQUEST);
    let source = format!("print('before rollback: café')\n{CREATE}");
    let report = case
        .execute(
            &source,
            &args,
            Some(ExecutionFault::BeforeCommit {
                request_id: REQUEST,
            }),
            FixtureLimits::default(),
        )
        .await;
    assert_rust_failure(
        &report,
        ExecutionFailureStatus::NotCommitted,
        "before rollback: café\n",
    );
    assert!(report.receipts.is_empty());
    assert!(report.unresolved_request_ids.is_empty());
    assert_eq!(case.row_counts(), baseline, "rollback left durable rows");
    assert_domain_error(
        &case.receipt(ACTOR, "read,work", REQUEST).await,
        "NOT_FOUND",
    );
    assert!(
        case.events().await.is_empty(),
        "rollback left a semantic event"
    );

    let retried = completed(case.example(ACTOR, "read,work", &args, false).await);
    let receipt = assert_created(&retried["value"], REQUEST);
    let committed = &retried["value"]["value"];
    let exact = completed(case.script(ACTOR, "read", EXACT, &committed["ref"]).await);
    assert_read(
        &exact["value"],
        &json!({"ref": committed["ref"], "item": committed["item"]}),
    );
    let events = case.events().await;
    let [event] = events.as_slice() else {
        panic!("expected one creation event after retry, got {events:?}");
    };
    assert_observation_event(event, &committed["ref"], receipt, "create");
}

#[tokio::test]
async fn test_cv_009_reply_loss_reports_unknown_and_recovers_only_the_original() {
    let case = CaptureCase::new();
    case.initialize().await;
    let source = r#"
import ctx
first = ctx.create_item(
    kind="observation", title="Earlier capture", body="Known evidence",
    fields={}, request_id="earlier",
)
print("earlier commit returned")
ctx.create_item(
    kind="observation", title=args["title"], body=args["captured_text"],
    fields=args["provenance"], request_id=args["request_id"],
)
print("lost reply returned")
"#;
    let args = capture_args(REQUEST);
    let report = case
        .execute(
            source,
            &args,
            Some(ExecutionFault::AfterCommitBeforeReply {
                request_id: REQUEST,
            }),
            FixtureLimits::default(),
        )
        .await;
    assert_rust_failure(
        &report,
        ExecutionFailureStatus::Unknown,
        "earlier commit returned\n",
    );
    assert_eq!(report.unresolved_request_ids, [REQUEST]);
    let [earlier] = report.receipts.as_slice() else {
        panic!(
            "expected one confirmed mutation receipt, got {:?}",
            report.receipts
        );
    };
    assert_confirmed_receipt(earlier, "earlier");
    let known = case.receipt(ACTOR, "read,work", "earlier").await;
    assert_eq!(
        known["value"]["receipt"]["commit_seq"].as_u64(),
        earlier.commit_seq
    );

    let missing = case.receipt("other-agent", "read,work", REQUEST).await;
    assert_domain_error(&missing, "NOT_FOUND");
    let original = case.receipt(ACTOR, "read,work", REQUEST).await;
    assert_eq!(original["ok"].as_bool(), Some(true));
    let stored = &original["value"];
    let stored_receipt = &stored["receipt"];
    assert_eq!(stored_receipt["operation"], "create_item");
    assert_eq!(stored_receipt["request_id"], REQUEST);
    assert_eq!(stored_receipt["replayed"].as_bool(), Some(false));
    assert!(stored_receipt["commit_seq"].as_u64().unwrap() > earlier.commit_seq.unwrap());
    assert_eq!(stored["value"]["item"]["body"], BODY);

    let mut different = args.clone();
    different["title"] = json!("A different capture");
    let wrong = completed(case.example(ACTOR, "read,work", &different, false).await);
    assert_domain_error(&wrong["value"], "IDEMPOTENCY_CONFLICT");
    let before_replay = case.row_counts();
    let retried = completed(case.example(ACTOR, "read,work", &args, false).await);
    assert_replay(&retried["value"], stored);
    assert_eq!(case.row_counts(), before_replay);

    for original in [&known["value"], stored] {
        let value = &original["value"];
        let exact = completed(case.script(ACTOR, "read", EXACT, &value["ref"]).await);
        assert_read(
            &exact["value"],
            &json!({"ref": value["ref"], "item": value["item"]}),
        );
    }
}

#[tokio::test]
async fn test_cv_009_later_guest_error_preserves_earlier_commit_and_cli_report() {
    let case = CaptureCase::new();
    case.initialize().await;
    let source =
        format!("{CREATE}\nprint('confirmed café')\nraise ValueError('later guest failure')");
    let error = failed(
        case.script(ACTOR, "read,work", &source, &capture_args(REQUEST))
            .await,
        "failed",
    );
    assert_eq!(error["prints"], "confirmed café\n");
    assert_empty_array(&error["unresolved_request_ids"]);

    let committed = case.receipt(ACTOR, "read,work", REQUEST).await;
    assert_eq!(committed["ok"].as_bool(), Some(true));
    let stored = &committed["value"];
    assert_eq!(error["receipts"], json!([stored["receipt"]]));
    let value = &stored["value"];
    assert_eq!(value["item"]["body"], BODY);
    let exact = completed(case.script(ACTOR, "read", EXACT, &value["ref"]).await);
    assert_read(
        &exact["value"],
        &json!({"ref": value["ref"], "item": value["item"]}),
    );
}

#[tokio::test]
async fn test_cv_009_print_budget_failure_retains_earlier_output_and_receipt() {
    let case = CaptureCase::new();
    case.initialize().await;
    let source = format!("print('é')\n{CREATE}\nprint('x' * 1024)\n42");
    let report = case
        .execute(
            &source,
            &capture_args(REQUEST),
            None,
            FixtureLimits {
                max_print_bytes: 3,
                ..FixtureLimits::default()
            },
        )
        .await;
    assert_rust_failure(&report, ExecutionFailureStatus::Failed, "é\n");
    assert!(report.unresolved_request_ids.is_empty());
    let [receipt] = report.receipts.as_slice() else {
        panic!(
            "expected the receipt before the output budget failure, got {:?}",
            report.receipts
        );
    };
    assert_confirmed_receipt(receipt, REQUEST);
    let stored = case.receipt(ACTOR, "read,work", REQUEST).await;
    assert_eq!(
        stored["value"]["receipt"]["commit_seq"].as_u64(),
        receipt.commit_seq
    );
}

fn capture_args(request_id: &str) -> Value {
    json!({
        "title": TITLE,
        "captured_text": BODY,
        "request_id": request_id,
        "provenance": {"observed_at": OBSERVED_AT},
    })
}

fn completed(output: Output) -> Value {
    assert!(output.status.success(), "cv exec failed: {output:?}");
    let result = execution_json(&output);
    assert_eq!(result["status"], "completed", "{result}");
    assert!(result.get("value").is_some(), "{result}");
    result
}

fn failed(output: Output, status: &str) -> Value {
    assert!(
        !output.status.success(),
        "cv exec unexpectedly succeeded: {output:?}"
    );
    let result = execution_json(&output);
    assert_eq!(result["status"], status, "{result}");
    assert_nonempty_string(&result["error"]["code"]);
    assert_nonempty_string(&result["error"]["message"]);
    result
}

fn execution_json(output: &Output) -> Value {
    let report: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!("expected structured execution report: {error}; {output:?}")
    });
    assert_nonempty_string(&report["execution_id"]);
    assert!(report["prints"].is_string(), "{report}");
    assert!(report["receipts"].is_array(), "{report}");
    assert!(report["unresolved_request_ids"].is_array(), "{report}");
    report
}

fn assert_nonempty_string(value: &Value) {
    assert!(value.as_str().is_some_and(|s| !s.is_empty()), "{value}");
}

fn assert_empty_array(value: &Value) {
    assert_eq!(value.as_array().map(Vec::len), Some(0), "{value}");
}

fn assert_created<'a>(envelope: &'a Value, request_id: &str) -> &'a Value {
    assert_eq!(envelope["ok"].as_bool(), Some(true), "{envelope}");
    assert_eq!(envelope["value"]["created"].as_bool(), Some(true));
    assert_eq!(envelope["value"]["matched_by"], "new");
    let receipt = &envelope["receipt"];
    assert_eq!(receipt["request_id"], request_id);
    assert_eq!(receipt["operation"], "create_item");
    assert_eq!(receipt["replayed"].as_bool(), Some(false));
    assert_eq!(receipt["changed"].as_bool(), Some(true));
    assert!(receipt["commit_seq"].as_u64().is_some_and(|seq| seq > 0));
    receipt
}

fn assert_replay(replay: &Value, original: &Value) {
    assert_eq!(replay["ok"].as_bool(), Some(true), "{replay}");
    assert_eq!(replay["value"], original["value"]);
    let mut expected_receipt = original["receipt"].clone();
    expected_receipt["replayed"] = json!(true);
    assert_eq!(replay["receipt"], expected_receipt);
}

fn assert_read(envelope: &Value, expected: &Value) {
    assert_eq!(envelope["ok"].as_bool(), Some(true), "{envelope}");
    assert_eq!(envelope.get("receipt"), Some(&Value::Null));
    assert_eq!(&envelope["value"], expected);
}

fn assert_observation_event(event: &Value, reference: &Value, receipt: &Value, change: &str) {
    assert_eq!(event["seq"], receipt["commit_seq"]);
    assert_eq!(event["subject_type"], "item");
    assert_eq!(event["kind"], "observation");
    assert_eq!(event["id"], reference["id"]);
    assert_eq!(event["revision"], reference["revision"]);
    assert_eq!(event["change"], change);
}

fn assert_domain_error(envelope: &Value, code: &str) {
    assert_eq!(envelope["ok"].as_bool(), Some(false), "{envelope}");
    assert_eq!(envelope.get("receipt"), Some(&Value::Null));
    assert_eq!(envelope["error"]["code"], code, "{envelope}");
    assert_nonempty_string(&envelope["error"]["message"]);
    assert_eq!(envelope["error"]["retryable"].as_bool(), Some(false));
    assert!(envelope["error"]["details"].is_object(), "{envelope}");
}

fn assert_rust_failure(report: &ExecutionReport, status: ExecutionFailureStatus, prints: &str) {
    let error = report.outcome.as_ref().expect_err("execution must stop");
    assert_eq!(error.status, status, "{report:?}");
    assert!(!report.execution_id.is_empty());
    assert_eq!(report.prints, prints);
}

fn assert_confirmed_receipt(receipt: &MutationReceipt, request_id: &str) {
    assert_eq!(receipt.request_id, request_id);
    assert_eq!(receipt.operation, "create_item");
    assert!(!receipt.replayed);
    assert!(receipt.changed);
    assert!(receipt.commit_seq.is_some_and(|seq| seq > 0));
}

struct CaptureCase {
    root: PathBuf,
    vault: PathBuf,
    worker: PathBuf,
    next_file: AtomicUsize,
}

impl CaptureCase {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            env::temp_dir().join(format!("cv-capture-{}-{timestamp}-{unique}", process::id()));
        fs::create_dir(&root).expect("create capture eval directory");
        Self {
            vault: root.join("capture vault"),
            root,
            worker: matching_worker(),
            next_file: AtomicUsize::new(0),
        }
    }

    async fn initialize(&self) -> Value {
        self.administration("init").await
    }

    async fn info(&self) -> Value {
        self.administration("info").await
    }

    async fn administration(&self, command: &str) -> Value {
        let output = run(Command::new(env!("CARGO_BIN_EXE_cv"))
            .arg(command)
            .arg("--vault")
            .arg(&self.vault))
        .await;
        assert!(output.status.success(), "cv {command} failed: {output:?}");
        serde_json::from_slice(&output.stdout).expect("vault metadata")
    }

    async fn example(
        &self,
        actor: &str,
        grants: &str,
        args: &Value,
        explicit_worker: bool,
    ) -> Output {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../handoff/examples/capture.py");
        let mut command = self.command(actor, grants, &path, args);
        if explicit_worker {
            command
                .env("MONTY_BINARY", self.root.join("missing-worker"))
                .arg("--worker")
                .arg(&self.worker);
        }
        run(&mut command).await
    }

    async fn script(&self, actor: &str, grants: &str, source: &str, args: &Value) -> Output {
        let path = self.write_file("py", source);
        run(&mut self.command(actor, grants, &path, args)).await
    }

    fn command(&self, actor: &str, grants: &str, file: &Path, args: &Value) -> Command {
        let args_file = self.write_file("json", serde_json::to_vec(args).unwrap());
        self.command_with_args_file(actor, grants, file, &args_file)
    }

    fn command_with_args_file(
        &self,
        actor: &str,
        grants: &str,
        file: &Path,
        args_file: &Path,
    ) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cv"));
        command
            .env("MONTY_BINARY", &self.worker)
            .arg("exec")
            .arg("--vault")
            .arg(&self.vault)
            .arg("--actor")
            .arg(actor)
            .arg("--allow")
            .arg(grants)
            .arg("--file")
            .arg(file)
            .arg("--args")
            .arg(args_file);
        command
    }

    fn write_file(&self, extension: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        let sequence = self.next_file.fetch_add(1, Ordering::Relaxed);
        let path = self.root.join(format!("input-{sequence}.{extension}"));
        fs::write(&path, contents).expect("write execution input");
        path
    }

    async fn receipt(&self, actor: &str, grants: &str, request_id: &str) -> Value {
        let output = self
            .script(actor, grants, RECEIPT, &json!({"request_id": request_id}))
            .await;
        completed(output)["value"].clone()
    }

    async fn events(&self) -> Vec<Value> {
        let report = completed(self.script(ACTOR, "read", CHANGES, &Value::Null).await);
        let envelope = &report["value"];
        assert_eq!(envelope["ok"].as_bool(), Some(true), "{envelope}");
        assert_eq!(envelope.get("receipt"), Some(&Value::Null));
        assert_empty_array(&report["receipts"]);
        envelope["value"]["items"]
            .as_array()
            .expect("semantic events on the first changes page")
            .clone()
    }

    async fn execute(
        &self,
        source: &str,
        args: &Value,
        fault: Option<ExecutionFault<'_>>,
        limits: FixtureLimits,
    ) -> ExecutionReport {
        let mut store = VaultStore::open(&self.vault).expect("open initialized vault");
        timeout(
            PROCESS_BUDGET,
            store.execute(
                &self.worker,
                source,
                args,
                ExecutionOptions {
                    actor: ACTOR,
                    grants: &[VaultGrant::Read, VaultGrant::Work],
                    limits,
                    fault,
                },
            ),
        )
        .await
        .expect("bounded Rust execution")
    }

    fn seed_version_two(&self) {
        fs::create_dir(&self.vault).unwrap();
        // The current Rust API cannot create a previous-version vault.
        let db = Connection::open(self.vault.join(DATABASE_FILE)).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             BEGIN IMMEDIATE;
             PRAGMA application_id = 0x43564c54;
             PRAGMA user_version = 2;
             CREATE TABLE vault_metadata (
                 singleton INTEGER PRIMARY KEY,
                 vault_id TEXT NOT NULL,
                 instance_epoch TEXT NOT NULL
             );
             CREATE TRIGGER vault_metadata_singleton_insert
                 AFTER INSERT ON vault_metadata WHEN NEW.singleton <> 1
                 BEGIN SELECT RAISE(ABORT, 'vault metadata key must be 1'); END;
             CREATE TRIGGER vault_metadata_singleton_update
                 AFTER UPDATE ON vault_metadata WHEN NEW.singleton <> 1
                 BEGIN SELECT RAISE(ABORT, 'vault metadata key must be 1'); END;
             INSERT INTO vault_metadata VALUES (1, 'v2-vault', 'v2-epoch');
             CREATE TABLE prior_evidence (body BLOB NOT NULL);
             INSERT INTO prior_evidence VALUES (X'7072696f722065766964656e636500ff');
             COMMIT;",
        )
        .unwrap();
    }

    fn database(&self) -> Connection {
        Connection::open_with_flags(
            self.vault.join(DATABASE_FILE),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .expect("inspect persisted vault database")
    }

    fn row_counts(&self) -> Vec<(String, i64)> {
        // The rollback and replay checks cover persisted rows without knowing private table names.
        let db = self.database();
        db.prepare(
            r#"SELECT name, printf('SELECT count(*) FROM "%w"', name)
               FROM sqlite_schema WHERE type = 'table' ORDER BY name"#,
        )
        .unwrap()
        .query_map([], |row| {
            let name: String = row.get(0)?;
            let count_sql: String = row.get(1)?;
            let count = db.query_row(&count_sql, [], |row| row.get(0))?;
            Ok((name, count))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
    }
}

impl Drop for CaptureCase {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

async fn run(command: &mut Command) -> Output {
    timeout(PROCESS_BUDGET, command.kill_on_drop(true).output())
        .await
        .expect("cv command exceeded its test budget")
        .expect("start cv command")
}

fn matching_worker() -> PathBuf {
    let worker = env::var_os("MONTY_BINARY")
        .map(PathBuf::from)
        .or_else(|| {
            let executable = format!("monty{}", env::consts::EXE_SUFFIX);
            env::var_os("PATH").and_then(|path| {
                env::split_paths(&path)
                    .map(|directory| directory.join(&executable))
                    .find(|candidate| candidate.is_file())
            })
        })
        .expect("set MONTY_BINARY or put Monty on PATH");
    std::path::absolute(worker).expect("resolve worker path")
}
