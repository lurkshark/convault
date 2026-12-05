use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Barrier;
use std::thread;

use serde_json::json;
use vault::{
    AddObservation, Mode, ObservationResult, ObservationState, RecordKind, Vault, VaultError,
};

mod support;
use support::TestDirectory;

const ACTOR: &str = "process:planner";
const BODY: &str = "Checkout retry: café returned no response.\r\n  at payment gateway\n";
const BODY_HASH: &str = "255c865033a2049e5539029af8a58f1b2a148fab613a0822fd13dbc13316045e";
const VERSION: &str = "event-456";

fn capture(request_id: &str) -> AddObservation {
    serde_json::from_value(json!({
        "body": BODY,
        "title": "Checkout retry",
        "source": {
            "service": "sentry",
            "namespace": "acme/payments",
            "object_type": "issue",
            "object_id": "CHECKOUT-42"
        },
        "request_id": request_id
    }))
    .expect("construct observation with contract defaults")
}

fn versioned_capture(request_id: &str) -> AddObservation {
    AddObservation {
        source_version: Some(VERSION.into()),
        capture_selector: "event-summary".into(),
        ..capture(request_id)
    }
}

fn assert_utc(timestamp: &str) {
    let local = timestamp
        .strip_suffix(['Z', 'z'])
        .or_else(|| timestamp.strip_suffix("+00:00"))
        .expect("timestamp uses UTC");
    let (date, time) = local
        .split_once(['T', 't'])
        .expect("timestamp has date and time");
    let (seconds, fraction) = time.split_once('.').unwrap_or((time, "0"));
    for (value, separator, widths) in [(date, '-', [4, 2, 2]), (seconds, ':', [2, 2, 2])] {
        let parts: Vec<&str> = value.split(separator).collect();
        assert_eq!(parts.len(), widths.len(), "{timestamp}");
        for (part, width) in parts.into_iter().zip(widths) {
            assert_eq!(part.len(), width, "{timestamp}");
            assert!(
                part.bytes().all(|byte| byte.is_ascii_digit()),
                "{timestamp}"
            );
        }
    }
    assert!(!fraction.is_empty() && fraction.bytes().all(|byte| byte.is_ascii_digit()));
}

#[test]
fn test_vlt_003_record_survives_reopening_with_original_metadata() {
    let root = TestDirectory::new();
    let path = root.create_subdirectory("selected");
    let vault = Vault::initialize(&path).expect("initialize selected vault");
    let args = AddObservation {
        captured_at: Some("2024-04-17T18:00:00Z".into()),
        source_occurred_at: Some("2024-04-17T17:55:00Z".into()),
        source_url: Some("https://sentry.example/acme/issues/CHECKOUT-42".into()),
        is_partial: true,
        ..versioned_capture("capture")
    };
    let result = vault
        .session(ACTOR, Mode::Work)
        .add_observation(args.clone())
        .expect("record a Sentry excerpt");
    assert!(result.created);
    let record = result.item;
    assert!(!record.id.is_empty());
    assert_eq!(record.kind, RecordKind::Observation);
    assert_eq!(record.state, ObservationState::Recorded);
    assert_eq!((record.revision, record.content_revision), (1, 1));
    assert_eq!(record.title, args.title);
    assert_eq!(record.body, BODY);
    assert_eq!(record.payload.source, args.source);
    assert_eq!(record.payload.source_version, VERSION);
    assert_eq!(record.payload.capture_selector, args.capture_selector);
    assert_eq!(record.payload.content_hash, BODY_HASH);
    assert_eq!(record.payload.captured_at, args.captured_at);
    assert_eq!(record.payload.source_occurred_at, args.source_occurred_at);
    assert_eq!(record.payload.source_url, args.source_url);
    assert!(record.payload.is_partial);
    assert_eq!(record.created_by, ACTOR);
    assert_eq!(record.updated_by, ACTOR);
    assert_eq!(record.content_updated_by, ACTOR);
    assert_utc(&record.created_at);
    assert_eq!(record.updated_at, record.created_at);
    assert_eq!(record.content_updated_at, record.created_at);
    assert_ne!(Some(&record.created_at), args.captured_at.as_ref());

    let json = serde_json::to_value(&record).expect("serialize the v0.2 record");
    assert_eq!(
        json,
        json!({
            "id": record.id, "kind": "observation", "title": args.title, "body": BODY,
            "summary": record.summary, "tags": record.tags, "links": [],
            "state": "recorded", "revision": 1, "content_revision": 1,
            "created_at": record.created_at, "updated_at": record.created_at,
            "content_updated_at": record.created_at, "created_by": ACTOR,
            "updated_by": ACTOR, "content_updated_by": ACTOR,
            "payload": {
                "source": args.source, "source_version": VERSION,
                "capture_selector": args.capture_selector, "content_hash": BODY_HASH,
                "captured_at": args.captured_at, "source_occurred_at": args.source_occurred_at,
                "source_url": args.source_url, "is_partial": true
            }
        }),
    );
    drop(vault);

    let vault = Vault::open(&path).expect("open an independent handle");
    let reader = vault.session("process:reader", Mode::Read);
    assert_eq!(reader.read_item(&record.id, None).unwrap(), record);
    assert_eq!(reader.read_item(&record.id, Some(1)).unwrap(), record);
    assert!(matches!(
        reader.read_item(&record.id, Some(2)).unwrap_err(),
        VaultError::MissingRevision { item_id, revision: 2 } if item_id == record.id
    ));

    let competing_path = root.create_subdirectory("competing");
    let competing = Vault::initialize(&competing_path).expect("initialize another vault");
    assert!(matches!(
        competing.session(ACTOR, Mode::Read).read_item(&record.id, None).unwrap_err(),
        VaultError::MissingItem { item_id } if item_id == record.id
    ));
    assert_eq!(reader.read_item(&record.id, None).unwrap(), record);
}

#[test]
fn test_vlt_003_policy_can_capture_in_a_vault_initialized_before_records() {
    let root = TestDirectory::new();
    // This fixture was produced by the VLT-001 initializer before observation storage.
    fs::write(
        root.0.join("vault.sqlite3"),
        include_bytes!("fixtures/legacy-vault.sqlite3"),
    )
    .expect("restore the pre-record vault fixture");
    let legacy = Vault::open(&root.0).expect("open legacy vault without reinitializing");
    assert_eq!(legacy.id().as_str(), "e61ce95c03ae2f6c93965f29aa4a3a60");
    assert_eq!(
        legacy.change_log_epoch().as_str(),
        "41115e949da646605b9032ddfe51f0fb"
    );
    let result = legacy
        .session("process:policy", Mode::Policy)
        .add_observation(capture("legacy-capture"))
        .expect("capture in the legacy vault");
    assert!(result.created);
    assert_eq!(result.item.created_by, "process:policy");
    let reopened = Vault::open(&root.0).expect("reopen the upgraded vault");
    assert_eq!(reopened.id(), legacy.id());
    assert_eq!(reopened.change_log_epoch(), legacy.change_log_epoch());
    assert_eq!(
        reopened
            .session(ACTOR, Mode::Read)
            .read_item(&result.item.id, None)
            .unwrap(),
        result.item,
    );
}

#[test]
fn test_vlt_003_read_mode_cannot_capture_or_replay() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).expect("initialize vault");
    let read = vault.session(ACTOR, Mode::Read);
    let work = vault.session(ACTOR, Mode::Work);
    let args = capture("work-only");
    assert!(matches!(
        read.add_observation(args.clone()).unwrap_err(),
        VaultError::CapabilityDenied {
            operation: "add_observation"
        }
    ));
    let result = work
        .add_observation(args.clone())
        .expect("work mode can capture");
    assert!(result.created);
    assert!(matches!(
        read.add_observation(args).unwrap_err(),
        VaultError::CapabilityDenied {
            operation: "add_observation"
        }
    ));
    assert_eq!(read.read_item(&result.item.id, None).unwrap(), result.item);
}

#[test]
fn test_vlt_004_capture_key_uses_each_source_part_version_and_selector() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).expect("initialize vault");
    let original = versioned_capture("first");
    let first = vault
        .session(ACTOR, Mode::Work)
        .add_observation(original.clone())
        .unwrap();
    assert!(first.created);

    let reopened = Vault::open(&root.0).expect("reopen vault");
    let work = reopened.session("process:collector", Mode::Work);
    let retry = AddObservation {
        request_id: "second".into(),
        ..original.clone()
    };
    let duplicate = work
        .add_observation(retry.clone())
        .expect("recapture same evidence");
    assert!(!duplicate.created);
    assert_eq!(duplicate.item, first.item);
    assert_eq!(
        work.get_receipt("second").unwrap().unwrap().result,
        duplicate
    );
    assert_eq!(work.add_observation(retry.clone()).unwrap(), duplicate);

    let mut variants = vec![retry; 6];
    variants[0].source.service = "logs".into();
    variants[1].source.namespace = "acme/staging".into();
    variants[2].source.object_type = "event".into();
    variants[3].source.object_id = "CHECKOUT-43".into();
    variants[4].source_version = Some("event-457".into());
    variants[5].capture_selector = "stack-trace".into();

    let mut ids = vec![first.item.id];
    for (index, mut args) in variants.into_iter().enumerate() {
        args.request_id = format!("variant-{index}");
        let new = work
            .add_observation(args)
            .expect("capture with a distinct key");
        assert!(new.created);
        assert!(
            !ids.contains(&new.item.id),
            "capture variant {index} reused an ID"
        );
        ids.push(new.item.id);
    }
}

#[test]
fn test_vlt_004_unversioned_captures_use_the_body_hash() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).expect("initialize vault");
    let work = vault.session(ACTOR, Mode::Work);
    let first = work
        .add_observation(capture("first"))
        .expect("capture without a version");
    assert_eq!(first.item.payload.source_version, BODY_HASH);
    assert_eq!(first.item.payload.content_hash, BODY_HASH);
    assert_eq!(first.item.payload.capture_selector, "full");
    assert!(!first.item.payload.is_partial);

    let duplicate = work
        .add_observation(capture("duplicate"))
        .expect("capture same body");
    assert!(!duplicate.created);
    assert_eq!(duplicate.item, first.item);

    let changed = work
        .add_observation(AddObservation {
            body: format!("{BODY}follow-up line\n"),
            ..capture("changed-body")
        })
        .expect("capture a different unversioned body");
    assert!(changed.created);
    assert_ne!(changed.item.id, first.item.id);
    assert_ne!(changed.item.payload.content_hash, BODY_HASH);
    assert_eq!(
        changed.item.payload.source_version,
        changed.item.payload.content_hash
    );
}

#[test]
fn test_vlt_004_rejects_each_empty_source_component() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).expect("initialize vault");
    let work = vault.session(ACTOR, Mode::Work);
    let mut invalid = [
        capture("service"),
        capture("namespace"),
        capture("type"),
        capture("id"),
    ];
    invalid[0].source.service.clear();
    invalid[1].source.namespace.clear();
    invalid[2].source.object_type.clear();
    invalid[3].source.object_id.clear();

    for (args, expected_field) in invalid.into_iter().zip([
        "source.service",
        "source.namespace",
        "source.object_type",
        "source.object_id",
    ]) {
        let key = args.request_id.clone();
        assert!(matches!(
            work.add_observation(args).unwrap_err(),
            VaultError::ValidationError { field } if field == expected_field
        ));
        assert!(work.get_receipt(&key).unwrap().is_none());
    }
}

#[test]
fn test_vlt_004_vlt_005_source_conflict_preserves_evidence_and_releases_request_key() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).expect("initialize vault");
    let work = vault.session(ACTOR, Mode::Work);
    let original = work
        .add_observation(versioned_capture("first"))
        .unwrap()
        .item;
    let conflict = AddObservation {
        body: "A different excerpt under the same provider version".into(),
        ..versioned_capture("reusable")
    };
    assert!(matches!(
        work.add_observation(conflict.clone()).unwrap_err(),
        VaultError::SourceVersionConflict { item_id } if item_id == original.id
    ));
    drop(vault);

    let reopened = Vault::open(&root.0).expect("reopen vault after conflict");
    let work = reopened.session(ACTOR, Mode::Work);
    assert_eq!(work.read_item(&original.id, None).unwrap(), original);
    assert_eq!(work.read_item(&original.id, Some(1)).unwrap(), original);
    assert!(work.get_receipt(&conflict.request_id).unwrap().is_none());
    let corrected = work
        .add_observation(AddObservation {
            capture_selector: "different-excerpt".into(),
            ..conflict
        })
        .expect("reuse the key with a valid capture");
    assert!(corrected.created);
    assert_eq!(
        work.get_receipt("reusable").unwrap().unwrap().result,
        corrected
    );
}

#[test]
fn test_vlt_005_receipt_replays_in_another_process_with_effective_defaults() {
    const FIXTURE: &str = "VAULT_EVAL_CAPTURE_FIXTURE";
    const KEY: &str = "capture-checkout-42";
    // SHA-256 over the compact UTF-8 JSON of the validated semantic arguments.
    const PAYLOAD_HASH: &str = "050ab55a250153324caf73286ae21359b620f3907a991fe3c6608196f82b830c";
    if let Some(fixture) = env::var_os(FIXTURE) {
        let fixture = PathBuf::from(fixture);
        let vault =
            Vault::initialize(&fixture.join("selected")).expect("initialize selected vault");
        let result = vault
            .session(ACTOR, Mode::Work)
            .add_observation(capture(KEY))
            .expect("commit capture in writer process");
        assert!(result.created);
        fs::write(
            fixture.join("result.json"),
            serde_json::to_vec(&result).unwrap(),
        )
        .unwrap();
        return;
    }

    let root = TestDirectory::new();
    let competing_path = root.create_subdirectory("competing");
    let output = Command::new(env::current_exe().expect("locate eval executable"))
        .args([
            "--exact",
            "test_vlt_005_receipt_replays_in_another_process_with_effective_defaults",
        ])
        .env(FIXTURE, &root.0)
        .output()
        .expect("start independent writer process");
    assert!(
        output.status.success(),
        "writer process failed ({}):\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    let expected: ObservationResult = serde_json::from_slice(
        &fs::read(root.0.join("result.json")).expect("read writer's returned result"),
    )
    .expect("decode original result");

    let competing = Vault::initialize(&competing_path).expect("initialize another vault");
    let other_vault = competing.session(ACTOR, Mode::Work);
    assert!(other_vault.get_receipt(KEY).unwrap().is_none());
    let other_result = other_vault
        .add_observation(AddObservation {
            title: "Capture in another vault".into(),
            ..capture(KEY)
        })
        .expect("same actor and request key in another vault");
    assert!(other_result.created);

    let vault =
        Vault::open(&root.0.join("selected")).expect("open selected vault after writer exits");
    let read = vault.session(ACTOR, Mode::Read);
    let receipt = read
        .get_receipt(KEY)
        .unwrap()
        .expect("recover committed receipt");
    assert_eq!(receipt.operation, "add_observation");
    assert_eq!(receipt.actor, ACTOR);
    assert_eq!(receipt.request_id, KEY);
    assert_eq!(receipt.payload_hash, PAYLOAD_HASH);
    assert_utc(&receipt.committed_at);
    assert_eq!(receipt.result, expected);
    assert_eq!(
        read.read_item(&expected.item.id, Some(1)).unwrap(),
        expected.item
    );

    // Reverse the object keys and supply the omitted options explicitly.
    let reordered: AddObservation = serde_json::from_str(
        r#"{
        "request_id": "capture-checkout-42",
        "is_partial": false,
        "source_url": null,
        "source_occurred_at": null,
        "captured_at": null,
        "capture_selector": "full",
        "source_version": null,
        "source": {
            "object_id": "CHECKOUT-42", "object_type": "issue",
            "namespace": "acme/payments", "service": "sentry"
        },
        "title": "Checkout retry",
        "body": "Checkout retry: café returned no response.\r\n  at payment gateway\n"
    }"#,
    )
    .expect("decode equivalent explicit defaults");
    let work = vault.session(ACTOR, Mode::Work);
    assert_eq!(work.add_observation(reordered).unwrap(), expected);

    // The source key and body still match. The changed title must conflict at the request boundary.
    let changed = AddObservation {
        title: "Changed title".into(),
        ..capture(KEY)
    };
    assert!(matches!(
        work.add_observation(changed.clone()).unwrap_err(),
        VaultError::IdempotencyConflict { request_id } if request_id == KEY
    ));
    assert_eq!(read.get_receipt(KEY).unwrap().unwrap(), receipt);

    let other_actor = vault.session("process:collector", Mode::Work);
    assert!(other_actor.get_receipt(KEY).unwrap().is_none());
    let distinct = other_actor
        .add_observation(AddObservation {
            capture_selector: "stack-trace".into(),
            ..changed
        })
        .expect("same key under another actor");
    assert!(distinct.created);
    assert_ne!(distinct.item.id, expected.item.id);
    assert_eq!(
        other_actor.get_receipt(KEY).unwrap().unwrap().result,
        distinct
    );
    assert_eq!(read.get_receipt(KEY).unwrap().unwrap(), receipt);
}

#[test]
fn test_vlt_005_rejects_empty_request_id_before_committing() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).expect("initialize vault");
    let work = vault.session(ACTOR, Mode::Work);
    assert!(matches!(
        work.add_observation(capture("")).unwrap_err(),
        VaultError::ValidationError {
            field: "request_id"
        }
    ));
    assert!(
        work.add_observation(capture("valid"))
            .expect("capture with a nonempty key")
            .created
    );
}

#[test]
fn test_vlt_005_concurrent_requests_with_one_key_commit_only_one_capture() {
    const KEY: &str = "shared";
    let root = TestDirectory::new();
    let first_handle = Vault::initialize(&root.0).expect("initialize vault");
    let second_handle = Vault::open(&root.0).expect("open independent writer handle");
    let first = capture(KEY);
    let second = AddObservation {
        body: "Concurrent excerpt".into(),
        ..capture(KEY)
    };
    let start = Barrier::new(2);

    let (first_result, second_result) = thread::scope(|scope| {
        let start_writer = &start;
        let writer = scope.spawn(move || {
            start_writer.wait();
            first_handle
                .session(ACTOR, Mode::Work)
                .add_observation(first)
        });
        start.wait();
        let result = second_handle
            .session(ACTOR, Mode::Work)
            .add_observation(second.clone());
        (writer.join().expect("first writer completed"), result)
    });
    let (winner, loser_body) = match (first_result, second_result) {
        (Ok(winner), Err(VaultError::IdempotencyConflict { request_id })) => {
            assert_eq!(request_id, KEY);
            (winner, second.body)
        }
        (Err(VaultError::IdempotencyConflict { request_id }), Ok(winner)) => {
            assert_eq!(request_id, KEY);
            (winner, BODY.into())
        }
        outcomes => {
            panic!("expected one committed request and one request conflict, got {outcomes:?}")
        }
    };
    assert!(winner.created);
    let work = second_handle.session(ACTOR, Mode::Work);
    assert_eq!(work.get_receipt(KEY).unwrap().unwrap().result, winner);
    assert_eq!(work.read_item(&winner.item.id, None).unwrap(), winner.item);
    let later = work
        .add_observation(AddObservation {
            body: loser_body,
            ..capture("retry-loser")
        })
        .expect("capture the loser's body with a new key");
    assert!(
        later.created,
        "the conflicting attempt must leave no capture behind"
    );
}
