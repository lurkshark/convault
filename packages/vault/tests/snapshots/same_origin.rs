use super::*;

#[test]
fn test_vlt_030_applies_authored_edits_and_retains_extensions_workflow_and_receipts() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let author = vault.session(SOURCE, Mode::Policy);
    let editor = vault.session(DESTINATION, Mode::Work);
    let worker = vault.session(WORKER, Mode::Work);
    let evidence = author
        .add_observation(capture("decision", "capture-receipt"))
        .unwrap()
        .item;
    let assessment = assess(
        &author,
        "editable",
        vec![basis(&evidence.id, evidence.revision)],
    );
    let goal = author
        .ensure_goal(EnsureGoal {
            assessment_refs: Some(vec![basis(&assessment.id, assessment.revision)]),
            ..goal_args("held", "goal")
        })
        .unwrap()
        .item;
    let original_task = author
        .ensure_task(task_args(&goal, "held-task", 0))
        .unwrap()
        .item;
    let held = claim(&worker, "held-claim");
    let ownership = worker
        .read_live_claim_with_clock(&original_task.id, &|| at(1))
        .unwrap();
    let attempts = worker.list_task_attempts(&original_task.id).unwrap();
    let original_receipt = worker.get_request_receipt("held-claim").unwrap().unwrap();

    let mut draft = portable(&assessment);
    draft.record["body"] = json!("A revised explanation grounded in the same trace.");
    draft.extensions.insert(
        EXTENSION.into(),
        json!({"labels":["rechecked", "café"], "score":7}),
    );
    let draft = batch(&vault, vec![draft, portable(&evidence)]);
    let independent = Vault::open(&root.0).unwrap();
    let reader = independent.session(DESTINATION, Mode::Read);
    let before = feed(&reader);
    let plan = editor.plan_import(&draft).expect("plan a same-origin edit");
    assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
    let changed = action(&plan, ImportSubject::Record(assessment.id.clone()));
    assert_eq!(changed.action, ImportAction::Update);
    assert_eq!(changed.expected_revision, Some(assessment.revision));
    assert_eq!(
        action(&plan, ImportSubject::Record(evidence.id.clone())).action,
        ImportAction::Unchanged
    );
    assert_eq!(feed(&reader), before);

    editor.apply_import(&draft, &plan, "edit-snapshot").unwrap();
    let Record::Assessment(revised) = reader.read_record(read(&assessment.id, None)).unwrap()
    else {
        panic!("expected revised Assessment")
    };
    assert_eq!(revised.body, draft.snapshot.records[0].record["body"]);
    assert_eq!(revised.created_by, assessment.created_by);
    assert_eq!(revised.created_at, assessment.created_at);
    assert_eq!(revised.updated_by, DESTINATION);
    assert_eq!(revised.content_updated_by, DESTINATION);
    assert_eq!(revised.revision, assessment.revision + 1);
    assert_eq!(revised.content_revision, assessment.content_revision + 1);
    assert_ne!(revised.content_updated_at, assessment.content_updated_at);
    assert_eq!(revised.links, assessment.links);
    assert_eq!(revised.state, assessment.state);
    assert_eq!(
        reader
            .read_record(read(&assessment.id, Some(assessment.revision)))
            .unwrap(),
        Record::Assessment(assessment.clone())
    );
    assert_eq!(reader.read_item(&evidence.id, None).unwrap(), evidence);
    assert_eq!(
        reader.read_record(read(&goal.id, None)).unwrap(),
        Record::Goal(goal)
    );
    assert_eq!(
        reader.read_record(read(&original_task.id, None)).unwrap(),
        Record::Task(held.task)
    );
    assert_eq!(
        reader
            .read_live_claim_with_clock(&original_task.id, &|| at(1))
            .unwrap(),
        ownership
    );
    assert_eq!(
        reader.list_task_attempts(&original_task.id).unwrap(),
        attempts
    );
    assert_eq!(
        worker.get_request_receipt("held-claim").unwrap(),
        Some(original_receipt)
    );
    let changes = reader
        .changes(Changes {
            after: Some(before.through),
            ..Changes::default()
        })
        .unwrap();
    assert_eq!(
        changes.changes,
        [Change {
            item_id: assessment.id.clone(),
            kind: RecordKind::Assessment,
            revision: revised.revision,
        }]
    );
    assert_eq!(identity(&independent), draft.snapshot.origin);
    let snapshot = export(&reader);
    assert_eq!(
        version(&snapshot, &assessment.id, revised.revision).extensions,
        draft.snapshot.records[0].extensions
    );
    assert!(
        version(&snapshot, &assessment.id, assessment.revision)
            .extensions
            .is_empty()
    );
}

#[test]
fn test_vlt_030_rechecks_stale_edits_and_prevents_protected_changes() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let author = vault.session(SOURCE, Mode::Policy);
    let editor = vault.session(DESTINATION, Mode::Work);
    let worker = vault.session(WORKER, Mode::Work);
    let evidence = author
        .add_observation(capture("anchor", "capture"))
        .unwrap()
        .item;
    let concern = policy(&author, PolicyKind::Concern, "guidance");
    let assessment = assess(
        &author,
        "concurrent-assessment",
        vec![basis(&evidence.id, evidence.revision)],
    );
    let goal = author
        .ensure_goal(goal_args("claimed", "goal"))
        .unwrap()
        .item;
    let task = author
        .ensure_task(task_args(&goal, "claimed-task", 10))
        .unwrap()
        .item;
    let held = claim(&worker, "claim");
    let ownership = worker
        .read_live_claim_with_clock(&task.id, &|| at(1))
        .unwrap();
    let original_receipt = worker.get_request_receipt("claim").unwrap().unwrap();
    let original_capture_receipt = author.get_request_receipt("capture").unwrap().unwrap();
    let mut edited_goal = portable(&goal);
    edited_goal.record["payload"]["rationale"] = json!("Revisit when the trace is ready.");
    let mut draft = portable(&assessment);
    draft.record["body"] = json!("A proposed edit from the old export.");
    let stale = batch(&vault, vec![edited_goal.clone(), draft]);
    let plan = editor.plan_import(&stale).unwrap();
    assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
    let independent = Vault::open(&root.0).unwrap();
    let concurrent = independent.session("concurrent-editor", Mode::Work);
    let revised = edit(
        &concurrent,
        &assessment.id,
        assessment.revision,
        json!({"body":"The independent writer already updated the evidence."}),
        "concurrent-edit",
    );
    let before = feed(&concurrent);
    let stale_plan = editor.plan_import(&stale).unwrap();
    assert_conflict(
        &stale_plan.conflicts,
        ImportConflictCode::StaleRevision,
        ImportSubject::Record(assessment.id.clone()),
    );
    assert_conflict(
        &rejected(editor.apply_import(&stale, &plan, "failed-edit")),
        ImportConflictCode::StaleRevision,
        ImportSubject::Record(assessment.id.clone()),
    );
    assert_eq!(feed(&editor), before);
    assert!(editor.get_request_receipt("failed-edit").unwrap().is_none());
    assert_eq!(
        editor.read_record(read(&assessment.id, None)).unwrap(),
        revised
    );
    assert_eq!(
        editor.read_record(read(&goal.id, None)).unwrap(),
        Record::Goal(goal.clone())
    );

    let mut policy_edit = portable(&concern);
    policy_edit.record["payload"]["instruction"] = json!("Replace the existing policy.");
    let mut unauthorized = batch(&vault, vec![edited_goal, policy_edit]);
    unauthorized.adopt_policy = true;
    let denied = editor.plan_import(&unauthorized).unwrap();
    assert_conflict(
        &denied.conflicts,
        ImportConflictCode::CapabilityDenied,
        ImportSubject::Record(concern.id.clone()),
    );
    rejected(editor.apply_import(&unauthorized, &denied, "failed-edit"));
    assert_eq!(feed(&editor), before);
    assert!(editor.get_request_receipt("failed-edit").unwrap().is_none());

    let reject_or_preserve = |records, request_id| {
        let protected = batch(&vault, records);
        let checked = editor.plan_import(&protected).unwrap();
        if editor
            .apply_import(&protected, &checked, request_id)
            .is_err()
        {
            assert!(editor.get_request_receipt(request_id).unwrap().is_none());
        }
        assert_eq!(feed(&editor), before, "{request_id}");
    };
    let mut observation_edit = portable(&evidence);
    observation_edit.record["title"] = json!("Forged capture title");
    reject_or_preserve(vec![observation_edit], "immutable-observation");

    let mut claimed = portable(&held.task);
    claimed.task = Some(PortableTaskDetails {
        import_requires_review: true,
        ..Default::default()
    });
    let unedited = batch(&vault, vec![claimed.clone(), portable(&goal)]);
    let unedited_plan = editor.plan_import(&unedited).unwrap();
    assert!(
        unedited_plan.conflicts.is_empty(),
        "{:?}",
        unedited_plan.conflicts
    );
    assert_eq!(
        action(&unedited_plan, ImportSubject::Record(task.id.clone())).action,
        ImportAction::Unchanged
    );
    claimed.record["payload"]["action"] = json!("Replace the action under a live claim.");
    reject_or_preserve(vec![claimed, portable(&goal)], "claimed-task-definition");

    for (field, forged) in [
        ("created_by", json!("forged-author")),
        ("updated_at", json!("2000-01-01T00:00:00Z")),
        ("content_revision", json!(goal.content_revision + 500)),
        ("state", json!("paused")),
    ] {
        let mut forged_goal = portable(&goal);
        forged_goal.record[field] = forged;
        reject_or_preserve(vec![forged_goal], field);
    }
    assert_eq!(
        editor.read_record(read(&goal.id, None)).unwrap(),
        Record::Goal(goal)
    );
    assert_eq!(editor.read_item(&evidence.id, None).unwrap(), evidence);
    assert_eq!(
        editor.read_record(read(&concern.id, None)).unwrap(),
        Record::Policy(concern)
    );
    assert_eq!(
        editor.read_record(read(&task.id, None)).unwrap(),
        Record::Task(held.task)
    );
    assert_eq!(
        worker
            .read_live_claim_with_clock(&task.id, &|| at(1))
            .unwrap(),
        ownership
    );
    assert_eq!(
        worker.get_request_receipt("claim").unwrap(),
        Some(original_receipt)
    );
    assert_eq!(
        author.get_request_receipt("capture").unwrap(),
        Some(original_capture_receipt)
    );
    assert_eq!(identity(&independent), stale.snapshot.origin);
}
