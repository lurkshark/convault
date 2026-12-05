use std::sync::Mutex;

use super::*;

#[test]
fn test_vlt_029_plan_is_read_only_and_apply_checks_namespace_revision_and_mapping() {
    let root = TestDirectory::new();
    let source = Vault::initialize(&root.create_subdirectory("source")).unwrap();
    let path = root.create_subdirectory("destination");
    let destination = Vault::initialize(&path).unwrap();
    let competing = Vault::initialize(&root.create_subdirectory("competing")).unwrap();
    let input = source.session(SOURCE, Mode::Work);
    let evidence = input
        .add_observation(capture("adopt", "capture"))
        .unwrap()
        .item;
    let assessment = assess(
        &input,
        "decision",
        vec![basis(&evidence.id, evidence.revision)],
    );
    let batch = batch(&source, vec![portable(&assessment), portable(&evidence)]);
    let adopter = destination.session(DESTINATION, Mode::Work);
    let independent = Vault::open(&path).unwrap();
    let reader = independent.session(DESTINATION, Mode::Read);
    let observed = Mutex::new(Vec::<CommitReceipt>::new());
    let observe = |entry| observed.lock().unwrap().push(entry);
    let bound = adopter.with_invocation(Instant::now() + Duration::from_secs(10), &observe);
    let before = feed(&reader);
    let plan = bound.plan_import(&batch).expect("plan the work adoption");
    assert_eq!(plan.destination, identity(&destination));
    assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
    for id in [&evidence.id, &assessment.id] {
        let entry = action(&plan, ImportSubject::Record(id.clone()));
        assert_eq!(entry.action, ImportAction::Create);
        assert_eq!(entry.expected_revision, None);
    }
    mapped(&plan.versions, &basis(&evidence.id, evidence.revision));
    mapped(&plan.versions, &basis(&assessment.id, assessment.revision));
    assert!(
        reader
            .list_items(ListItems::default())
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(feed(&reader), before);
    assert!(observed.lock().unwrap().is_empty());

    let outside = competing.session(DESTINATION, Mode::Work);
    assert_conflict(
        &rejected(outside.apply_import(&batch, &plan, "wrong-vault")),
        ImportConflictCode::DestinationMismatch,
        ImportSubject::Batch,
    );
    assert!(
        outside
            .get_request_receipt("wrong-vault")
            .unwrap()
            .is_none()
    );
    assert!(
        outside
            .list_items(ListItems::default())
            .unwrap()
            .items
            .is_empty()
    );

    for (plan, code) in [
        (
            {
                let mut invalid = plan.clone();
                invalid.destination.change_log_epoch = competing.change_log_epoch().as_str().into();
                invalid
            },
            ImportConflictCode::DestinationMismatch,
        ),
        (
            {
                let mut invalid = plan.clone();
                invalid
                    .versions
                    .iter_mut()
                    .find(|entry| entry.source.item_id == evidence.id)
                    .unwrap()
                    .destination
                    .revision += 1;
                invalid
            },
            ImportConflictCode::InvalidVersionMapping,
        ),
    ] {
        let conflicts = rejected(bound.apply_import(&batch, &plan, "retry-adoption"));
        assert!(
            conflicts.iter().any(|conflict| conflict.code == code),
            "{conflicts:?}"
        );
        assert!(
            reader
                .get_request_receipt("retry-adoption")
                .unwrap()
                .is_none()
        );
        assert_eq!(feed(&reader), before);
        assert!(
            reader
                .list_items(ListItems::default())
                .unwrap()
                .items
                .is_empty()
        );
    }

    let mut changed = batch.clone();
    changed.snapshot.records[0].record["title"] = json!("Changed after review");
    assert_conflict(
        &rejected(bound.apply_import(&changed, &plan, "retry-adoption")),
        ImportConflictCode::BatchChanged,
        ImportSubject::Batch,
    );
    let denied = reader.apply_import(&batch, &plan, "retry-adoption");
    assert!(
        matches!(
            denied,
            Err(VaultError::CapabilityDenied {
                operation: "apply_import"
            })
        ),
        "{denied:?}"
    );
    assert_eq!(feed(&reader), before);
    assert!(observed.lock().unwrap().is_empty());

    let applied = bound.apply_import(&batch, &plan, "retry-adoption").unwrap();
    let mapped_basis = mapped(&applied.versions, &basis(&evidence.id, evidence.revision));
    let Record::Assessment(local) = reader.read_record(read(&assessment.id, None)).unwrap() else {
        panic!("expected adopted Assessment")
    };
    assert_eq!(
        local.links,
        [RecordLink {
            relation: "based_on".into(),
            target_id: evidence.id.clone(),
            target_revision: mapped_basis.revision,
        }]
    );
    assert_eq!(local.created_by, DESTINATION);
    assert_eq!(local.updated_by, DESTINATION);
    assert_eq!(local.content_updated_by, DESTINATION);
    assert_eq!(local.body, assessment.body);
    let local_capture = reader
        .read_item(&evidence.id, Some(mapped_basis.revision))
        .unwrap();
    assert_eq!(local_capture.body, evidence.body);
    assert_eq!(local_capture.payload, evidence.payload);
    let receipt = reader
        .get_request_receipt("retry-adoption")
        .unwrap()
        .unwrap();
    assert_eq!(receipt.operation, "apply_import");
    assert_eq!(receipt.actor, DESTINATION);
    assert_eq!(decode::<ImportResult>(receipt.result), applied);
    assert_eq!(
        observed.lock().unwrap().as_slice(),
        &[CommitReceipt {
            request_id: "retry-adoption".into(),
            operation: "apply_import",
            replayed: false
        }]
    );

    let after = feed(&reader);
    let repeated = bound.plan_import(&batch).unwrap();
    assert!(repeated.conflicts.is_empty(), "{:?}", repeated.conflicts);
    for id in [&evidence.id, &assessment.id] {
        let entry = action(&repeated, ImportSubject::Record(id.clone()));
        assert_eq!(entry.action, ImportAction::Unchanged);
        let local_revision = mapped(&applied.versions, &basis(id, 1)).revision;
        assert_eq!(entry.expected_revision, Some(local_revision));
    }
    assert_eq!(feed(&reader), after);
}

#[test]
fn test_vlt_029_foreign_handoff_rewrites_pins_and_supports_normal_reads_and_writes() {
    let root = TestDirectory::new();
    let source = Vault::initialize(&root.create_subdirectory("source")).unwrap();
    let path = root.create_subdirectory("destination");
    let destination = Vault::initialize(&path).unwrap();
    let fixture = history(&source);
    let source_worker = source.session(WORKER, Mode::Work);
    let source_feed = feed(&source_worker);
    let source_lease = source_worker
        .read_live_claim_with_clock(&fixture.held.task.id, &|| at(1))
        .unwrap();
    assert!(source_lease.is_some());
    let mut snapshot = export(&source.session(SOURCE, Mode::Read));
    for entry in snapshot
        .records
        .iter_mut()
        .filter(|entry| entry.record["id"] == fixture.support.id)
    {
        entry.extensions.insert(
            EXTENSION.into(),
            json!({"reviewed_text": entry.record["body"]}),
        );
    }
    let batch = ImportBatch {
        snapshot,
        adopt_policy: true,
    };

    let adopter = destination.session(DESTINATION, Mode::Policy);
    let plan = adopter.plan_import(&batch).unwrap();
    assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
    let result = adopter.apply_import(&batch, &plan, "handoff").unwrap();
    let independent = Vault::open(&path).unwrap();
    let reader = independent.session(DESTINATION, Mode::Read);
    assert_ne!(identity(&source), identity(&independent));
    assert_eq!(identity(&destination), identity(&independent));
    for entry in &batch.snapshot.records {
        let id = entry.record["id"].as_str().unwrap();
        let revision = entry.record["revision"].as_u64().unwrap();
        let local = mapped(&result.versions, &basis(id, revision));
        let imported = serde_json::to_value(
            reader
                .read_record(read(&local.item_id, Some(local.revision)))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(imported["body"], entry.record["body"]);
        assert_eq!(imported["kind"], entry.record["kind"]);
        assert_eq!(imported["title"], entry.record["title"]);
        assert_eq!(imported["created_by"], DESTINATION);
        assert_eq!(imported["content_updated_by"], DESTINATION);
        if entry.current
            && !entry
                .task
                .as_ref()
                .is_some_and(|task| task.import_requires_review)
        {
            let current =
                serde_json::to_value(reader.read_record(read(id, None)).unwrap()).unwrap();
            assert_eq!(current["revision"], local.revision);
        }
        let source_links: Vec<RecordLink> = decode(entry.record["links"].clone());
        let imported_links: Vec<RecordLink> = decode(imported["links"].clone());
        assert_eq!(imported_links.len(), source_links.len());
        for link in source_links {
            let target = mapped(
                &result.versions,
                &basis(&link.target_id, link.target_revision),
            );
            assert!(imported_links.contains(&RecordLink {
                relation: link.relation,
                target_id: target.item_id.clone(),
                target_revision: target.revision
            }));
        }
    }
    let reexport = export(&reader);
    for original in [&fixture.support, &fixture.current_support] {
        let local = mapped(&result.versions, &basis(&original.id, original.revision));
        let retained = version(&reexport, &local.item_id, local.revision);
        assert_eq!(
            retained.extensions[EXTENSION],
            json!({"reviewed_text": original.body})
        );
        assert!(retained.provenance.contains(&VersionProvenance {
            vault: identity(&source),
            revision: original.revision,
            content_revision: Some(original.content_revision),
            created_by: original.created_by.clone(),
            created_at: original.created_at.clone(),
            updated_by: original.updated_by.clone(),
            updated_at: original.updated_at.clone(),
            content_updated_by: Some(original.content_updated_by.clone()),
            content_updated_at: Some(original.content_updated_at.clone()),
        }));
    }

    let id = &fixture.held.task.id;
    let Record::Task(blocked) = reader.read_record(read(id, None)).unwrap() else {
        panic!("expected adopted Task")
    };
    assert_eq!(blocked.state, TaskState::Blocked);
    assert!(
        reader
            .read_state_reason(read(id, None))
            .unwrap()
            .is_some_and(|reason| !reason.trim().is_empty())
    );
    assert_eq!(
        reader.read_live_claim_with_clock(id, &|| at(1)).unwrap(),
        None
    );
    assert!(
        reader
            .read_task_execution(read(id, None))
            .unwrap()
            .claim_summary
            .is_none()
    );
    assert!(
        reader
            .get_request_receipt("active-private-receipt")
            .unwrap()
            .is_none()
    );
    assert!(
        reader
            .materializations("private-telemetry-invocation")
            .unwrap()
            .events
            .is_empty()
    );
    assert_eq!(
        source_worker
            .read_live_claim_with_clock(id, &|| at(1))
            .unwrap(),
        source_lease
    );
    assert_eq!(feed(&source_worker), source_feed);
    assert_eq!(
        reader
            .read_task_execution(read(&fixture.done.id, None))
            .unwrap()
            .result
            .unwrap()["summary"],
        RESULT
    );
    assert_eq!(
        reader
            .read_goal_resolution(read(&fixture.completed_goal.id, None))
            .unwrap()
            .unwrap()
            .evaluation,
        EVALUATION
    );

    let stored = reader.read_procedure(PROCEDURE, None).unwrap();
    assert_eq!(stored.code, fixture.procedure.code);
    assert_eq!(
        stored.summary.description,
        fixture.procedure.summary.description
    );
    assert_eq!(stored.summary.mode, Mode::Read);
    assert_eq!(
        stored.summary.source_hash,
        fixture.procedure.summary.source_hash
    );
    assert_eq!(stored.summary.created_by, DESTINATION);
    assert_eq!(reader.list_procedures().unwrap(), [stored.summary.clone()]);
    validate_procedure_args(&stored.summary.parameters, &json!({"label":null})).unwrap();
    let caller = independent.session(DESTINATION, Mode::Work);
    assert!(matches!(
        caller
            .with_procedure_mode(stored.summary.mode)
            .add_observation(capture("outside", "procedure-probe")),
        Err(VaultError::CapabilityDenied {
            operation: "add_observation"
        })
    ));

    let capture = caller
        .add_observation(capture("regression", "recapture"))
        .unwrap();
    assert!(!capture.created);
    assert_eq!(capture.item.id, fixture.evidence.id);
    let decision = mapped(
        &result.versions,
        &basis(&fixture.decision.id, fixture.decision.revision),
    );
    let dedup = caller
        .ensure_goal(EnsureGoal {
            assessment_refs: Some(vec![decision.clone()]),
            observation_ids: Some(vec![fixture.incoming.observation.id.clone()]),
            ..goal_args("follow-up", "reensure-goal")
        })
        .unwrap();
    assert!(!dedup.created && dedup.definition_matches);
    assert_eq!(dedup.item.id, fixture.active_goal.id);
    let dedup = caller
        .ensure_task(EnsureTask {
            request_id: "reensure-task".into(),
            ..task_args(&fixture.active_goal, "reconcile", 10)
        })
        .unwrap();
    assert!(!dedup.created && dedup.definition_matches);
    assert_eq!(dedup.item, blocked);

    assert!(matches!(
        caller.complete_task_with_clock(decode(json!({
            "task_id":id, "claim_token":fixture.held.claim.token,
            "result":{"summary":"stale source completion"}, "request_id":"stale-source-completion"
        })), &|| at(1)),
        Err(VaultError::ClaimReplaced {task_id}) if task_id == *id
    ));
    caller
        .set_task_state(SetTaskState {
            task_id: id.clone(),
            expected_revision: blocked.revision,
            state: OpenTaskState::Ready,
            reason: "Checked the external state.".into(),
            revoke_claim: false,
            request_id: "approve-reconciliation".into(),
        })
        .unwrap();
    let new_claim = claim(&caller, "destination-claim");
    assert_eq!(&new_claim.task.id, id);
    assert_ne!(new_claim.claim.token, fixture.held.claim.token);
    caller.complete_task_with_clock(decode(json!({
        "task_id":id, "claim_token":new_claim.claim.token,
        "result":{"summary":"Reconciled successfully."}, "request_id":"complete-reconciliation"
    })), &|| at(1)).unwrap();
    assert_eq!(claim(&caller, "claim-successor").task.id, fixture.ready.id);
}

#[test]
fn test_vlt_029_policy_adoption_is_explicit_and_apply_rechecks_bound_authority() {
    let root = TestDirectory::new();
    let source = Vault::initialize(&root.create_subdirectory("source")).unwrap();
    let destination = Vault::initialize(&root.create_subdirectory("destination")).unwrap();
    let author = source.session(SOURCE, Mode::Policy);
    let concern = policy(&author, PolicyKind::Concern, "retain-captures");
    let saved = author
        .save_procedure(procedure(
            "checkout.policy",
            0,
            Mode::Policy,
            "raise RuntimeError('invoked')",
            "save-policy",
        ))
        .unwrap();
    let mut batch = batch(&source, vec![portable(&concern)]);
    batch.snapshot.procedures.push(PortableProcedure {
        definition: saved.clone(),
        extensions: Map::new(),
        provenance: Vec::new(),
    });
    let editor = destination.session(DESTINATION, Mode::Policy);
    let work = editor.with_procedure_mode(Mode::Work);
    let before = feed(&editor);
    let staged = editor.plan_import(&batch).unwrap();
    for subject in [
        ImportSubject::Record(concern.id.clone()),
        ImportSubject::Procedure(saved.summary.alias.clone()),
    ] {
        assert_eq!(action(&staged, subject).action, ImportAction::Staged);
    }
    editor.apply_import(&batch, &staged, "stage").unwrap();
    assert!(matches!(editor.read_record(read(&concern.id, None)),
        Err(VaultError::MissingItem {item_id}) if item_id == concern.id));
    assert!(editor.list_procedures().unwrap().is_empty());
    assert_eq!(feed(&editor), before);

    batch.adopt_policy = true;
    let blocked = work.plan_import(&batch).unwrap();
    for subject in [
        ImportSubject::Record(concern.id.clone()),
        ImportSubject::Procedure(saved.summary.alias.clone()),
    ] {
        assert_conflict(
            &blocked.conflicts,
            ImportConflictCode::CapabilityDenied,
            subject,
        );
    }
    let authorized = editor.plan_import(&batch).unwrap();
    assert!(
        authorized.conflicts.is_empty(),
        "{:?}",
        authorized.conflicts
    );
    let conflicts = rejected(work.apply_import(&batch, &authorized, "adopt-policy"));
    assert!(
        conflicts
            .iter()
            .any(|conflict| conflict.code == ImportConflictCode::CapabilityDenied)
    );
    assert_eq!(feed(&editor), before);
    assert!(
        editor
            .get_request_receipt("adopt-policy")
            .unwrap()
            .is_none()
    );
    assert!(editor.list_procedures().unwrap().is_empty());
    editor
        .apply_import(&batch, &authorized, "adopt-policy")
        .unwrap();
    let Record::Policy(local) = editor.read_record(read(&concern.id, None)).unwrap() else {
        panic!("expected explicitly adopted policy")
    };
    assert_eq!(local.payload, concern.payload);
    assert_eq!(local.state, concern.state);
    let local_procedure = editor.read_procedure(&saved.summary.alias, None).unwrap();
    assert_eq!(local_procedure.summary.mode, Mode::Policy);
    assert_eq!(local_procedure.code, saved.code);
}

#[test]
fn test_vlt_029_invalid_batches_report_conflicts_and_keep_the_destination_quiet() {
    use ImportConflictCode::*;

    let root = TestDirectory::new();
    let source = Vault::initialize(&root.create_subdirectory("source")).unwrap();
    let destination = Vault::initialize(&root.create_subdirectory("destination")).unwrap();
    let input = source.session(SOURCE, Mode::Work);
    let capture_args = capture("validate", "capture");
    let capture = input.add_observation(capture_args.clone()).unwrap().item;
    let assessment = assess(&input, "review", vec![basis(&capture.id, capture.revision)]);
    let goal = input
        .ensure_goal(EnsureGoal {
            assessment_refs: Some(vec![basis(&assessment.id, assessment.revision)]),
            ..goal_args("validate-goal", "goal")
        })
        .unwrap()
        .item;
    let task = input
        .ensure_task(task_args(&goal, "validate-task", 0))
        .unwrap()
        .item;
    let alternate_goal = input
        .ensure_goal(goal_args("alternate", "alternate"))
        .unwrap()
        .item;
    let alternate_task = input
        .ensure_task(task_args(&alternate_goal, "other-task", 0))
        .unwrap()
        .item;
    let saved = input
        .save_procedure(procedure(PROCEDURE, 0, Mode::Read, "None", "save"))
        .unwrap();
    let mut valid = batch(
        &source,
        vec![
            portable(&capture),
            portable(&assessment),
            portable(&goal),
            portable(&task),
            portable(&alternate_goal),
            portable(&alternate_task),
        ],
    );
    valid.snapshot.procedures.push(PortableProcedure {
        definition: saved,
        extensions: Map::new(),
        provenance: Vec::new(),
    });
    let work = destination.session(DESTINATION, Mode::Work);
    let before = feed(&work);
    let valid_plan = work.plan_import(&valid).unwrap();
    assert!(
        valid_plan.conflicts.is_empty(),
        "{:?}",
        valid_plan.conflicts
    );

    let mut invalid_cases = Vec::new();
    let mut invalid = valid.clone();
    invalid
        .snapshot
        .records
        .push(invalid.snapshot.records[0].clone());
    invalid_cases.push((
        invalid,
        DuplicateIdentity,
        ImportSubject::Record(capture.id.clone()),
    ));
    let mut invalid = valid.clone();
    let mut extra_head = invalid.snapshot.records[0].clone();
    extra_head.record["revision"] = json!(capture.revision + 1);
    invalid.snapshot.records.push(extra_head);
    invalid_cases.push((
        invalid,
        DuplicateIdentity,
        ImportSubject::Record(capture.id.clone()),
    ));
    let mut invalid = valid.clone();
    invalid.snapshot.records[1].record["links"][0]["target_revision"] = json!(capture.revision + 1);
    invalid_cases.push((
        invalid,
        UnresolvedReference,
        ImportSubject::Record(assessment.id.clone()),
    ));
    let mut invalid = valid.clone();
    invalid.snapshot.records[2].record["links"][0]["target_id"] = json!(capture.id);
    invalid_cases.push((invalid, WrongKind, ImportSubject::Record(goal.id.clone())));
    let mut invalid = valid.clone();
    invalid.snapshot.records[0].record["payload"]["source"]["namespace"] = json!(" ");
    invalid_cases.push((
        invalid,
        InvalidRecord,
        ImportSubject::Record(capture.id.clone()),
    ));
    let mut invalid = valid.clone();
    invalid.snapshot.records[0].record["body"] = json!("Body that disagrees with the hash");
    invalid_cases.push((
        invalid,
        InvalidRecord,
        ImportSubject::Record(capture.id.clone()),
    ));
    let mut invalid = valid.clone();
    invalid.snapshot.records[2].record["payload"]["acceptance_criteria"] = json!("not an array");
    invalid_cases.push((
        invalid,
        InvalidRecord,
        ImportSubject::Record(goal.id.clone()),
    ));
    let mut invalid = valid.clone();
    invalid.snapshot.records[1].record["revision"] = json!(0);
    invalid_cases.push((
        invalid,
        InvalidRecord,
        ImportSubject::Record(assessment.id.clone()),
    ));
    for dependency in [&alternate_task, &task] {
        let mut invalid = valid.clone();
        let definition = &mut invalid.snapshot.records[3].record;
        definition["payload"]["depends_on"] = json!([dependency.id]);
        definition["links"]
            .as_array_mut()
            .unwrap()
            .push(json!(RecordLink {
                relation: "depends_on".into(),
                target_id: dependency.id.clone(),
                target_revision: dependency.revision,
            }));
        invalid_cases.push((
            invalid,
            DomainInvariant,
            ImportSubject::Record(task.id.clone()),
        ));
    }
    let mut invalid = valid.clone();
    invalid.snapshot.procedures[0].definition.summary.parameters = json!({"type":"array"});
    invalid_cases.push((
        invalid,
        InvalidProcedure,
        ImportSubject::Procedure(PROCEDURE.into()),
    ));

    for (input, code, subject) in invalid_cases {
        let mut invalid_plan = work.plan_import(&input).unwrap();
        assert_conflict(&invalid_plan.conflicts, code, subject);
        // Conflicts in a reviewed plan are caller-visible data. Clearing them
        // must never allow otherwise-valid entries to commit.
        invalid_plan.conflicts.clear();
        rejected(work.apply_import(&input, &invalid_plan, "invalid-retry"));
        assert!(work.get_request_receipt("invalid-retry").unwrap().is_none());
        assert_eq!(feed(&work), before);
        assert!(
            work.list_items(ListItems::default())
                .unwrap()
                .items
                .is_empty()
        );
        assert!(work.list_procedures().unwrap().is_empty());
    }

    let mut oversized = valid.clone();
    oversized.snapshot.records[0].extensions.insert(
        EXTENSION.into(),
        json!("é".repeat(SnapshotLimits::default().max_bytes / 2)),
    );
    assert!(matches!(
        work.plan_import(&oversized),
        Err(VaultError::ValidationError { field: "batch" })
    ));
    assert!(matches!(
        work.apply_import(&oversized, &valid_plan, "invalid-retry"),
        Err(VaultError::ValidationError { field: "batch" })
    ));
    assert_eq!(feed(&work), before);
    assert!(work.get_request_receipt("invalid-retry").unwrap().is_none());

    let concurrent = destination.session("concurrent-editor", Mode::Work);
    let conflicting = concurrent
        .ensure_goal(goal_args("validate-goal", "concurrent-goal"))
        .unwrap()
        .item;
    let conflicting_capture = concurrent
        .add_observation(AddObservation {
            body: "The same source key already belongs to a different capture.".into(),
            request_id: "concurrent-capture".into(),
            ..capture_args
        })
        .unwrap()
        .item;
    assert_ne!(conflicting.id, goal.id);
    let after_competing_write = feed(&work);
    let colliding_plan = work.plan_import(&valid).unwrap();
    assert_conflict(
        &colliding_plan.conflicts,
        BusinessKeyConflict,
        ImportSubject::Record(goal.id.clone()),
    );
    assert_conflict(
        &colliding_plan.conflicts,
        BusinessKeyConflict,
        ImportSubject::Record(capture.id.clone()),
    );
    rejected(work.apply_import(&valid, &valid_plan, "invalid-retry"));
    assert_eq!(feed(&work), after_competing_write);
    assert!(work.get_request_receipt("invalid-retry").unwrap().is_none());
    assert_eq!(
        work.read_record(read(&conflicting.id, None)).unwrap(),
        Record::Goal(conflicting)
    );
    assert!(matches!(work.read_item(&capture.id, None),
        Err(VaultError::MissingItem {item_id}) if item_id == capture.id));
    assert_eq!(
        work.read_item(&conflicting_capture.id, None).unwrap(),
        conflicting_capture
    );
    assert!(work.list_procedures().unwrap().is_empty());
}
