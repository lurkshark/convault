use std::env;
use std::path::PathBuf;
use std::process::Command;

use super::*;

#[test]
fn test_vlt_018_filtered_feed_scans_a_fixed_high_water_in_sequence_order() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let writer = vault.session(WORKER, Mode::Work);
    let independent = Vault::open(&root.0).unwrap();
    let reader = independent.session(PLANNER, Mode::Read);
    let start = feed(&reader).through;
    writer.ensure_goal(goal_args("nonmatching-goal")).unwrap();
    let early = writer.add_observation(capture("early")).unwrap().item;
    let latest_in_window = writer.add_observation(capture("in-window")).unwrap().item;

    let filter = Changes {
        after: Some(start.clone()),
        kinds: Some(vec![RecordKind::Observation]),
        limit: 1,
        ..Changes::default()
    };
    let first = reader.changes(filter.clone()).unwrap();
    assert!(first.changes.is_empty() && first.has_more);
    assert_ne!(first.next_cursor, start);
    assert_ne!(first.next_cursor, first.through);

    let newer = writer
        .add_observation(capture("later-window"))
        .unwrap()
        .item;
    let mut after = first.next_cursor;
    for (observation, more) in [(&early, true), (&latest_in_window, false)] {
        let page = reader
            .changes(Changes {
                after: Some(after),
                through: Some(first.through.clone()),
                ..filter.clone()
            })
            .unwrap();
        assert_eq!(page.through, first.through);
        assert_eq!(page.has_more, more);
        assert_eq!(
            page.changes,
            [Change {
                item_id: observation.id.clone(),
                kind: RecordKind::Observation,
                revision: observation.revision,
            }]
        );
        after = page.next_cursor;
    }
    assert_eq!(after, first.through);
    let next = reader
        .changes(Changes {
            after: Some(after),
            ..filter
        })
        .unwrap();
    assert!(!next.has_more);
    assert_eq!(
        next.changes,
        [Change {
            item_id: newer.id,
            kind: RecordKind::Observation,
            revision: newer.revision,
        }]
    );
}

#[test]
fn test_vlt_018_checkpoint_cas_is_explicit_feed_quiet_and_durable() {
    const FIXTURE: &str = "VAULT_CONTINUATION_CHECKPOINT_DIRECTORY";
    const POSITION: &str = "VAULT_CONTINUATION_EXPECTED_CURSOR";
    const CONSUMER: &str = "checkout-planner";
    if let Some(path) = env::var_os(FIXTURE) {
        let vault = Vault::open(&PathBuf::from(path)).unwrap();
        let reader = vault.session("fresh-reader", Mode::Read);
        assert_eq!(
            reader.get_consumer_checkpoint(CONSUMER).unwrap(),
            Some(env::var(POSITION).unwrap())
        );
        assert_eq!(
            reader
                .get_consumer_checkpoint("unrelated-consumer")
                .unwrap(),
            None
        );
        return;
    }

    let root = TestDirectory::new();
    let selected = root.create_subdirectory("selected");
    let foreign = Vault::initialize(&root.create_subdirectory("foreign")).unwrap();
    let vault = Vault::initialize(&selected).unwrap();
    let worker = vault.session(WORKER, Mode::Work);
    let reader = vault.session(OTHER, Mode::Read);
    worker.add_observation(capture("first-event")).unwrap();
    let first = feed(&reader).next_cursor;
    worker.add_observation(capture("second-event")).unwrap();
    let second = feed(&reader).next_cursor;
    assert_ne!(first, second);
    assert_eq!(reader.get_consumer_checkpoint(CONSUMER).unwrap(), None);
    assert_eq!(
        reader
            .get_consumer_checkpoint("unrelated-consumer")
            .unwrap(),
        None
    );
    let before = feed(&reader);

    let initial = CheckpointConsumer {
        consumer_id: CONSUMER.into(),
        cursor: first.clone(),
        expected_cursor: None,
        request_id: "ack-first".into(),
    };
    assert!(matches!(
        reader.checkpoint_consumer(initial.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "checkpoint_consumer"
        })
    ));
    let foreign_worker = foreign.session(WORKER, Mode::Work);
    foreign_worker
        .add_observation(capture("first-event"))
        .unwrap();
    let foreign_cursor = feed(&foreign_worker).next_cursor;
    assert_field(
        worker.changes(Changes {
            after: Some(foreign_cursor.clone()),
            ..Changes::default()
        }),
        "after",
    );
    assert_field(
        worker.checkpoint_consumer(CheckpointConsumer {
            cursor: foreign_cursor,
            ..initial.clone()
        }),
        "cursor",
    );
    // Corrupt the exposed epoch and sequence when the cursor uses the original text encoding.
    let incompatible = first.replace(
        vault.change_log_epoch().as_str(),
        foreign.change_log_epoch().as_str(),
    );
    let bad_epoch = if incompatible != first {
        incompatible
    } else {
        format!("{first}-wrong-epoch")
    };
    let bad_sequence = format!("{first}9999");
    for bad in [bad_epoch, bad_sequence, String::new()] {
        assert_field(
            worker.checkpoint_consumer(CheckpointConsumer {
                cursor: bad,
                ..initial.clone()
            }),
            "cursor",
        );
    }
    assert_no_receipt(&worker, "ack-first");
    assert_eq!(reader.get_consumer_checkpoint(CONSUMER).unwrap(), None);

    let acknowledged = worker.checkpoint_consumer(initial.clone()).unwrap();
    assert_eq!(acknowledged.cursor, first);
    let other_handle = Vault::open(&selected).unwrap();
    let competitor = other_handle.session(PLANNER, Mode::Work);
    let advance = CheckpointConsumer {
        cursor: second.clone(),
        request_id: "ack-second".into(),
        ..initial.clone()
    };
    let mismatch = competitor.checkpoint_consumer(advance.clone());
    assert!(
        matches!(
            &mismatch,
            Err(VaultError::CheckpointConflict { consumer_id, expected_cursor: None, current_cursor: Some(cursor) })
               if consumer_id == CONSUMER && cursor == &first
        ),
        "{mismatch:?}"
    );
    assert_no_receipt(&competitor, "ack-second");
    assert_eq!(
        competitor.get_consumer_checkpoint(CONSUMER).unwrap(),
        Some(first.clone())
    );
    let advanced = competitor
        .checkpoint_consumer(CheckpointConsumer {
            expected_cursor: Some(first.clone()),
            ..advance
        })
        .unwrap();
    assert_eq!(advanced.cursor, second);
    assert_field(
        competitor.checkpoint_consumer(CheckpointConsumer {
            cursor: first,
            expected_cursor: Some(second.clone()),
            request_id: "regress".into(),
            ..initial.clone()
        }),
        "cursor",
    );
    assert_no_receipt(&competitor, "regress");
    assert_eq!(worker.checkpoint_consumer(initial).unwrap(), acknowledged);
    assert_eq!(
        reader.get_consumer_checkpoint(CONSUMER).unwrap(),
        Some(second.clone())
    );
    assert_eq!(feed(&reader), before);

    let child = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "feed::test_vlt_018_checkpoint_cas_is_explicit_feed_quiet_and_durable",
        ])
        .env(FIXTURE, &selected)
        .env(POSITION, second)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "fresh checkpoint reader failed:\n{}{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}
