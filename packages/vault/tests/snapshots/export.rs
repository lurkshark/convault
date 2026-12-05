use std::collections::BTreeSet;
use std::sync::Barrier;
use std::thread;

use super::*;

#[test]
fn test_vlt_028_exports_current_records_and_exact_transitive_history_without_ownership() {
    let root = TestDirectory::new();
    let source_path = root.create_subdirectory("source");
    let source = Vault::initialize(&source_path).unwrap();
    let foreign = Vault::initialize(&root.create_subdirectory("competing")).unwrap();
    let outside = foreign
        .session(SOURCE, Mode::Work)
        .add_observation(capture("regression", "capture"))
        .unwrap()
        .item;
    let fixture = history(&source);
    let independent = Vault::open(&source_path).unwrap();
    let reader = independent.session(SOURCE, Mode::Read);
    let before = feed(&reader);
    let telemetry = reader
        .materializations("private-telemetry-invocation")
        .unwrap();
    assert_eq!(telemetry.distinct_revisions, 1);
    let snapshot = export(&reader);
    assert_eq!(snapshot.origin, identity(&source));

    let mut curr = BTreeSet::new();
    let mut historic = BTreeSet::new();
    for item in &snapshot.records {
        let key = (
            item.record["id"].as_str().unwrap(),
            item.record["revision"].as_u64().unwrap(),
        );
        assert!(
            if item.current {
                curr.insert(key)
            } else {
                historic.insert(key)
            },
            "{key:?}"
        );
        assert_ne!(key.0, outside.id);
        let links: Vec<RecordLink> = decode(item.record["links"].clone());
        for link in links {
            version(&snapshot, &link.target_id, link.target_revision);
        }
    }
    assert!(curr.is_disjoint(&historic));
    assert_eq!(
        curr,
        BTreeSet::from([
            (
                fixture.incoming.observation.id.as_str(),
                fixture.incoming.observation.revision
            ),
            (
                fixture.incoming.trigger.id.as_str(),
                fixture.incoming.trigger.revision
            ),
            (fixture.archived.id.as_str(), fixture.archived.revision),
            (
                fixture.current_support.id.as_str(),
                fixture.current_support.revision
            ),
            (
                fixture.current_decision.id.as_str(),
                fixture.current_decision.revision
            ),
            (fixture.concern.id.as_str(), fixture.concern.revision),
            (fixture.guardrail.id.as_str(), fixture.guardrail.revision),
            (
                fixture.completed_goal.id.as_str(),
                fixture.completed_goal.revision
            ),
            (
                fixture.active_goal.id.as_str(),
                fixture.active_goal.revision
            ),
            (fixture.done.id.as_str(), fixture.done.revision),
            (fixture.held.task.id.as_str(), fixture.held.task.revision),
            (fixture.ready.id.as_str(), fixture.ready.revision),
        ])
    );
    assert_eq!(
        historic,
        BTreeSet::from([
            (fixture.evidence.id.as_str(), fixture.evidence.revision),
            (fixture.support.id.as_str(), fixture.support.revision),
            (fixture.decision.id.as_str(), fixture.decision.revision),
            (
                fixture.completed_goal.id.as_str(),
                fixture.completed_goal.revision - 1
            ),
        ])
    );
    assert!(!historic.contains(&(fixture.support.id.as_str(), fixture.unused_support_revision)));

    let portable_decision: Assessment = decode(
        version(&snapshot, &fixture.decision.id, fixture.decision.revision)
            .record
            .clone(),
    );
    assert_eq!(portable_decision, fixture.decision);
    let portable_support: Assessment = decode(
        version(&snapshot, &fixture.support.id, fixture.support.revision)
            .record
            .clone(),
    );
    assert_eq!(portable_support, fixture.support);
    assert_ne!(portable_support.body, fixture.current_support.body);
    let portable_evidence: Observation = decode(
        version(&snapshot, &fixture.evidence.id, fixture.evidence.revision)
            .record
            .clone(),
    );
    assert_eq!(portable_evidence, fixture.evidence);
    assert_eq!(portable_evidence.payload.capture_selector, "stderr");
    let held = version(&snapshot, &fixture.held.task.id, fixture.held.task.revision);
    assert_eq!(
        decode::<Task>(held.record.clone()).state,
        TaskState::Claimed
    );
    assert!(held.task.as_ref().unwrap().import_requires_review);
    let done = version(&snapshot, &fixture.done.id, fixture.done.revision)
        .task
        .as_ref()
        .unwrap();
    assert_eq!(done.result.as_ref().unwrap()["summary"], RESULT);
    assert_eq!(
        done.external_refs,
        [decode::<Map<String, Value>>(
            json!({"uri":"https://example.test/regression/7"})
        )]
    );
    let goal = version(
        &snapshot,
        &fixture.completed_goal.id,
        fixture.completed_goal.revision,
    );
    assert_eq!(
        goal.goal_resolution,
        reader
            .read_goal_resolution(read(&fixture.completed_goal.id, None))
            .unwrap()
    );
    assert_eq!(
        goal.goal_resolution.as_ref().unwrap().evaluation,
        EVALUATION
    );
    let [saved] = snapshot.procedures.as_slice() else {
        panic!("expected one current procedure")
    };
    assert_eq!(saved.definition, fixture.procedure);
    let encoded = serde_json::to_string(&snapshot).unwrap();
    for secret in [
        &fixture.held.claim.token,
        &fixture.held.claim.attempt_id,
        &fixture.held.claim.expires_at,
        "active-private-receipt",
        "complete-task-private-receipt",
        "private-telemetry-invocation",
    ] {
        assert!(
            !encoded.contains(secret),
            "portable snapshot includes private operation data"
        );
    }
    // A claim may be the last record edit. Its actor is attribution in that
    // envelope, but there must be no transferred owner or attempt metadata.
    assert!(!encoded.contains("\"owner\"") && !encoded.contains("\"claim_summary\""));
    assert_eq!(feed(&reader), before);
    assert_eq!(
        reader
            .materializations("private-telemetry-invocation")
            .unwrap(),
        telemetry
    );
}

#[test]
fn test_vlt_028_bounds_apply_to_history_procedures_and_utf8_bytes() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    history(&vault);
    let reader = vault.session(SOURCE, Mode::Read);
    let before = feed(&reader);
    let snapshot = export(&reader);
    let exact = SnapshotLimits {
        max_versions: snapshot.records.len(),
        max_procedures: snapshot.procedures.len(),
        max_bytes: serde_json::to_vec(&snapshot).unwrap().len(),
    };
    let at_limit = reader.export_snapshot(exact).unwrap();
    assert_eq!(at_limit.records.len(), snapshot.records.len());
    assert_eq!(at_limit.procedures.len(), snapshot.procedures.len());
    for (limits, expected) in [
        (
            SnapshotLimits {
                max_versions: snapshot
                    .records
                    .iter()
                    .filter(|entry| entry.current)
                    .count(),
                ..exact
            },
            "max_versions",
        ),
        (
            SnapshotLimits {
                max_procedures: 0,
                ..exact
            },
            "max_procedures",
        ),
        (
            SnapshotLimits {
                max_bytes: exact.max_bytes - 1,
                ..exact
            },
            "max_bytes",
        ),
    ] {
        assert!(
            matches!(reader.export_snapshot(limits),
            Err(VaultError::ValidationError {field}) if field == expected),
            "{expected}"
        );
    }
    assert_eq!(feed(&reader), before);
}

#[test]
fn test_vlt_028_export_observes_both_sides_of_atomic_changes_at_the_same_revision() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let independent = Vault::open(&root.0).unwrap();
    let writer = vault.session(SOURCE, Mode::Work);
    let reader = independent.session(DESTINATION, Mode::Read);
    let first = assess(&writer, "left", vec![]);
    let second = assess(&writer, "right", vec![]);
    let check = |snapshot: &VaultSnapshot| {
        let current = |id: &str| {
            let entry = snapshot
                .records
                .iter()
                .find(|entry| entry.current && entry.record["id"] == id)
                .expect("snapshot contains the current Assessment");
            decode::<Assessment>(entry.record.clone())
        };
        let left = current(&first.id);
        let right = current(&second.id);
        assert_eq!(left.revision, right.revision);
        assert_eq!(left.summary, right.summary);
        left.revision
    };

    assert_eq!(check(&export(&reader)), first.revision);
    const ROUNDS: u64 = 32;
    for round in 0..ROUNDS {
        let expected = first.revision + round;
        let summary = format!("Reviewed both records in round {round}");
        let commands = [&first.id, &second.id].map(|id| {
            json!({
                "op":"update_item", "args":{
                    "item_id":id, "expected_revision":expected, "patch":{"summary":summary}
                }
            })
        });
        let start = Barrier::new(2);
        let snapshot = thread::scope(|threads| {
            let write = threads.spawn(|| {
                start.wait();
                writer.apply_batch(
                    json!({"request_id": format!("review-{round}"), "commands":commands}),
                )
            });
            start.wait();
            let snapshot = export(&reader);
            write.join().unwrap().unwrap();
            snapshot
        });
        assert!((expected..=expected + 1).contains(&check(&snapshot)));
    }
    assert_eq!(check(&export(&reader)), first.revision + ROUNDS);
}
