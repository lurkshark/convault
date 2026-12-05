use super::*;

fn completion_envelope(claim: &ClaimResult) -> Value {
    let mut envelope: Value =
        serde_json::from_str(include_str!("../fixtures/complete_with_evidence.json")).unwrap();
    let completion = &mut envelope["commands"][1]["args"];
    completion["task_id"] = json!(claim.task.id);
    completion["claim_token"] = json!(claim.claim.token);
    envelope
}

#[test]
fn test_vlt_019_handoff_completion_batch_replays_and_stale_tokens_roll_back_capture() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let planner = vault.session(PLANNER, Mode::Work);
    let worker = vault.session(WORKER, Mode::Work);
    let (goal, task) = task_fixture(&planner);
    let first = worker
        .claim_next_task_with_clock(claim_args("attempt-1", 60), &|| at(0))
        .unwrap()
        .unwrap();
    let other_handle = Vault::open(&root.0).unwrap();
    let new_worker = other_handle.session(OTHER, Mode::Work);
    let current_claim = new_worker
        .claim_next_task_with_clock(claim_args("attempt-2", 60), &|| at(60))
        .unwrap()
        .unwrap();
    let before = feed(&worker);
    let attempts = new_worker.list_task_attempts(&task.id).unwrap();
    let stale_batch = completion_envelope(&first);
    let request_id = stale_batch["request_id"].as_str().unwrap();
    assert!(matches!(
        worker.apply_batch_with_clock(stale_batch.clone(), &|| at(61)),
        Err(VaultError::ClaimReplaced { task_id }) if task_id == task.id
    ));
    assert_no_receipt(&worker, request_id);
    assert_eq!(feed(&worker), before);
    assert_eq!(
        current(&worker, &task.id),
        Record::Task(current_claim.task.clone())
    );
    assert_eq!(new_worker.list_task_attempts(&task.id).unwrap(), attempts);
    assert!(
        planner
            .list_items(ListItems {
                kind: Some(RecordKind::Observation),
                ..ListItems::default()
            })
            .unwrap()
            .items
            .is_empty()
    );

    let envelope = completion_envelope(&current_claim);
    let result = new_worker
        .apply_batch_with_clock(envelope.clone(), &|| at(61))
        .unwrap();
    let [evidence, completion] = result.results.as_slice() else {
        panic!("expected two ordered results")
    };
    assert_eq!(&result.aliases["evidence"], evidence);
    assert_eq!(&result.aliases["completion"], completion);
    let observation: ObservationResult = decode(evidence.clone());
    let complete: CompleteResult = decode(completion.clone());
    assert!(observation.created);
    assert_eq!(
        observation.item.body,
        envelope["commands"][0]["args"]["body"].as_str().unwrap()
    );
    assert_eq!(complete.task.state, TaskState::Done);
    assert_eq!(complete.attempt_id, current_claim.claim.attempt_id);
    assert!(complete.task.links.contains(&RecordLink {
        relation: "evidenced_by".into(),
        target_id: observation.item.id.clone(),
        target_revision: observation.item.revision,
    }));
    assert_eq!(current(&planner, &goal.id), Record::Goal(goal));
    assert_eq!(
        new_worker.list_task_attempts(&task.id).unwrap()[1].outcome,
        Some(AttemptOutcome::Succeeded)
    );
    let changes = planner
        .changes(Changes {
            after: Some(before.through),
            ..Changes::default()
        })
        .unwrap();
    assert_eq!(
        changes.changes,
        [
            Change {
                item_id: observation.item.id,
                kind: RecordKind::Observation,
                revision: observation.item.revision
            },
            Change {
                item_id: task.id,
                kind: RecordKind::Task,
                revision: complete.task.revision
            },
        ]
    );
    assert_receipt(&new_worker, request_id, OTHER, "apply_batch", &result);
    assert!(
        new_worker.get_receipt(request_id).unwrap().is_none(),
        "a batch key cannot also be a child capture key"
    );
    for alias in ["evidence", "completion"] {
        assert_no_receipt(&new_worker, alias);
    }
    let fresh = Vault::open(&root.0).unwrap();
    let replay = fresh.session(OTHER, Mode::Work);
    let after = feed(&replay);
    assert_eq!(
        replay
            .apply_batch_with_clock(envelope.clone(), &|| at(120))
            .unwrap(),
        result
    );
    let mut changed = envelope;
    changed["commands"][1]["args"]["result"]["summary"] = json!("Different summary");
    assert!(matches!(
        replay.apply_batch_with_clock(changed, &|| at(120)),
        Err(VaultError::IdempotencyConflict { request_id: key }) if key == request_id
    ));
    assert_no_receipt(&worker, request_id);
    assert_eq!(feed(&replay), after);
}

fn checkpoint(cursor: &str, expected_cursor: Option<&str>) -> Value {
    json!({
        "op": "checkpoint_consumer",
        "args": {"consumer_id": "planner-feed", "cursor": cursor, "expected_cursor": expected_cursor}
    })
}

#[test]
fn test_vlt_019_batch_couples_planner_effects_history_and_checkpoint_cas() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let planner = vault.session(PLANNER, Mode::Work);
    let other_handle = Vault::open(&root.0).unwrap();
    let reader = other_handle.session(OTHER, Mode::Read);
    let mut draft = capture_fields("trigger");
    draft["episode_key"] = json!("checkout-error");
    draft["request_id"] = json!("ingest-trigger");
    let input = planner.ingest_trigger(decode(draft)).unwrap();
    let before = feed(&reader);
    let review = json!({
        "op": "record_triage", "as": "review",
        "args": {
            "trigger_id": input.trigger.id, "expected_revision": input.trigger.revision,
            "disposition": "linked", "reviewed_observation_ids": [input.observation.id],
            "rationale": "The checkout goal covers this occurrence.",
            "goal_ids": [{"$ref": "goal.item.id"}]
        }
    });
    let goal = json!({
        "op": "ensure_goal", "as": "goal",
        "args": {
            "dedupe_key": "plan-checkout", "title": "Verify checkout",
            "outcome": "Explain retry behavior", "acceptance_criteria": ["Interpret the checkout trace"],
            "trigger_ids": [input.trigger.id], "observation_ids": [input.observation.id]
        }
    });
    let task = json!({
        "op": "ensure_task", "as": "task",
        "args": {
            "goal_id": {"$ref": "goal.item.id"}, "dedupe_key": "inspect",
            "title": "Inspect checkout output", "action": "Read the trace", "expected_result": "A diagnosis"
        }
    });
    let envelope = json!({
        "request_id": "plan", "commands": [goal, task, review, checkpoint(&before.through, None)]
    });
    let mut invalid = envelope.clone();
    // Stage the checkpoint before an operation that fails its direct-call revision check.
    invalid["commands"].as_array_mut().unwrap().swap(2, 3);
    invalid["commands"][3]["args"]["expected_revision"] = json!(input.trigger.revision + 1);
    assert_revision_conflict(
        planner.apply_batch(invalid),
        &input.trigger.id,
        input.trigger.revision + 1,
        input.trigger.revision,
    );
    assert_eq!(
        reader.get_consumer_checkpoint("planner-feed").unwrap(),
        None
    );
    assert_eq!(feed(&reader), before);
    assert_eq!(
        current(&reader, &input.trigger.id),
        Record::Trigger(input.trigger.clone())
    );
    assert_no_receipt(&planner, "plan");

    let result = planner.apply_batch(envelope.clone()).unwrap();
    assert_eq!(result.results.len(), 4);
    let planned: EnsureResult<Goal> = decode(result.results[0].clone());
    let scheduled: EnsureResult<Task> = decode(result.results[1].clone());
    let review: EditResult<Trigger> = decode(result.results[2].clone());
    assert!(planned.created && scheduled.created);
    assert_eq!(scheduled.item.payload.goal_id, planned.item.id);
    assert_eq!(
        review.item.payload.triage.as_ref().unwrap().goal_ids,
        [planned.item.id.clone()]
    );
    assert_eq!(
        decode::<CheckpointResult>(result.results[3].clone()).cursor,
        before.through
    );
    assert_eq!(
        reader.get_consumer_checkpoint("planner-feed").unwrap(),
        Some(before.through.clone())
    );
    assert_eq!(
        reader
            .read_record(exact(&input.trigger.id, input.trigger.revision))
            .unwrap(),
        Record::Trigger(input.trigger)
    );
    assert_eq!(
        current(&reader, &scheduled.item.id),
        Record::Task(scheduled.item.clone())
    );
    assert_receipt(&planner, "plan", PLANNER, "apply_batch", &result);

    let committed = feed(&reader);
    let failed = json!({
        "request_id": "failed-cas",
        "commands": [
            {"op": "update_item", "args": {
                "item_id": scheduled.item.id, "expected_revision": scheduled.item.revision,
                "patch": {"action": "Compare the trace against checkout logs"}
            }},
            checkpoint(&committed.through, None)
        ]
    });
    let mismatch = planner.apply_batch(failed.clone());
    assert!(
        matches!(&mismatch,
            Err(VaultError::CheckpointConflict { consumer_id, expected_cursor: None, current_cursor: Some(cursor) })
               if consumer_id == "planner-feed" && cursor == &before.through
        ),
        "{mismatch:?}"
    );
    assert_eq!(
        current(&reader, &scheduled.item.id),
        Record::Task(scheduled.item.clone())
    );
    assert!(matches!(
        reader.read_record(exact(&scheduled.item.id, scheduled.item.revision + 1)),
        Err(VaultError::MissingRevision { item_id, revision })
            if item_id == scheduled.item.id && revision == scheduled.item.revision + 1
    ));
    assert_eq!(feed(&reader), committed);
    assert_eq!(
        reader.get_consumer_checkpoint("planner-feed").unwrap(),
        Some(before.through.clone())
    );
    assert_no_receipt(&planner, "failed-cas");
    let mut corrected = failed;
    corrected["commands"][1]["args"]["expected_cursor"] = json!(before.through);
    planner
        .apply_batch(corrected)
        .expect("retry the same key after rolling back");
    assert_eq!(
        reader.get_consumer_checkpoint("planner-feed").unwrap(),
        Some(committed.through)
    );
}

#[test]
fn test_vlt_019_validates_envelope_count_size_aliases_references_and_authority() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(WORKER, Mode::Work);
    let reader = vault.session(WORKER, Mode::Read);
    let initial = feed(&work);
    let key = "batch-validation";
    let observation =
        json!({"op": "add_observation", "as": "evidence", "args": capture_fields("batch")});
    let use_evidence = json!({
        "op": "create_assessment", "as": "assessment",
        "args": {
            "title": "Verify the evidence", "conclusion": "Checkout succeeded", "body": "The trace supports this.",
            "basis": [{"item_id": {"$ref": "evidence.item.id"}, "revision": {"$ref": "evidence.item.revision"}}]
        }
    });
    let envelope = |commands: Vec<Value>| json!({"request_id": key, "commands": commands});
    let proper = envelope(vec![observation.clone(), use_evidence.clone()]);
    let mut repeated = use_evidence.clone();
    repeated["as"] = json!("evidence");
    let mut invalid_alias = observation.clone();
    invalid_alias["as"] = json!("invalid-Alias");
    let mut child_key = observation.clone();
    child_key["args"]["request_id"] = json!("child");
    let mut extra_command_field = observation.clone();
    extra_command_field["request_id"] = json!("child");
    let mut unknown_envelope_field = proper.clone();
    unknown_envelope_field["extra"] = json!(true);
    let mut mixed_ref = use_evidence.clone();
    mixed_ref["args"]["basis"][0]["item_id"] = json!({"$ref": "evidence.item.id", "extra": true});
    let mut invalid_path = use_evidence.clone();
    invalid_path["args"]["basis"][0]["item_id"] =
        json!({"$ref": "evidence.item.links.0.target_id"});
    let mut invalid_capture = observation.clone();
    invalid_capture["args"]["source"]["namespace"] = json!("");
    let mut big = observation.clone();
    big.as_object_mut().unwrap().remove("as");
    big["args"]["body"] = json!("é".repeat(370_000));
    let count_command = json!({"op": "add_observation", "args": capture_fields("repeat")});
    let mut oversized_id = proper.clone();
    oversized_id["request_id"] = json!("r".repeat(129));

    for (name, invalid) in [
        ("extra top-level field", unknown_envelope_field),
        ("empty", envelope(vec![])),
        (
            "too many commands",
            envelope(vec![count_command.clone(); 101]),
        ),
        ("more than 2 MiB encoded", envelope(vec![big; 3])),
        ("overlong request ID", oversized_id),
        (
            "duplicate alias",
            envelope(vec![observation.clone(), repeated]),
        ),
        ("invalid alias", envelope(vec![invalid_alias])),
        (
            "forward reference",
            envelope(vec![use_evidence.clone(), observation.clone()]),
        ),
        (
            "mixed reference",
            envelope(vec![observation.clone(), mixed_ref]),
        ),
        (
            "non-identifier reference path",
            envelope(vec![observation.clone(), invalid_path]),
        ),
        ("child request ID", envelope(vec![child_key])),
        ("extra command field", envelope(vec![extra_command_field])),
        ("invalid capture", envelope(vec![invalid_capture])),
    ] {
        assert!(work.apply_batch(invalid).is_err(), "accepted {name}");
    }
    for op in [
        "apply_batch",
        "record_check",
        "claim_next_task",
        "renew_claim",
        "release_claim",
        "create_policy_item",
    ] {
        assert!(
            work.apply_batch(envelope(vec![
                observation.clone(),
                json!({"op": op, "args": {}})
            ]))
            .is_err(),
            "accepted {op}"
        );
    }
    assert!(matches!(
        reader.apply_batch(proper.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "apply_batch"
        })
    ));
    assert_eq!(feed(&work), initial);
    assert_no_receipt(&work, key);
    assert_no_receipt(&work, "child");
    assert!(
        work.list_items(ListItems::default())
            .unwrap()
            .items
            .is_empty()
    );
    let result = work.apply_batch(proper).unwrap();
    let observation: ObservationResult = decode(result.results[0].clone());
    let assessment: CreateResult<Assessment> = decode(result.results[1].clone());
    assert_eq!(
        assessment.item.links,
        [RecordLink {
            relation: "based_on".into(),
            target_id: observation.item.id,
            target_revision: observation.item.revision,
        }]
    );

    let hundred = work
        .apply_batch(json!({"request_id": "hundred", "commands": vec![count_command; 100]}))
        .unwrap();
    assert_eq!(hundred.results.len(), 100);
    assert!(decode::<ObservationResult>(hundred.results[0].clone()).created);
    assert!(!decode::<ObservationResult>(hundred.results[99].clone()).created);
}

#[test]
fn test_vlt_019_batch_composes_revision_checked_lifecycle_commands() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(PLANNER, Mode::Work);
    let (goal, task) = task_fixture(&work);
    let capture = work
        .add_observation(capture("archived-trace"))
        .unwrap()
        .item;
    let result = work.apply_batch(json!({
        "request_id": "evaluate-in-batch",
        "commands": [
            {"op": "set_observation_state", "as": "archived", "args": {
                "item_id": capture.id, "expected_revision": capture.revision, "state": "archived"
            }},
            {"op": "create_assessment", "as": "assessment", "args": {
                "title": "The trace is from a different run", "conclusion": "This trace cannot verify checkout.",
                "body": "The trace identifier differs from the target run.",
                "basis": [{"item_id": {"$ref": "archived.item.id"}, "revision": {"$ref": "archived.item.revision"}}]
            }},
            {"op": "link_items", "as": "linked", "args": {
                "source_id": goal.id, "expected_revision": goal.revision, "relation": "informed_by",
                "target_id": {"$ref": "assessment.item.id"}, "target_revision": {"$ref": "assessment.item.revision"}
            }},
            {"op": "set_assessment_state", "as": "retracted", "args": {
                "assessment_id": {"$ref": "assessment.item.id"},
                "expected_revision": {"$ref": "assessment.item.revision"},
                "state": "retracted", "reason": "A later review traced the identifier mismatch to the export."
            }},
            {"op": "set_goal_state", "as": "paused", "args": {
                "goal_id": goal.id, "expected_revision": {"$ref": "linked.item.revision"},
                "state": "paused", "reason": "The verified trace is unavailable."
            }},
            {"op": "set_task_state", "as": "cancelled", "args": {
                "task_id": task.id, "expected_revision": task.revision, "state": "cancelled",
                "reason": "There is no trace left to inspect."
            }},
            {"op": "finish_goal", "as": "finished", "args": {
                "goal_id": goal.id, "expected_revision": {"$ref": "paused.item.revision"},
                "state": "abandoned", "evaluation": "The regression result is unavailable.",
                "observation_ids": []
            }}
        ]
    })).unwrap();
    assert_eq!(result.results.len(), 7);
    let archived = decode::<EditResult<Observation>>(result.aliases["archived"].clone()).item;
    let assessment = decode::<CreateResult<Assessment>>(result.aliases["assessment"].clone()).item;
    let retracted = decode::<AssessmentStateResult>(result.aliases["retracted"].clone()).item;
    let cancelled = decode::<EditResult<Task>>(result.aliases["cancelled"].clone()).item;
    let finished = decode::<EditResult<Goal>>(result.aliases["finished"].clone()).item;
    assert_eq!(archived.state, ObservationState::Archived);
    assert_eq!(
        assessment.links,
        [RecordLink {
            relation: "based_on".into(),
            target_id: archived.id,
            target_revision: archived.revision,
        }]
    );
    assert_eq!(retracted.state, AssessmentState::Retracted);
    assert_eq!(cancelled.state, TaskState::Cancelled);
    assert_eq!(finished.state, GoalState::Abandoned);
    assert!(finished.links.contains(&RecordLink {
        relation: "informed_by".into(),
        target_id: assessment.id.clone(),
        target_revision: assessment.revision,
    }));
    assert_eq!(
        work.read_record(exact(&assessment.id, assessment.revision))
            .unwrap(),
        Record::Assessment(assessment)
    );
    assert_eq!(current(&work, &retracted.id), Record::Assessment(retracted));
    assert_eq!(current(&work, &goal.id), Record::Goal(finished));
    assert_receipt(&work, "evaluate-in-batch", PLANNER, "apply_batch", &result);
}
