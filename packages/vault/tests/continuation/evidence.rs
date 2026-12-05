use std::fs;
use std::sync::Mutex;
use std::time::Instant;

use super::*;

fn search(query: &str) -> SearchText {
    decode(json!({ "query": query }))
}

fn ids(page: &ItemPage) -> Vec<&str> {
    page.items.iter().map(|item| item.id.as_str()).collect()
}

fn assessment(session: &VaultSession<'_>, body: &str) -> Assessment {
    session
        .create_assessment(CreateAssessment {
            title: "Gateway interpretation".into(),
            conclusion: "The gateway response changed.".into(),
            body: body.into(),
            basis: vec![],
            scope: "A controlled checkout run.".into(),
            uncertainty: "One run.".into(),
            basis_note: "Initial hypothesis before the follow-up run.".into(),
            tags: None,
            request_id: "initial-assessment".into(),
        })
        .unwrap()
        .item
}

#[test]
fn test_vlt_023_search_pages_bind_the_query_filters_and_vault() {
    let root = TestDirectory::new();
    let path = root.create_subdirectory("selected");
    let vault = Vault::initialize(&path).unwrap();
    let work = vault.session(WORKER, Mode::Work);
    let (goal, _) = task_fixture(&work);
    let other_goal = work.ensure_goal(goal_args("other-goal")).unwrap().item;
    let matching_task = |session: &VaultSession<'_>, owner: &Goal, key: &str| {
        session
            .ensure_task(EnsureTask {
                action: "Inspect the marigold response in the gateway trace.".into(),
                ..task_args(owner, key)
            })
            .unwrap()
            .item
    };
    let first = matching_task(&work, &goal, "first");
    let second = matching_task(&work, &goal, "second");
    let other_task = matching_task(&work, &other_goal, "elsewhere");
    let observation = work
        .add_observation(AddObservation {
            body: "The retry followed a marigold response.".into(),
            ..capture("trace")
        })
        .unwrap()
        .item;
    let foreign = Vault::initialize(&root.create_subdirectory("foreign")).unwrap();
    let foreign_work = foreign.session(WORKER, Mode::Work);
    let foreign_goal = foreign_work
        .ensure_goal(goal_args("checkout"))
        .unwrap()
        .item;
    matching_task(&foreign_work, &foreign_goal, "foreign-task");

    let reopened = Vault::open(&path).unwrap();
    let reader = reopened.session(OTHER, Mode::Read);
    let all = reader.search_text(search("marigold")).unwrap();
    let mut actual = ids(&all);
    let mut expected = [
        first.id.as_str(),
        second.id.as_str(),
        other_task.id.as_str(),
        observation.id.as_str(),
    ];
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
    assert!(!all.has_more);

    let filter = SearchText {
        kind: Some(RecordKind::Task),
        goal_id: Some(goal.id.clone()),
        limit: 1,
        ..search("marigold")
    };
    let page = reader.search_text(filter.clone()).unwrap();
    assert_eq!(page.items.len(), 1);
    assert!(page.has_more);
    let next = SearchText {
        cursor: Some(page.next_cursor.clone().expect("search continuation")),
        ..filter
    };
    // Continuations are usable through independent handles.
    let rest = vault
        .session(OTHER, Mode::Read)
        .search_text(next.clone())
        .unwrap();
    assert_eq!(rest.items.len(), 1);
    assert!(!rest.has_more && rest.next_cursor.is_none());
    assert!(page.items[0].id != rest.items[0].id);
    for item in page.items.iter().chain(&rest.items) {
        let task = [&first, &second]
            .into_iter()
            .find(|task| task.id == item.id)
            .expect("only matching tasks under the selected goal");
        assert_eq!(item.kind, RecordKind::Task);
        assert_eq!(item.title, task.title);
        assert_eq!(item.summary, task.summary);
        assert_eq!(item.state, ItemState::Ready);
        assert_eq!(item.revision, task.revision);
        assert_eq!(item.content_revision, task.content_revision);
        assert_eq!(item.content_updated_at, task.content_updated_at);
    }
    for changed in [
        SearchText {
            query: "gateway".into(),
            ..next.clone()
        },
        SearchText {
            kind: None,
            ..next.clone()
        },
        SearchText {
            goal_id: Some(other_goal.id),
            ..next.clone()
        },
    ] {
        assert_field(reader.search_text(changed), "cursor");
    }
    assert_field(foreign_work.search_text(next), "cursor");
    for limit in [0, 201] {
        assert_field(
            reader.search_text(SearchText {
                limit,
                ..search("marigold")
            }),
            "limit",
        );
    }

    let only_observations = reader
        .search_text(SearchText {
            kind: Some(RecordKind::Observation),
            ..search("marigold")
        })
        .unwrap();
    assert_eq!(ids(&only_observations), [observation.id.as_str()]);
    let under_goal = reader
        .search_text(SearchText {
            goal_id: Some(goal.id),
            ..search("marigold")
        })
        .unwrap();
    let mut actual = ids(&under_goal);
    let mut expected = [first.id.as_str(), second.id.as_str()];
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

#[test]
fn test_vlt_023_search_includes_pre_discovery_records_and_tracks_edits() {
    let root = TestDirectory::new();
    // The fixture was produced through Vault::initialize and add_observation
    // before the discovery interface was added.
    fs::write(
        root.0.join("vault.sqlite3"),
        include_bytes!("../fixtures/pre-discovery-vault.sqlite3"),
    )
    .unwrap();
    let vault = Vault::open(&root.0).unwrap();
    let work = vault.session(WORKER, Mode::Work);
    let original = vault
        .session("legacy-collector", Mode::Read)
        .get_receipt("legacy-marigold-capture")
        .unwrap()
        .unwrap()
        .result
        .item;
    let reader_handle = Vault::open(&root.0).unwrap();
    let reader = reader_handle.session(OTHER, Mode::Read);
    assert_eq!(
        ids(&reader.search_text(search("marigold")).unwrap()),
        [original.id.as_str()]
    );

    let draft = assessment(&work, "The gateway logged a marigold response.");
    let matching = |query: &str| {
        reader
            .search_text(SearchText {
                kind: Some(RecordKind::Assessment),
                ..search(query)
            })
            .unwrap()
    };
    assert_eq!(ids(&matching("marigold")), [draft.id.as_str()]);
    let edited = work
        .update_item(UpdateItem {
            item_id: draft.id.clone(),
            expected_revision: draft.revision,
            patch: fields(json!({ "body": "The gateway logged a lavender response." })),
            request_id: "revise-searchable-body".into(),
        })
        .unwrap()
        .item;
    let Record::Assessment(edited) = edited else {
        panic!("expected an edited Assessment");
    };
    assert!(matching("marigold").items.is_empty());
    let updated = matching("lavender");
    assert_eq!(ids(&updated), [draft.id.as_str()]);
    assert_eq!(updated.items[0].revision, edited.revision);
    assert_eq!(updated.items[0].content_revision, edited.content_revision);
    assert_eq!(
        reader
            .read_record(exact(&draft.id, draft.revision))
            .unwrap(),
        Record::Assessment(draft)
    );
}

#[test]
fn test_vlt_023_discovery_does_not_increment_materialization() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let item = vault
        .session(WORKER, Mode::Work)
        .add_observation(capture("trace"))
        .unwrap()
        .item;
    let read = vault.session(OTHER, Mode::Read);
    let on_commit = |_| panic!("discovery or telemetry published a mutation receipt");
    let invocation = read.with_invocation(Instant::now() + Duration::from_secs(5), &on_commit);
    let discover = || {
        assert_eq!(
            ids(&invocation.search_text(search("regression")).unwrap()),
            [item.id.as_str()]
        );
        assert_eq!(
            ids(&invocation.list_items(ListItems::default()).unwrap()),
            [item.id.as_str()]
        );
    };

    discover();
    let empty = invocation.materializations("discovery").unwrap();
    assert_eq!(empty.distinct_revisions, 0);
    assert!(empty.events.is_empty());

    let returned = invocation.read_item(&item.id, None).unwrap();
    invocation
        .register_materialization(
            "discovery",
            Materialization {
                item_id: returned.id,
                revision: returned.revision,
                operation: "read_item".into(),
                bytes: returned.body.len(),
                line_range: None,
            },
        )
        .unwrap();
    let counted = invocation.materializations("discovery").unwrap();
    assert_eq!(counted.distinct_revisions, 1);
    discover();
    assert_eq!(invocation.materializations("discovery").unwrap(), counted);
}

#[test]
fn test_vlt_024_materializations_keep_delivery_metadata_and_count_semantic_revisions() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(WORKER, Mode::Work);
    let original = work
        .add_observation(AddObservation {
            body: "first\ncafé\nlast\n".into(),
            ..capture("three-lines")
        })
        .unwrap()
        .item;
    let archived = work
        .set_observation_state(SetObservationState {
            item_id: original.id.clone(),
            expected_revision: original.revision,
            state: ObservationState::Archived,
            request_id: "archive-trace".into(),
        })
        .unwrap()
        .item;
    assert_ne!(original.revision, archived.revision);
    assert_eq!(original.content_revision, archived.content_revision);
    let another = work.add_observation(capture("another-trace")).unwrap().item;

    let reader = vault.session(OTHER, Mode::Read);
    let before = feed(&reader);
    let query = ListRevisions {
        item_id: original.id.clone(),
        cursor: None,
        limit: 10,
    };
    let history = reader.list_revisions(query.clone()).unwrap();
    let on_commit = |_| panic!("materialization published a mutation receipt");
    let invocation = reader.with_invocation(Instant::now() + Duration::from_secs(5), &on_commit);
    let original_read = invocation
        .read_item(&original.id, Some(original.revision))
        .unwrap();
    let whole = Materialization {
        item_id: original_read.id.clone(),
        revision: original_read.revision,
        operation: "read_item".into(),
        bytes: serde_json::to_vec(&original_read).unwrap().len(),
        line_range: None,
    };
    let excerpt = Materialization {
        operation: "read_text".into(),
        bytes: "café\n".len(),
        line_range: Some(LineRange {
            start_line: 2,
            end_line: 2,
        }),
        ..whole.clone()
    };
    let current_read = invocation.read_item(&original.id, None).unwrap();
    let current = Materialization {
        revision: current_read.revision,
        bytes: serde_json::to_vec(&current_read).unwrap().len(),
        ..whole.clone()
    };
    let another = invocation.read_item(&another.id, None).unwrap();
    let distinct_item = Materialization {
        item_id: another.id.clone(),
        revision: another.revision,
        bytes: serde_json::to_vec(&another).unwrap().len(),
        ..whole.clone()
    };
    for (delivery, count) in [
        (&whole, 1),
        (&excerpt, 1),
        (&current, 2),
        (&distinct_item, 3),
    ] {
        invocation
            .register_materialization("first-invocation", delivery.clone())
            .unwrap();
        assert_eq!(
            invocation
                .materializations("first-invocation")
                .unwrap()
                .distinct_revisions,
            count
        );
    }
    invocation
        .register_materialization("second-invocation", excerpt.clone())
        .unwrap();

    let independent = Vault::open(&root.0).unwrap();
    let inspect = independent.session(OTHER, Mode::Read);
    let report = inspect.materializations("first-invocation").unwrap();
    assert_eq!(report.distinct_revisions, 3);
    assert_eq!(report.events.len(), 4);
    for delivery in [whole, excerpt.clone(), current, distinct_item] {
        let event = report
            .events
            .iter()
            .find(|event| event.content == delivery)
            .expect("find metadata for each returned payload");
        assert_eq!(event.actor, OTHER);
        assert_eq!(event.invocation_id, "first-invocation");
        assert!(event.returned_at.ends_with('Z') && event.returned_at.contains('T'));
    }
    let other_report = inspect.materializations("second-invocation").unwrap();
    assert_eq!(other_report.distinct_revisions, 1);
    assert_eq!(other_report.events.len(), 1);
    assert_eq!(other_report.events[0].content, excerpt);
    assert_eq!(other_report.events[0].invocation_id, "second-invocation");
    assert_eq!(inspect.list_revisions(query).unwrap(), history);
    assert_eq!(
        inspect
            .read_item(&original.id, Some(original.revision))
            .unwrap(),
        original
    );
    assert_eq!(inspect.read_item(&original.id, None).unwrap(), archived);
    assert_eq!(feed(&inspect), before);
    assert!(
        inspect
            .list_check_reports(&original.id, original.content_revision)
            .unwrap()
            .is_empty()
    );
}

fn check(item: &Assessment, evidence: &Observation, request_id: &str) -> RecordCheck {
    decode(json!({
        "item_id": item.id, "expected_content_revision": item.content_revision,
        "outcome": "confirmed", "method": "Compare the new run with the recorded trace.",
        "scope": "Checkout retries only.", "evidence_ids": [evidence.id],
        "note": "Both runs reproduced the same response.", "request_id": request_id
    }))
}

fn assert_check(report: &CheckReport, args: &RecordCheck, actor: &str) {
    assert_eq!(report.item_id, args.item_id);
    assert_eq!(report.content_revision, args.expected_content_revision);
    assert_eq!(report.outcome, args.outcome);
    assert_eq!(report.method, args.method);
    assert_eq!(report.scope, args.scope);
    assert_eq!(report.evidence_ids, args.evidence_ids);
    assert_eq!(report.note, args.note);
    assert_eq!(report.actor, actor);
}

#[test]
fn test_vlt_025_check_reports_follow_authored_revisions_and_replay() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(WORKER, Mode::Work);
    let reader = vault.session(WORKER, Mode::Read);
    let evidence = work
        .add_observation(capture("verification-run"))
        .unwrap()
        .item;
    let original = assessment(&work, "The gateway response is reproducible.");
    let args = check(&original, &evidence, "recheck");
    reader
        .read_record(exact(&original.id, original.revision))
        .unwrap();
    assert!(
        reader
            .list_check_reports(&original.id, original.content_revision)
            .unwrap()
            .is_empty()
    );
    let report = work.record_check(args.clone()).unwrap();
    assert_check(&report, &args, WORKER);
    let receipt = reader
        .get_request_receipt(&args.request_id)
        .unwrap()
        .unwrap();
    assert_eq!(receipt.operation, "record_check");
    assert_eq!(receipt.actor, WORKER);
    assert_eq!(receipt.committed_at, report.reported_at);
    assert_eq!(decode::<CheckReport>(receipt.result), report);

    // A metadata-only link and an authored edit separate the two revision numbers.
    let linked = work
        .link_items(LinkItems {
            source_id: original.id.clone(),
            relation: "related_to".into(),
            target_id: evidence.id.clone(),
            expected_revision: original.revision,
            target_revision: None,
            request_id: "related-run".into(),
        })
        .unwrap()
        .item;
    let Record::Assessment(linked) = linked else {
        panic!("expected linked Assessment")
    };
    let edited = work
        .update_item(UpdateItem {
            item_id: original.id.clone(),
            expected_revision: linked.revision,
            patch: fields(json!({"body": "The gateway response varies by run."})),
            request_id: "amend-assessment".into(),
        })
        .unwrap()
        .item;
    let Record::Assessment(edited) = edited else {
        panic!("expected edited Assessment")
    };
    assert!(edited.revision > edited.content_revision);
    let reopened = Vault::open(&root.0).unwrap();
    let inspect = reopened.session(OTHER, Mode::Read);
    assert_eq!(
        inspect
            .list_check_reports(&original.id, original.content_revision)
            .unwrap(),
        [report.clone()]
    );
    assert!(
        inspect
            .list_check_reports(&edited.id, edited.content_revision)
            .unwrap()
            .is_empty()
    );

    let fresh = reopened.session(WORKER, Mode::Work);
    assert_eq!(fresh.record_check(args.clone()).unwrap(), report);
    assert!(matches!(
        fresh.record_check(RecordCheck { note: "Different report.".into(), ..args.clone() }),
        Err(VaultError::IdempotencyConflict { request_id }) if request_id == args.request_id
    ));
    assert!(matches!(
        reader.record_check(args.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "record_check"
        })
    ));
    let historical = RecordCheck {
        request_id: "check-old-content-again".into(),
        outcome: CheckOutcome::Contradicted,
        ..args
    };
    let historical_report = fresh.record_check(historical.clone()).unwrap();
    assert_check(&historical_report, &historical, WORKER);
    let latest = RecordCheck {
        outcome: CheckOutcome::Inconclusive,
        ..check(&edited, &evidence, "policy-recheck")
    };
    let policy = reopened.session(PLANNER, Mode::Policy);
    assert!(matches!(
        policy.record_check(RecordCheck { expected_content_revision: edited.revision, ..latest.clone() }),
        Err(VaultError::MissingRevision { item_id, revision })
            if item_id == edited.id && revision == edited.revision
    ));
    let latest_report = policy.record_check(latest.clone()).unwrap();
    assert_check(&latest_report, &latest, PLANNER);
    assert_eq!(
        inspect
            .list_check_reports(&edited.id, edited.content_revision)
            .unwrap(),
        [latest_report]
    );
    let old_reports = inspect
        .list_check_reports(&original.id, original.content_revision)
        .unwrap();
    assert_eq!(old_reports.len(), 2);
    assert!(old_reports.contains(&report) && old_reports.contains(&historical_report));
}

#[test]
fn test_vlt_025_invalid_checks_leave_no_reports_or_receipts() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.create_subdirectory("selected")).unwrap();
    let foreign = Vault::initialize(&root.create_subdirectory("foreign")).unwrap();
    let work = vault.session(WORKER, Mode::Work);
    let evidence = work
        .add_observation(capture("verification-run"))
        .unwrap()
        .item;
    let outside = foreign
        .session(WORKER, Mode::Work)
        .add_observation(capture("outside"))
        .unwrap()
        .item;
    let item = assessment(&work, "The gateway reply is stable.");
    let args = check(&item, &evidence, "retry-check");
    let read = vault.session(WORKER, Mode::Read);
    assert!(matches!(
        read.record_check(args.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "record_check"
        })
    ));
    let missing = item.content_revision + 1;
    assert!(matches!(
        work.record_check(RecordCheck { expected_content_revision: missing, ..args.clone() }),
        Err(VaultError::MissingRevision { item_id, revision })
            if item_id == item.id && revision == missing
    ));
    for evidence_ids in [vec![], vec![item.id.clone()]] {
        assert_field(
            work.record_check(RecordCheck {
                evidence_ids,
                ..args.clone()
            }),
            "evidence_ids",
        );
    }
    assert!(matches!(
        work.record_check(RecordCheck { evidence_ids: vec![outside.id.clone()], ..args.clone() }),
        Err(VaultError::MissingItem { item_id }) if item_id == outside.id
    ));
    let mut invalid_outcome = serde_json::to_value(&args).unwrap();
    invalid_outcome["outcome"] = json!("verified");
    assert!(serde_json::from_value::<RecordCheck>(invalid_outcome).is_err());
    assert_no_receipt(&work, &args.request_id);
    assert!(
        read.list_check_reports(&item.id, item.content_revision)
            .unwrap()
            .is_empty()
    );
    assert_check(&work.record_check(args.clone()).unwrap(), &args, WORKER);
}

#[test]
fn test_vlt_025_batch_check_resolves_evidence_and_uses_only_the_outer_receipt() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(WORKER, Mode::Work);
    let item = assessment(&work, "The gateway reply is stable.");
    let independent = Vault::open(&root.0).unwrap();
    let reader = independent.session(WORKER, Mode::Read);
    let before = feed(&reader);
    let observed = Mutex::new(Vec::new());
    let on_commit = |receipt| observed.lock().unwrap().push(receipt);
    let bound = work.with_invocation(Instant::now() + Duration::from_secs(5), &on_commit);
    let key = "capture-and-check";
    let envelope = json!({
        "request_id": key, "commands": [
            {"op": "add_observation", "as": "evidence", "args": capture_fields("batch-run")},
            {"op": "record_check", "as": "check", "args": {
                "item_id": item.id, "expected_content_revision": item.content_revision,
                "outcome": "confirmed", "method": "Repeat the synthetic run.",
                "scope": "Gateway response", "evidence_ids": [{"$ref": "evidence.item.id"}],
                "note": "The new trace confirms the response."
            }}
        ]
    });
    let mut stale = envelope.clone();
    stale["commands"].as_array_mut().unwrap().push(json!({
        "op": "update_item", "args": {
            "item_id": item.id, "expected_revision": item.revision + 1,
            "patch": { "body": "This should never be published." }
        }
    }));
    assert_revision_conflict(
        bound.apply_batch(stale),
        &item.id,
        item.revision + 1,
        item.revision,
    );
    let mut invalid_outcome = envelope.clone();
    invalid_outcome["commands"][1]["args"]["outcome"] = json!("verified");
    assert!(matches!(
        bound.apply_batch(invalid_outcome),
        Err(VaultError::ValidationError {
            field: "args" | "outcome"
        })
    ));
    assert_no_receipt(&reader, key);
    assert!(
        reader
            .list_check_reports(&item.id, item.content_revision)
            .unwrap()
            .is_empty()
    );
    assert!(
        reader
            .list_items(ListItems {
                kind: Some(RecordKind::Observation),
                ..ListItems::default()
            })
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(feed(&reader), before);
    assert!(observed.lock().unwrap().is_empty());
    assert!(matches!(
        reader.apply_batch(envelope.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "apply_batch"
        })
    ));

    let batch = bound
        .apply_batch_with_clock(envelope.clone(), &|| at(0))
        .unwrap();
    let [capture, check_value] = batch.results.as_slice() else {
        panic!("expected a capture followed by a check");
    };
    let evidence = decode::<ObservationResult>(capture.clone());
    assert!(evidence.created);
    assert_eq!(&batch.aliases["check"], check_value);
    let report = decode::<CheckReport>(check_value.clone());
    let mut resolved = envelope["commands"][1]["args"].clone();
    resolved["evidence_ids"] = json!([evidence.item.id]);
    resolved["request_id"] = json!(key);
    assert_check(&report, &decode(resolved), WORKER);
    assert_eq!(
        reader
            .list_check_reports(&item.id, item.content_revision)
            .unwrap(),
        [report.clone()]
    );
    assert_receipt(&reader, key, WORKER, "apply_batch", &batch);
    assert_eq!(
        report.reported_at,
        reader
            .get_request_receipt(key)
            .unwrap()
            .unwrap()
            .committed_at
    );
    assert_no_receipt(&reader, "check");
    assert_eq!(bound.apply_batch(envelope).unwrap(), batch);
    assert_eq!(
        reader
            .list_check_reports(&item.id, item.content_revision)
            .unwrap(),
        [report]
    );
    assert_eq!(
        observed.into_inner().unwrap(),
        [
            CommitReceipt {
                operation: "apply_batch",
                request_id: key.into(),
                replayed: false
            },
            CommitReceipt {
                operation: "apply_batch",
                request_id: key.into(),
                replayed: true
            },
        ]
    );
}

#[test]
fn test_vlt_023_vlt_024_vlt_025_evidence_operations_honor_invocation_deadlines() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(WORKER, Mode::Work);
    let evidence = work
        .add_observation(capture("verification-run"))
        .unwrap()
        .item;
    let item = assessment(&work, "The gateway reply is stable.");
    let args = check(&item, &evidence, "expired-check");
    let on_commit = |_| panic!("an expired invocation published a mutation receipt");
    let expired = work.with_invocation(Instant::now(), &on_commit);
    assert!(matches!(
        expired.search_text(search("gateway")),
        Err(VaultError::DeadlineExceeded)
    ));
    assert!(matches!(
        expired.register_materialization(
            "expired",
            Materialization {
                item_id: evidence.id.clone(),
                revision: evidence.revision,
                operation: "read_item".into(),
                bytes: evidence.body.len(),
                line_range: None,
            }
        ),
        Err(VaultError::DeadlineExceeded)
    ));
    assert!(matches!(
        expired.materializations("expired"),
        Err(VaultError::DeadlineExceeded)
    ));
    assert!(matches!(
        expired.record_check(args.clone()),
        Err(VaultError::DeadlineExceeded)
    ));
    assert!(matches!(
        expired.list_check_reports(&item.id, item.content_revision),
        Err(VaultError::DeadlineExceeded)
    ));
    assert_no_receipt(&work, &args.request_id);
    assert!(work.materializations("expired").unwrap().events.is_empty());
    assert!(
        work.list_check_reports(&item.id, item.content_revision)
            .unwrap()
            .is_empty()
    );
}
