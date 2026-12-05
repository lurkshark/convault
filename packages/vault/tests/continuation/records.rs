use super::*;

fn assessment(
    session: &VaultSession<'_>,
    key: &str,
    observation: Option<&Observation>,
) -> Assessment {
    let basis = observation.map_or_else(Vec::new, |item| {
        vec![BasisRef {
            item_id: item.id.clone(),
            revision: item.revision,
        }]
    });
    session
        .create_assessment(CreateAssessment {
            title: key.into(),
            conclusion: "An empty response triggers the retry.".into(),
            body: "The recorded output shows the retry after the empty response.".into(),
            basis,
            scope: "Checkout".into(),
            uncertainty: "One synthetic run".into(),
            basis_note: "Working hypothesis while the trace is reviewed.".into(),
            tags: None,
            request_id: key.into(),
        })
        .unwrap()
        .item
}

#[test]
fn test_vlt_017_archiving_preserves_capture_and_exact_revision_pages() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(WORKER, Mode::Work);
    let original = work.add_observation(capture("original")).unwrap().item;
    let to_archive = SetObservationState {
        item_id: original.id.clone(),
        expected_revision: original.revision,
        state: ObservationState::Archived,
        request_id: "archive".into(),
    };
    assert!(matches!(
        vault
            .session(WORKER, Mode::Read)
            .set_observation_state(to_archive.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "set_observation_state"
        })
    ));
    let archived = work.set_observation_state(to_archive.clone()).unwrap().item;
    assert_eq!(archived.state, ObservationState::Archived);
    assert_eq!(archived.revision, original.revision + 1);
    assert_eq!(archived.body, original.body);
    assert_eq!(archived.payload, original.payload);
    assert_eq!(archived.content_revision, original.content_revision);
    assert_eq!(archived.content_updated_at, original.content_updated_at);
    let before = feed(&work);
    let mut restore = SetObservationState {
        state: ObservationState::Recorded,
        request_id: "restore".into(),
        ..to_archive
    };
    assert_revision_conflict(
        work.set_observation_state(restore.clone()),
        &original.id,
        original.revision,
        archived.revision,
    );
    assert_no_receipt(&work, "restore");
    assert_eq!(feed(&work), before);
    restore.expected_revision = archived.revision;
    let restored = work.set_observation_state(restore).unwrap().item;
    assert_eq!(restored.state, ObservationState::Recorded);
    assert_eq!(restored.revision, archived.revision + 1);
    assert_eq!(restored.payload, original.payload);
    assert_eq!(restored.content_revision, original.content_revision);

    let reopened = Vault::open(&root.0).unwrap();
    let reader = reopened.session(OTHER, Mode::Read);
    assert_eq!(reader.read_item(&original.id, None).unwrap(), restored);
    let mut query = ListRevisions {
        item_id: original.id.clone(),
        cursor: None,
        limit: 1,
    };
    assert_field(
        reader.list_revisions(ListRevisions {
            limit: 0,
            ..query.clone()
        }),
        "limit",
    );
    assert_field(
        reader.list_revisions(ListRevisions {
            limit: 201,
            ..query.clone()
        }),
        "limit",
    );
    let mut revisions = Vec::new();
    for index in 0..3 {
        let page = reader.list_revisions(query.clone()).unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, original.id);
        assert_eq!(page.items[0].kind, RecordKind::Observation);
        assert_eq!(page.has_more, index < 2);
        revisions.push(page.items[0].revision);
        query.cursor = page.next_cursor;
        assert!(query.cursor.is_some() || index == 2);
    }
    revisions.sort();
    assert_eq!(
        revisions,
        [original.revision, archived.revision, restored.revision]
    );
    for expected in [original, archived, restored] {
        assert_eq!(
            reader
                .read_item(&expected.id, Some(expected.revision))
                .unwrap(),
            expected
        );
        assert_eq!(
            reader
                .read_record(exact(&expected.id, expected.revision))
                .unwrap(),
            Record::Observation(expected)
        );
    }
}

#[test]
fn test_vlt_017_basis_and_informed_by_links_preserve_explicit_versions() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(WORKER, Mode::Work);
    let first = work.add_observation(capture("first-basis")).unwrap().item;
    let second = work.add_observation(capture("second-basis")).unwrap().item;
    let original = assessment(&work, "interpretation", Some(&first));
    let mut edit = UpdateItem {
        item_id: original.id.clone(),
        expected_revision: original.revision,
        patch: fields(json!({"basis": [{"item_id": second.id, "revision": second.revision + 1}]})),
        request_id: "replace-basis".into(),
    };
    let before = feed(&work);
    assert!(matches!(
        work.update_item(edit.clone()),
        Err(VaultError::MissingRevision { item_id, revision }) if item_id == second.id && revision == second.revision + 1
    ));
    assert_eq!(feed(&work), before);
    assert_no_receipt(&work, "replace-basis");
    edit.patch = fields(json!({
        "basis": [{"item_id": second.id, "revision": second.revision}],
        "body": "The second capture contains the complete retry trace."
    }));
    let Record::Assessment(replaced) = work.update_item(edit.clone()).unwrap().item else {
        panic!("expected revised Assessment")
    };
    assert_eq!(
        replaced.links,
        [RecordLink {
            relation: "based_on".into(),
            target_id: second.id.clone(),
            target_revision: second.revision,
        }]
    );
    assert_eq!(replaced.body, edit.patch["body"].as_str().unwrap());
    assert_eq!(replaced.content_revision, original.content_revision + 1);
    assert_ne!(replaced.content_updated_at, original.content_updated_at);
    assert_eq!(
        work.read_record(exact(&original.id, original.revision))
            .unwrap(),
        Record::Assessment(original.clone())
    );
    assert_revision_conflict(
        work.update_item(UpdateItem {
            request_id: "stale-basis".into(),
            ..edit
        }),
        &original.id,
        original.revision,
        replaced.revision,
    );

    let based_on = LinkItems {
        source_id: replaced.id.clone(),
        expected_revision: replaced.revision,
        relation: "based_on".into(),
        target_id: first.id.clone(),
        target_revision: None,
        request_id: "add-link".into(),
    };
    assert_field(work.link_items(based_on.clone()), "target_revision");
    let Record::Assessment(linked) = work
        .link_items(LinkItems {
            target_revision: Some(first.revision),
            ..based_on
        })
        .unwrap()
        .item
    else {
        panic!("expected Assessment")
    };
    assert_eq!(linked.content_revision, replaced.content_revision + 1);
    assert!(linked.links.contains(&original.links[0]));

    let goal = work.ensure_goal(goal_args("use-assessment")).unwrap().item;
    let use_assessment = LinkItems {
        source_id: goal.id.clone(),
        expected_revision: goal.revision,
        relation: "informed_by".into(),
        target_id: original.id.clone(),
        target_revision: None,
        request_id: "pin-interpretation".into(),
    };
    let before_link = feed(&work);
    assert_field(work.link_items(use_assessment.clone()), "target_revision");
    assert!(
        work.link_items(LinkItems {
            target_id: first.id,
            target_revision: Some(first.revision),
            ..use_assessment.clone()
        })
        .is_err()
    );
    assert_no_receipt(&work, "pin-interpretation");
    assert_eq!(feed(&work), before_link);
    let Record::Goal(linked_goal) = work
        .link_items(LinkItems {
            target_revision: Some(original.revision),
            ..use_assessment
        })
        .unwrap()
        .item
    else {
        panic!("expected Goal")
    };
    assert!(linked_goal.links.contains(&RecordLink {
        relation: "informed_by".into(),
        target_id: original.id,
        target_revision: original.revision,
    }));
    assert_eq!(
        work.read_record(exact(&goal.id, goal.revision)).unwrap(),
        Record::Goal(goal)
    );
}

#[test]
fn test_vlt_017_supersession_and_retraction_are_revision_checked_and_atomic() {
    let root = TestDirectory::new();
    let selected = root.create_subdirectory("selected");
    let vault = Vault::initialize(&selected).unwrap();
    let foreign_vault = Vault::initialize(&root.create_subdirectory("foreign")).unwrap();
    let work = vault.session(WORKER, Mode::Work);
    let reader = vault.session(WORKER, Mode::Read);
    let original = assessment(&work, "original-hypothesis", None);
    let successor = assessment(&work, "replacement-hypothesis", None);
    let third = assessment(&work, "discarded-hypothesis", None);
    let foreign = assessment(
        &foreign_vault.session(WORKER, Mode::Work),
        "foreign-hypothesis",
        None,
    );
    let unrelated = work.add_observation(capture("unrelated")).unwrap().item;
    let supersede = SetAssessmentState {
        assessment_id: original.id.clone(),
        expected_revision: original.revision,
        state: AssessmentDecision::Superseded,
        reason: "A second trace supports the replacement.".into(),
        replacement_id: Some(successor.id.clone()),
        expected_replacement_revision: Some(successor.revision),
        request_id: "supersede".into(),
    };
    let retract = SetAssessmentState {
        assessment_id: third.id.clone(),
        expected_revision: third.revision,
        state: AssessmentDecision::Retracted,
        reason: "The trace was recorded in a different environment.".into(),
        replacement_id: None,
        expected_replacement_revision: None,
        request_id: "retract".into(),
    };
    let before = feed(&work);
    assert!(matches!(
        reader.set_assessment_state(retract.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "set_assessment_state"
        })
    ));
    assert_field(
        work.set_assessment_state(SetAssessmentState {
            reason: " ".into(),
            ..retract.clone()
        }),
        "reason",
    );
    for invalid in [
        SetAssessmentState {
            replacement_id: Some(successor.id.clone()),
            ..retract.clone()
        },
        SetAssessmentState {
            expected_replacement_revision: Some(successor.revision),
            ..retract.clone()
        },
        SetAssessmentState {
            replacement_id: Some(original.id.clone()),
            ..supersede.clone()
        },
        SetAssessmentState {
            replacement_id: Some(unrelated.id),
            ..supersede.clone()
        },
        SetAssessmentState {
            replacement_id: None,
            ..supersede.clone()
        },
        SetAssessmentState {
            expected_replacement_revision: None,
            ..supersede.clone()
        },
    ] {
        work.set_assessment_state(invalid)
            .expect_err("reject invalid Assessment lifecycle arguments");
    }
    assert!(matches!(
        work.set_assessment_state(SetAssessmentState { replacement_id: Some(foreign.id.clone()), ..supersede.clone() }),
        Err(VaultError::MissingItem { item_id }) if item_id == foreign.id
    ));
    assert_revision_conflict(
        work.set_assessment_state(SetAssessmentState {
            expected_revision: original.revision + 1,
            ..supersede.clone()
        }),
        &original.id,
        original.revision + 1,
        original.revision,
    );
    assert_revision_conflict(
        work.set_assessment_state(SetAssessmentState {
            expected_replacement_revision: Some(successor.revision + 1),
            ..supersede.clone()
        }),
        &successor.id,
        successor.revision + 1,
        successor.revision,
    );

    work.link_items(LinkItems {
        source_id: successor.id.clone(),
        expected_revision: successor.revision,
        relation: "supersedes".into(),
        target_id: original.id.clone(),
        target_revision: Some(original.revision),
        request_id: "generic-supersede".into(),
    })
    .expect_err("Assessment supersession requires the atomic lifecycle command");
    for item in [&original, &successor, &third] {
        assert_eq!(current(&reader, &item.id), Record::Assessment(item.clone()));
        assert!(matches!(
            reader.read_record(exact(&item.id, item.revision + 1)),
            Err(VaultError::MissingRevision { .. })
        ));
    }
    assert_eq!(feed(&reader), before);
    for key in ["supersede", "retract", "generic-supersede"] {
        assert_no_receipt(&work, key);
    }

    let superseded = work.set_assessment_state(supersede.clone()).unwrap();
    let replacement = superseded.replacement.as_ref().unwrap();
    assert_eq!(superseded.item.id, original.id);
    assert_eq!(superseded.item.state, AssessmentState::Superseded);
    assert_eq!(superseded.item.revision, original.revision + 1);
    assert_eq!(replacement.id, successor.id);
    assert_eq!(replacement.state, AssessmentState::Active);
    assert_eq!(replacement.revision, successor.revision + 1);
    let supersession_link = replacement
        .links
        .iter()
        .find(|link| link.relation == "supersedes")
        .unwrap();
    assert_eq!(supersession_link.target_id, original.id);
    assert!(matches!(
        reader.read_record(exact(&original.id, supersession_link.target_revision)).unwrap(),
        Record::Assessment(item) if item.id == original.id
    ));
    let retracted = work.set_assessment_state(retract.clone()).unwrap();
    assert_eq!(retracted.item.id, third.id);
    assert_eq!(retracted.item.state, AssessmentState::Retracted);
    assert!(retracted.replacement.is_none());

    let independent = Vault::open(&selected).unwrap();
    let fresh_work = independent.session(WORKER, Mode::Work);
    let committed = feed(&fresh_work);
    assert_eq!(
        fresh_work.set_assessment_state(supersede.clone()).unwrap(),
        superseded
    );
    assert_receipt(
        &fresh_work,
        "supersede",
        WORKER,
        "set_assessment_state",
        &superseded,
    );
    assert_receipt(
        &fresh_work,
        "retract",
        WORKER,
        "set_assessment_state",
        &retracted,
    );
    for (result, args) in [(&superseded.item, &supersede), (&retracted.item, &retract)] {
        assert_eq!(
            fresh_work
                .read_state_reason(exact(&result.id, result.revision))
                .unwrap()
                .as_deref(),
            Some(args.reason.as_str())
        );
        fresh_work
            .update_item(UpdateItem {
                item_id: result.id.clone(),
                expected_revision: result.revision,
                patch: fields(json!({"conclusion": "Try to edit terminal history."})),
                request_id: "terminal-edit".into(),
            })
            .expect_err("terminal assessments cannot be edited");
    }
    fresh_work
        .set_assessment_state(SetAssessmentState {
            assessment_id: replacement.id.clone(),
            expected_revision: replacement.revision,
            replacement_id: Some(retracted.item.id.clone()),
            expected_replacement_revision: Some(retracted.item.revision),
            request_id: "terminal-replacement".into(),
            ..supersede
        })
        .expect_err("a retracted Assessment cannot be the successor");
    assert_eq!(
        current(&fresh_work, &replacement.id),
        Record::Assessment(replacement.clone())
    );
    assert_eq!(
        current(&fresh_work, &retracted.item.id),
        Record::Assessment(retracted.item)
    );
    assert_no_receipt(&fresh_work, "terminal-replacement");
    assert_no_receipt(&fresh_work, "terminal-edit");
    assert_eq!(feed(&fresh_work), committed);
    assert_eq!(
        fresh_work
            .read_record(exact(&successor.id, successor.revision))
            .unwrap(),
        Record::Assessment(successor)
    );
    assert_eq!(
        fresh_work
            .read_record(exact(&original.id, original.revision))
            .unwrap(),
        Record::Assessment(original)
    );
}

#[test]
fn test_vlt_017_linking_cannot_edit_policy_without_authority() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let policy = vault.session("policy-editor", Mode::Policy);
    let work = vault.session(WORKER, Mode::Work);
    let concern = policy
        .create_policy_item(CreatePolicyItem {
            kind: PolicyKind::Concern,
            title: "Checkout reliability".into(),
            instruction: "Keep the trace available for review.".into(),
            scope: None,
            request_id: "concern".into(),
        })
        .unwrap()
        .item;
    let basis = assessment(&work, "hypothesis", None);
    let before = feed(&work);
    work.link_items(LinkItems {
        source_id: concern.id.clone(),
        expected_revision: concern.revision,
        relation: "informed_by".into(),
        target_id: basis.id,
        target_revision: Some(basis.revision),
        request_id: "policy-link".into(),
    })
    .expect_err("work mode cannot edit policy through the linker");
    assert!(matches!(
        work.update_policy_item(UpdatePolicyItem {
            item_id: concern.id.clone(),
            expected_revision: concern.revision,
            patch: fields(json!({"instruction": "Replace the existing instruction."})),
            request_id: "policy-edit".into(),
        }),
        Err(VaultError::CapabilityDenied {
            operation: "update_policy_item"
        })
    ));
    assert_eq!(feed(&work), before);
    assert_eq!(current(&work, &concern.id), Record::Policy(concern));
    assert_no_receipt(&work, "policy-link");
    assert_no_receipt(&work, "policy-edit");
}
