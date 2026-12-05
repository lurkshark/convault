use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use runtime::{CommitStatus, ExecutionReport};
use vault::{Changes, ClaimNextTask, CommitReceipt, Mode, Vault};

use super::*;

const SAVE: &str = r#"
import context
context.add_observation(**args['fields'], request_id=args['key'])
"#;

fn receipt(operation: &'static str, request_id: &str, replayed: bool) -> CommitReceipt {
    CommitReceipt {
        operation,
        request_id: request_id.into(),
        replayed,
    }
}

fn report(
    runtime: &mut Runtime,
    session: &VaultSession<'_>,
    source: &str,
    args: Value,
    limits: Limits,
) -> ExecutionReport {
    runtime.execute_with_receipts(session, source, object(args), limits)
}

#[test]
fn test_run_006_reports_ordered_commits_even_when_guest_discards_results() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let mut runtime = Runtime::new().unwrap();
    let before_write = report(&mut runtime, &work, "1 / 0", json!({}), Limits::default());
    assert_eq!(before_write.result.unwrap_err().code, "GUEST_ERROR");
    assert_eq!(before_write.commit_status, CommitStatus::None);
    assert!(before_write.receipts.is_empty());

    let source = r#"
import context
context.add_observation(**args['fields'], request_id='z-capture')
context.ensure_goal(dedupe_key='retry', title='Verify retry', outcome='Safe retry',
    acceptance_criteria=['Pass the checkout test'], request_id='a-goal')
context.get_receipt('z-capture')
context.add_observation(**args['fields'], request_id='z-capture')
print('saved')
{'summary': 'done'}
"#;
    let args = json!({"fields": capture_fields("trace")});
    let first = report(&mut runtime, &work, source, args.clone(), Limits::default());
    let execution = first.result.expect("successful invocation");
    assert_eq!(execution.value, json!({"summary": "done"}));
    assert_eq!(execution.stdout, "saved\n");
    assert_eq!(first.commit_status, CommitStatus::Committed);
    assert_eq!(
        first.receipts,
        [
            receipt("add_observation", "z-capture", false),
            receipt("ensure_goal", "a-goal", false),
            receipt("add_observation", "z-capture", true),
        ]
    );
    let replay = report(&mut runtime, &work, source, args, Limits::default());
    assert_eq!(replay.result.unwrap().value, execution.value);
    assert_eq!(replay.commit_status, CommitStatus::Committed);
    assert_eq!(
        replay.receipts,
        [
            receipt("add_observation", "z-capture", true),
            receipt("ensure_goal", "a-goal", true),
            receipt("add_observation", "z-capture", true),
        ]
    );
    let read = report(
        &mut runtime,
        &work,
        "import context\ncontext.get_receipt('z-capture')",
        json!({}),
        Limits::default(),
    );
    assert_eq!(read.result.unwrap().value["request_id"], "z-capture");
    assert_eq!(read.commit_status, CommitStatus::None);
    assert!(read.receipts.is_empty());
}

fn assert_failure_after_capture(tail: &str, limits: Limits, code: &str, details: Value) {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let mut runtime = Runtime::new().unwrap();
    let source = format!("{SAVE}\nprint('committed')\n{tail}");
    let output = report(
        &mut runtime,
        &work,
        &source,
        json!({"fields": capture_fields("saved"), "key": "saved"}),
        limits,
    );
    let error = output.result.expect_err(tail);
    assert_eq!(error.code, code, "{tail}: {error:?}");
    for (field, expected) in details.as_object().unwrap() {
        assert_eq!(&error.details[field], expected, "{tail}");
    }
    assert!(error.stdout.starts_with("committed\n"), "{tail}");
    assert!(error.stdout.len() <= 256 * 1024, "{tail}");
    let reopened = Vault::open(&root.0.join("selected")).unwrap();
    let saved = reopened
        .session(ACTOR, Mode::Read)
        .get_receipt("saved")
        .unwrap()
        .expect("the first write committed");
    assert_eq!(saved.result.item.payload.source.object_id, "saved");
    assert_eq!(output.commit_status, CommitStatus::Partial, "{tail}");
    assert_eq!(
        output.receipts,
        [receipt("add_observation", "saved", false)]
    );
}

#[test]
fn test_run_006_preserves_commits_on_guest_failure() {
    assert_failure_after_capture("1 / 0", Limits::default(), "GUEST_ERROR", json!({}));
}

#[test]
fn test_run_006_preserves_commits_on_domain_failure() {
    assert_failure_after_capture(
        r#"
conflict = dict(args['fields'])
conflict['title'] = 'A conflicting title for the same request ID'
context.add_observation(**conflict, request_id='saved')
"#,
        Limits::default(),
        "IDEMPOTENCY_CONFLICT",
        json!({"request_id": "saved"}),
    );
}

#[test]
fn test_run_006_preserves_commits_on_host_call_exhaustion() {
    assert_failure_after_capture(
        "context.get_receipt('unused')",
        Limits {
            max_host_calls: 1,
            ..Limits::default()
        },
        "LIMIT_EXCEEDED",
        json!({"resource": "host_calls"}),
    );
}

#[test]
fn test_run_006_bounds_stdout_after_a_commit() {
    assert_failure_after_capture(
        "print('é' * 200000)",
        Limits::default(),
        "LIMIT_EXCEEDED",
        json!({"resource": "stdout"}),
    );
}

#[test]
fn test_run_006_preserves_commits_on_unsupported_results() {
    assert_failure_after_capture(
        "{'bad': {1: 'value'}}",
        Limits::default(),
        "RESULT_NOT_SERIALIZABLE",
        json!({}),
    );
}

#[test]
fn test_run_006_bounds_serialized_result_bytes_after_a_commit() {
    assert_failure_after_capture(
        r"'\n' * 150000",
        Limits::default(),
        "RESULT_TOO_LARGE",
        json!({}),
    );
}

#[test]
fn test_run_006_bounds_serialized_result_depth_after_a_commit() {
    assert_failure_after_capture(
        "result = None\nfor i in range(40):\n    result = [result]\nresult",
        Limits::default(),
        "RESULT_NOT_SERIALIZABLE",
        json!({}),
    );
}

#[test]
fn test_run_006_preserves_commits_on_guest_timeout() {
    assert_failure_after_capture(
        "total = 0\nfor i in range(100000000):\n    total += i\ntotal",
        Limits {
            max_guest_time: Duration::from_millis(400),
            ..Limits::default()
        },
        "LIMIT_EXCEEDED",
        json!({"resource": "time"}),
    );
}

#[test]
fn test_run_006_captures_a_commit_before_resuming_monty_with_the_host_result() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let goal = goal(&work);
    let planned = work
        .ensure_task(EnsureTask {
            goal_id: goal.id.clone(),
            dedupe_key: "large-action".into(),
            title: "Task with a large input transcript".into(),
            action: "x".repeat(3 * 1024 * 1024),
            expected_result: "An answer".into(),
            depends_on: None,
            required_capabilities: None,
            priority: 0,
            not_before: None,
            request_id: "seed-large".into(),
        })
        .unwrap()
        .item;
    let source = r#"
import context
context.ensure_task(goal_id=args['goal'], dedupe_key='large-action',
    title='short', action='short', expected_result='short', request_id='recover-large')
print('guest received the result')
None
"#;
    let mut runtime = Runtime::new().unwrap();
    let output = report(
        &mut runtime,
        &work,
        source,
        json!({"goal": goal.id}),
        Limits {
            max_memory_bytes: 2 * 1024 * 1024,
            ..Limits::default()
        },
    );
    let error = output
        .result
        .expect_err("the host result cannot fit in the guest budget");
    assert_eq!(error.code, "LIMIT_EXCEEDED");
    assert_eq!(error.details["resource"], "memory");
    assert!(
        error.stdout.is_empty(),
        "the guest never received the host result"
    );
    let stored = work.get_request_receipt("recover-large").unwrap().unwrap();
    assert_eq!(stored.result["item"]["id"], planned.id);
    assert_eq!(stored.result["created"], false);
    assert_eq!(output.commit_status, CommitStatus::Partial);
    assert_eq!(
        output.receipts,
        [receipt("ensure_task", "recover-large", false)]
    );
}

#[test]
fn test_run_006_checks_mutation_allowance_before_dispatch() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let mut runtime = Runtime::new().unwrap();
    let source = r#"
import context
seed = context.add_observation(**args['fields'], request_id='seed')
for i in range(127):
    context.add_observation(**args['fields'], request_id='seed')
context.add_observation(**args['blocked'], request_id='overflow')
"#;
    let output = report(
        &mut runtime,
        &work,
        source,
        json!({"fields": capture_fields("seed"), "blocked": capture_fields("overflow")}),
        Limits::default(),
    );
    let error = output
        .result
        .expect_err("129th mutation would exceed the count allowance");
    assert_eq!(error.code, "LIMIT_EXCEEDED");
    assert_eq!(error.details["resource"], "mutations");
    assert_eq!(output.commit_status, CommitStatus::Partial);
    assert_eq!(output.receipts.len(), 128);
    assert_eq!(
        output.receipts[0],
        receipt("add_observation", "seed", false)
    );
    assert!(
        output.receipts[1..]
            .iter()
            .all(|entry| *entry == receipt("add_observation", "seed", true))
    );
    assert!(work.get_receipt("overflow").unwrap().is_none());
    let feed = work.changes(Changes::default()).unwrap();
    assert_eq!(feed.changes.len(), 1);

    let recovered = report(
        &mut runtime,
        &work,
        SAVE,
        json!({
            "fields": capture_fields("overflow"), "key": "overflow",
        }),
        Limits::default(),
    );
    assert_eq!(recovered.result.unwrap().value["created"], true);
    assert_eq!(
        recovered.receipts,
        [receipt("add_observation", "overflow", false)]
    );
}

#[test]
fn test_run_006_reserves_receipt_bytes_before_writing_escaped_request_ids() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let mut runtime = Runtime::new().unwrap();
    let source = r#"
import context
for i in range(128):
    context.add_observation(**args['fields'], request_id=str(i) + args['padding'])
"#;
    // Each control character turns into a six-byte escape in compact JSON.
    let padding = "\u{0001}".repeat(120);
    let output = report(
        &mut runtime,
        &work,
        source,
        json!({"fields": capture_fields("same-observation"), "padding": padding}),
        Limits::default(),
    );
    let error = output
        .result
        .expect_err("128 escaped references cannot fit the control allowance");
    assert_eq!(error.code, "LIMIT_EXCEEDED");
    assert_eq!(error.details["resource"], "receipts");
    assert_eq!(output.commit_status, CommitStatus::Partial);
    let recorded = output.receipts.len();
    assert!((1..128).contains(&recorded), "{recorded} receipts");
    for (index, entry) in output.receipts.iter().enumerate() {
        assert_eq!(
            *entry,
            receipt("add_observation", &format!("{index}{padding}"), false)
        );
        assert!(work.get_receipt(&entry.request_id).unwrap().is_some());
    }
    for index in recorded..128 {
        assert!(
            work.get_receipt(&format!("{index}{padding}"))
                .unwrap()
                .is_none()
        );
    }
}

#[test]
fn test_run_006_wall_deadline_includes_sqlite_lock_wait() {
    let root = TestDirectory::new();
    let holder = root.vault("selected");
    let path = root.0.join("selected");
    let deadline_limited = Vault::open_with_lock_wait(&path, Duration::from_secs(2)).unwrap();
    let handle_limited = Vault::open_with_lock_wait(&path, Duration::from_millis(35)).unwrap();
    let selected = deadline_limited.session(ACTOR, Mode::Work);
    let quick = handle_limited.session(ACTOR, Mode::Work);
    let before = selected.changes(Changes::default()).unwrap();
    let (held_tx, held_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let mut runtime = Runtime::new().unwrap();

    let (timed_out, elapsed, busy) = thread::scope(|scope| {
        let holder = scope.spawn(move || {
            let held = holder
                .session("locker", Mode::Work)
                .claim_next_task_with_clock(
                    ClaimNextTask {
                        capabilities: None,
                        lease_seconds: 60,
                        request_id: "hold".into(),
                    },
                    &|| {
                        held_tx.send(()).unwrap();
                        let _ = release_rx.recv_timeout(Duration::from_secs(5));
                        UNIX_EPOCH + Duration::from_secs(1_700_000_000)
                    },
                );
            assert!(held.unwrap().is_none());
        });
        held_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("writer lock held");
        let start = Instant::now();
        let timed_out = report(
            &mut runtime,
            &selected,
            SAVE,
            json!({
                "fields": capture_fields("deadline"), "key": "deadline",
            }),
            Limits {
                max_guest_time: Duration::from_millis(250),
                ..Limits::default()
            },
        );
        let elapsed = start.elapsed();
        let busy = report(
            &mut runtime,
            &quick,
            SAVE,
            json!({
                "fields": capture_fields("busy"), "key": "busy",
            }),
            Limits::default(),
        );
        release_tx.send(()).unwrap();
        holder.join().unwrap();
        (timed_out, elapsed, busy)
    });

    let timeout = timed_out.result.expect_err("writer deadline expired");
    assert!(
        elapsed < Duration::from_secs(1),
        "250 ms invocation waited {elapsed:?}: {timeout:?}"
    );
    assert_eq!(timeout.code, "LIMIT_EXCEEDED");
    assert_eq!(timeout.details["resource"], "time");
    assert_eq!(timed_out.commit_status, CommitStatus::None);
    assert!(timed_out.receipts.is_empty());
    assert_eq!(
        busy.result
            .expect_err("configured vault wait expired first")
            .code,
        "BUSY"
    );
    assert_eq!(busy.commit_status, CommitStatus::None);
    assert!(busy.receipts.is_empty());
    assert_eq!(selected.changes(Changes::default()).unwrap(), before);
    for key in ["deadline", "busy"] {
        assert!(selected.get_receipt(key).unwrap().is_none(), "{key}");
    }
    let retried = report(
        &mut runtime,
        &selected,
        SAVE,
        json!({
            "fields": capture_fields("deadline"), "key": "deadline",
        }),
        Limits::default(),
    );
    assert_eq!(retried.result.unwrap().value["created"], true);
    assert_eq!(
        retried.receipts,
        [receipt("add_observation", "deadline", false)]
    );
}

#[test]
fn test_run_006_reader_sharing_a_handle_returns_before_the_writer_releases_it() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let reader = vault.session(ACTOR, Mode::Read);
    let mut runtime = Runtime::new().unwrap();
    let (held_tx, held_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let vault = &vault;
    thread::scope(|threads| {
        let holder = threads.spawn(move || {
            vault
                .session("locker", Mode::Work)
                .claim_next_task_with_clock(
                    ClaimNextTask {
                        capabilities: None,
                        lease_seconds: 2,
                        request_id: "hold".into(),
                    },
                    &|| {
                        held_tx.send(()).unwrap();
                        let _ = release_rx.recv_timeout(Duration::from_secs(2));
                        UNIX_EPOCH + Duration::from_secs(1_700_000_000)
                    },
                )
                .unwrap();
        });
        held_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let start = Instant::now();
        let output = report(
            &mut runtime,
            &reader,
            "import context\ncontext.changes()",
            json!({}),
            Limits {
                max_guest_time: Duration::from_millis(200),
                ..Limits::default()
            },
        );
        let elapsed = start.elapsed();
        let _ = release_tx.send(());
        holder.join().unwrap();
        assert!(
            elapsed < Duration::from_secs(1),
            "reader waited {elapsed:?}"
        );
        let error = output.result.unwrap_err();
        assert_eq!(error.code, "LIMIT_EXCEEDED");
        assert_eq!(error.details["resource"], "time");
        assert!(output.receipts.is_empty());
        assert_eq!(output.commit_status, CommitStatus::None);
    });
}
