use std::cell::Cell;
use std::sync::{Barrier, Mutex, mpsc};
use std::thread;
use std::time::Instant;

use super::*;

fn commit(operation: &'static str, request_id: &str, replayed: bool) -> CommitReceipt {
    CommitReceipt {
        operation,
        request_id: request_id.into(),
        replayed,
    }
}

#[test]
fn test_vlt_021_concurrent_identical_requests_report_one_original_commit() {
    let root = TestDirectory::new();
    let first = Vault::initialize(&root.0).unwrap();
    let second = Vault::open(&root.0).unwrap();
    let args = capture("shared-capture");
    let start = Barrier::new(2);

    let run = |vault: &Vault| {
        let receipts = Mutex::new(Vec::new());
        let observe = |receipt| receipts.lock().unwrap().push(receipt);
        let selected = vault.session(WORKER, Mode::Work);
        let invocation =
            selected.with_invocation(Instant::now() + Duration::from_secs(5), &observe);
        start.wait();
        let result = invocation.add_observation(args.clone()).unwrap();
        (result, receipts.into_inner().unwrap())
    };
    let ((left, left_receipts), (right, right_receipts)) = thread::scope(|scope| {
        let first = scope.spawn(|| run(&first));
        let second = run(&second);
        (first.join().unwrap(), second)
    });

    assert_eq!(left, right);
    assert!(left.created);
    assert_receipt(
        &second.session(WORKER, Mode::Read),
        &args.request_id,
        WORKER,
        "add_observation",
        &left,
    );
    assert_eq!(left_receipts.len(), 1, "{left_receipts:?}");
    assert_eq!(right_receipts.len(), 1, "{right_receipts:?}");
    let mut outcomes = [left_receipts[0].clone(), right_receipts[0].clone()];
    outcomes.sort_by_key(|receipt| receipt.replayed);
    assert_eq!(
        outcomes,
        [
            commit("add_observation", &args.request_id, false),
            commit("add_observation", &args.request_id, true),
        ],
    );
}

#[test]
fn test_vlt_021_observer_sees_durable_results_and_only_top_level_successes() {
    let root = TestDirectory::new();
    let path = root.create_subdirectory("selected");
    let vault = Vault::initialize(&path).unwrap();
    let opened = Vault::open(&path).unwrap();
    let reader = opened.session(WORKER, Mode::Read);
    let foreign = Vault::initialize(&root.create_subdirectory("foreign")).unwrap();
    let args = capture("initial-capture");
    foreign
        .session(WORKER, Mode::Work)
        .add_observation(AddObservation {
            body: "Different evidence for the same request key.".into(),
            ..args.clone()
        })
        .unwrap();

    let observed = Mutex::new(Vec::new());
    let observe = |receipt: CommitReceipt| {
        // A separate connection must see the receipt as soon as it is published.
        let stored = reader
            .get_request_receipt(&receipt.request_id)
            .unwrap()
            .expect("observer called after the receipt became durable");
        assert_eq!(stored.actor, WORKER);
        assert_eq!(stored.operation, receipt.operation);
        observed.lock().unwrap().push((receipt, stored));
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    let selected = vault.session(WORKER, Mode::Work);
    let invocation = selected.with_invocation(deadline, &observe);
    let original = invocation.add_observation(args.clone()).unwrap();
    assert_eq!(original.item.created_by, WORKER);
    assert_eq!(original.item.body, args.body);
    // The consumer has the receipt before it begins converting the typed result.
    {
        let observed = observed.lock().unwrap();
        let [(receipt, stored)] = observed.as_slice() else {
            panic!("expected a receipt before converting the result, got {observed:?}");
        };
        assert_eq!(receipt, &commit("add_observation", &args.request_id, false));
        assert_eq!(decode::<ObservationResult>(stored.result.clone()), original);
    }

    let batch = json!({
        "request_id": "review-evidence",
        "commands": [
            {"op": "add_observation", "as": "followup", "args": capture_fields("followup")},
            {"op": "set_observation_state", "args": {
                "item_id": original.item.id, "expected_revision": original.item.revision,
                "state": "archived"
            }}
        ]
    });
    let mut failed_batch = batch.clone();
    failed_batch["request_id"] = json!("stale-review");
    failed_batch["commands"][1]["args"]["expected_revision"] = json!(original.item.revision + 1);
    assert_revision_conflict(
        invocation.apply_batch(failed_batch),
        &original.item.id,
        original.item.revision + 1,
        original.item.revision,
    );
    assert_no_receipt(&invocation, "stale-review");
    let reviewed = invocation.apply_batch(batch.clone()).unwrap();
    assert!(decode::<ObservationResult>(reviewed.aliases["followup"].clone()).created);
    let current = invocation.read_item(&original.item.id, None).unwrap();
    assert_eq!(current.state, ObservationState::Archived);
    let recaptured = invocation
        .add_observation(AddObservation {
            request_id: "recapture".into(),
            ..args.clone()
        })
        .unwrap();
    assert!(!recaptured.created);
    assert_eq!(recaptured.item.id, original.item.id);
    assert_eq!(invocation.add_observation(args.clone()).unwrap(), original);
    assert_eq!(invocation.apply_batch(batch).unwrap(), reviewed);
    assert!(matches!(
        invocation.add_observation(AddObservation {
            title: "Changed request".into(),
            ..args.clone()
        }),
        Err(VaultError::IdempotencyConflict { request_id }) if request_id == args.request_id
    ));

    let read_only = reader.with_invocation(deadline, &observe);
    assert!(matches!(
        read_only.add_observation(args.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "add_observation"
        })
    ));
    assert_eq!(
        read_only.read_item(&original.item.id, None).unwrap(),
        current
    );
    let observed = observed.into_inner().unwrap();
    assert_eq!(
        observed
            .iter()
            .map(|(receipt, _)| receipt.clone())
            .collect::<Vec<_>>(),
        [
            commit("add_observation", &args.request_id, false),
            commit("apply_batch", "review-evidence", false),
            commit("add_observation", "recapture", false),
            commit("add_observation", &args.request_id, true),
            commit("apply_batch", "review-evidence", true),
        ],
    );
    assert_eq!(observed[0].1, observed[3].1);
    assert_eq!(observed[1].1, observed[4].1);
    assert_eq!(
        decode::<BatchResult>(observed[1].1.result.clone()),
        reviewed
    );
}

#[test]
fn test_vlt_022_expiry_prevents_commit_and_a_fresh_invocation_can_retry() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let reopened = Vault::open(&root.0).unwrap();
    let selected = vault.session(WORKER, Mode::Work);
    let reader = reopened.session(WORKER, Mode::Read);
    let initial = capture("saved-before-expiry");
    let observed = Mutex::new(Vec::new());
    let observe = |receipt| observed.lock().unwrap().push(receipt);
    let deadline = Instant::now() + Duration::from_millis(300);
    let invocation = selected.with_invocation(deadline, &observe);
    let saved = invocation.add_observation(initial.clone()).unwrap();
    let before = feed(&reader);
    let batch = json!({
        "request_id": "save-and-acknowledge",
        "commands": [
            {"op": "add_observation", "args": capture_fields("later-evidence")},
            {"op": "checkpoint_consumer", "args": {
                "consumer_id": "planner", "cursor": before.through, "expected_cursor": null
            }}
        ]
    });
    let sampled = Cell::new(false);
    let timed_out = invocation.apply_batch_with_clock(batch.clone(), &|| {
        // The operation's wall clock runs after acquiring the writer lock.
        sampled.set(true);
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            thread::sleep(remaining);
        }
        at(0)
    });
    assert!(
        sampled.get(),
        "the invocation expired before acquiring the writer lock"
    );
    assert!(
        matches!(timed_out, Err(VaultError::DeadlineExceeded)),
        "expected the in-flight batch to expire, got {timed_out:?}",
    );

    let expired_claim = invocation
        .claim_next_task_with_clock(claim_args("expired-start", 60), &|| {
            panic!("an expired invocation must not begin a new mutation")
        });
    assert!(matches!(expired_claim, Err(VaultError::DeadlineExceeded)));
    assert_eq!(feed(&reader), before);
    assert_eq!(reader.get_consumer_checkpoint("planner").unwrap(), None);
    assert_no_receipt(&reader, "save-and-acknowledge");
    assert_no_receipt(&reader, "expired-start");
    assert_receipt(
        &reader,
        &initial.request_id,
        WORKER,
        "add_observation",
        &saved,
    );

    let next_observed = Mutex::new(Vec::new());
    let next_observer = |receipt| next_observed.lock().unwrap().push(receipt);
    let next = selected.with_invocation(Instant::now() + Duration::from_secs(5), &next_observer);
    assert!(next_observed.lock().unwrap().is_empty());
    let result = next.apply_batch(batch).unwrap();
    assert!(decode::<ObservationResult>(result.results[0].clone()).created);
    assert_eq!(
        reader.get_consumer_checkpoint("planner").unwrap(),
        Some(before.through)
    );
    assert_eq!(
        next_observed.into_inner().unwrap(),
        [commit("apply_batch", "save-and-acknowledge", false)],
    );
    assert_eq!(
        observed.into_inner().unwrap(),
        [commit("add_observation", &initial.request_id, false)],
    );
}

#[test]
fn test_vlt_022_lock_wait_uses_the_smaller_budget_and_preserves_ordinary_waits() {
    let root = TestDirectory::new();
    let holder = Vault::initialize(&root.0).unwrap();
    let configured_wait = Duration::from_millis(700);
    let contender = Vault::open_with_lock_wait(&root.0, configured_wait).unwrap();
    let short_wait = Vault::open_with_lock_wait(&root.0, Duration::from_millis(25)).unwrap();
    let selected = contender.session(WORKER, Mode::Work);
    let short_selected = short_wait.session(WORKER, Mode::Work);
    let before = feed(&selected);
    let observed = Mutex::new(Vec::new());
    let observe = |receipt| observed.lock().unwrap().push(receipt);
    let (held_tx, held_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();

    let (limited, limited_elapsed, busy, busy_elapsed, ordinary, ordinary_elapsed) =
        thread::scope(|scope| {
            let holder = scope.spawn(move || {
                holder
                    .session(OTHER, Mode::Work)
                    .claim_next_task_with_clock(claim_args("hold-writer", 60), &|| {
                        held_tx.send(()).unwrap();
                        let _ = release_rx.recv_timeout(Duration::from_secs(5));
                        at(0)
                    })
            });
            held_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("writer lock acquired");
            let start = Instant::now();
            let limited = selected
                .with_invocation(start + Duration::from_millis(60), &observe)
                .add_observation(capture("deadline-limited"));
            let limited_elapsed = start.elapsed();

            let start = Instant::now();
            let busy = short_selected
                .with_invocation(start + Duration::from_secs(3), &observe)
                .add_observation(capture("handle-limited"));
            let busy_elapsed = start.elapsed();

            let start = Instant::now();
            let ordinary = selected.add_observation(capture("ordinary"));
            let ordinary_elapsed = start.elapsed();
            let _ = release_tx.send(());
            assert!(holder.join().unwrap().unwrap().is_none());
            (
                limited,
                limited_elapsed,
                busy,
                busy_elapsed,
                ordinary,
                ordinary_elapsed,
            )
        });

    assert!(
        matches!(limited, Err(VaultError::DeadlineExceeded)),
        "invocation-limited after {limited_elapsed:?}: {limited:?}",
    );
    assert!(
        limited_elapsed < Duration::from_millis(400),
        "invocation waited {limited_elapsed:?} against a {configured_wait:?} handle budget",
    );
    assert!(
        matches!(busy, Err(VaultError::Busy)) && busy_elapsed < Duration::from_millis(400),
        "handle-limited after {busy_elapsed:?}: {busy:?}",
    );
    assert!(
        matches!(ordinary, Err(VaultError::Busy))
            && ordinary_elapsed >= Duration::from_millis(450)
            && ordinary_elapsed < Duration::from_secs(2),
        "ordinary write after {ordinary_elapsed:?}: {ordinary:?}",
    );
    assert!(observed.into_inner().unwrap().is_empty());
    assert_eq!(feed(&selected), before);
    for key in ["deadline-limited", "handle-limited", "ordinary"] {
        assert_no_receipt(&selected, key);
    }
}

#[test]
fn test_vlt_022_reads_stop_at_deadline_while_a_writer_holds_the_same_handle() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let (locked, ready) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let reader = vault.session("planner", Mode::Read);
    let entry = vault
        .session(WORKER, Mode::Work)
        .add_observation(capture("saved"))
        .unwrap();
    thread::scope(|threads| {
        let vault = &vault;
        let holder = threads.spawn(move || {
            vault
                .session(WORKER, Mode::Work)
                .claim_next_task_with_clock(claim_args("hold", 1), &|| {
                    locked.send(()).unwrap();
                    let _ = released.recv_timeout(Duration::from_secs(2));
                    at(0)
                })
                .unwrap();
        });
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        let start = Instant::now();
        let bound = reader.with_invocation(start + Duration::from_millis(40), &|_| {
            panic!("read reported a write")
        });
        let result = bound.changes(Changes::default());
        let elapsed = start.elapsed();
        let _ = release.send(());
        holder.join().unwrap();
        assert!(
            matches!(result, Err(VaultError::DeadlineExceeded)),
            "{result:?} after {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_millis(900),
            "read took {elapsed:?}"
        );
        assert!(matches!(
            bound.read_item(&entry.item.id, None),
            Err(VaultError::DeadlineExceeded)
        ));
        assert!(matches!(
            bound.get_receipt("saved"),
            Err(VaultError::DeadlineExceeded)
        ));
        assert_eq!(reader.read_item(&entry.item.id, None).unwrap(), entry.item);
    });
}

#[test]
fn test_vlt_022_eligibility_scan_observes_deadline_after_acquiring_connection() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let planner = vault.session(PLANNER, Mode::Work);
    let goal = planner.ensure_goal(goal_args("eligibility")).unwrap().item;
    let commands: Vec<_> = (0..75)
        .map(|ordinal| {
            json!({
                "op": "ensure_task",
                "args": {"goal_id": goal.id, "dedupe_key": ordinal.to_string(), "title": "Review",
                    "action": "Inspect the trace", "expected_result": "A diagnosis",
                    "required_capabilities": ["tracing"]}
            })
        })
        .collect();
    planner
        .apply_batch(json!({"commands":commands,"request_id":"queue"}))
        .unwrap();
    let deadline = Instant::now() + Duration::from_millis(20);
    let reader = planner.with_invocation(deadline, &|_| panic!("read reported a write"));
    let result = reader.peek_next_task_with_clock(PeekNextTask::default(), &|| {
        // Eligibility samples host time after it acquires the connection.
        thread::sleep(deadline.saturating_duration_since(Instant::now()));
        at(0)
    });
    assert!(
        matches!(result, Err(VaultError::DeadlineExceeded)),
        "{result:?}"
    );
    assert!(
        planner
            .peek_next_task(PeekNextTask {
                capabilities: Some(vec!["tracing".into()])
            })
            .unwrap()
            .is_some()
    );
}
