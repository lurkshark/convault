use std::cell::Cell;
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use super::*;

#[test]
fn test_vlt_020_independent_writer_respects_host_wait_budget() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let contender = Vault::open_with_lock_wait(&root.0, Duration::from_millis(35)).unwrap();
    let work = contender.session(WORKER, Mode::Work);
    let (_, task) = task_fixture(&work);
    let claim = work
        .claim_next_task_with_clock(claim_args("claim-to-complete", 60), &|| at(0))
        .unwrap()
        .unwrap();
    let before = feed(&work);
    let attempts = work.list_task_attempts(&task.id).unwrap();
    let args = complete_args(&claim, "contended-completion");
    let clock_sampled = Cell::new(false);
    let (held_tx, held_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();

    let (result, elapsed) = thread::scope(|scope| {
        let holder = scope.spawn(move || {
            vault.session(OTHER, Mode::Work).claim_next_task_with_clock(
                claim_args("hold-writer", 60),
                &|| {
                    held_tx.send(()).unwrap();
                    // Bound the hold even if the contender ignores its own budget.
                    let _ = release_rx.recv_timeout(Duration::from_secs(2));
                    at(0)
                },
            )
        });
        held_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("acquire the first writer lock");
        let start = Instant::now();
        let result = work.complete_task_with_clock(args.clone(), &|| {
            clock_sampled.set(true);
            at(10)
        });
        let elapsed = start.elapsed();
        let _ = release_tx.send(());
        assert!(holder.join().unwrap().unwrap().is_none());
        (result, elapsed)
    });

    assert!(
        matches!(&result, Err(VaultError::Busy)),
        "after {elapsed:?}: {result:?}"
    );
    // Allow scheduling overhead while still distinguishing this from the 2-second hold.
    assert!(elapsed < Duration::from_secs(1), "write waited {elapsed:?}");
    assert!(
        !clock_sampled.get(),
        "sampled the host clock before acquiring the writer lock"
    );
    assert_no_receipt(&work, &args.request_id);
    assert_eq!(feed(&work), before);
    assert_eq!(current(&work, &task.id), Record::Task(claim.task));
    assert_eq!(work.list_task_attempts(&task.id).unwrap(), attempts);
    let retry = work
        .complete_task_with_clock(args.clone(), &|| at(10))
        .unwrap();
    assert_eq!(retry.task.state, TaskState::Done);
    assert_receipt(&work, &args.request_id, WORKER, "complete_task", &retry);
}

#[test]
fn test_vlt_020_bounds_utf8_bodies_and_request_keys_across_mutations() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(WORKER, Mode::Work);
    let before = feed(&work);
    let max_body = "é".repeat(512 * 1024);
    let oversized = format!("{max_body}x");
    assert_field(
        work.add_observation(AddObservation {
            body: oversized.clone(),
            ..capture("bounded-body")
        }),
        "body",
    );
    let mut ingest = capture_fields("bounded-ingest");
    ingest["body"] = json!(oversized);
    ingest["episode_key"] = json!("body-limit");
    ingest["request_id"] = json!("bounded-ingest");
    assert_field(work.ingest_trigger(decode(ingest)), "body");
    assert_no_receipt(&work, "bounded-body");
    assert_no_receipt(&work, "bounded-ingest");

    let allowed_key = "r".repeat(128);
    let overlong_key = format!("{allowed_key}r");
    assert_field(work.add_observation(capture(&overlong_key)), "request_id");
    assert_field(
        work.ensure_goal(EnsureGoal {
            request_id: overlong_key,
            ..goal_args("oversized-request")
        }),
        "request_id",
    );
    assert_eq!(feed(&work), before);
    assert!(
        work.list_items(ListItems::default())
            .unwrap()
            .items
            .is_empty()
    );

    let capture = work
        .add_observation(AddObservation {
            body: max_body,
            request_id: allowed_key.clone(),
            ..capture("bounded-body")
        })
        .unwrap();
    assert_eq!(capture.item.body.len(), 1024 * 1024);
    assert_receipt(&work, &allowed_key, WORKER, "add_observation", &capture);
}
