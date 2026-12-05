use std::env;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Barrier;
use std::thread;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use vault::{
    AddObservation, AssessmentState, BasisRef, Changes, CreateAssessment, CreatePolicyItem,
    EditResult, EnsureGoal, EnsureResult, EnsureTask, Goal, GoalState, IngestCreated,
    IngestTrigger, ItemState, ListItems, Mode, Observation, PolicyKind, PolicyState, ReadItem,
    Record, RecordKind, RecordLink, RecordTriage, SourceRef, TaskState, TriageDisposition,
    TriggerState, UpdateItem, UpdatePolicyItem, Vault, VaultError, VaultSession,
};

mod support;
use support::TestDirectory;

const PLANNER: &str = "process:planner";
const REVIEWER: &str = "process:reviewer";

fn source() -> SourceRef {
    SourceRef {
        service: "sentry".into(),
        namespace: "example/payments".into(),
        object_type: "issue".into(),
        object_id: "CHECKOUT-42".into(),
    }
}

fn event(request_id: &str) -> IngestTrigger {
    IngestTrigger {
        source: source(),
        episode_key: "initial".into(),
        title: "Checkout timeout".into(),
        body: "Checkout timed out waiting for a gateway response.".into(),
        source_version: Some("event-1".into()),
        capture_selector: "full".into(),
        captured_at: None,
        source_occurred_at: None,
        source_url: None,
        is_partial: false,
        request_id: request_id.into(),
    }
}

fn capture(session: &VaultSession<'_>, version: &str) -> Observation {
    let args = event(version);
    session
        .add_observation(AddObservation {
            title: args.title,
            body: args.body,
            source: args.source,
            source_version: Some(version.into()),
            capture_selector: args.capture_selector,
            captured_at: args.captured_at,
            source_occurred_at: args.source_occurred_at,
            source_url: args.source_url,
            is_partial: args.is_partial,
            request_id: args.request_id,
        })
        .expect("capture original evidence through the Observation API")
        .item
}

fn hypothesis(request_id: &str, basis: Vec<BasisRef>) -> CreateAssessment {
    CreateAssessment {
        title: "Possible retry regression".into(),
        conclusion: "An empty gateway response may trigger repeated retries.".into(),
        body: "The retries immediately followed an empty gateway response.".into(),
        basis,
        scope: "The production checkout path at the time of the capture.".into(),
        uncertainty: "An upstream service outage also explains the event.".into(),
        basis_note: String::new(),
        tags: Some(vec!["hypothesis".into()]),
        request_id: request_id.into(),
    }
}

fn goal(request_id: &str, key: &str) -> EnsureGoal {
    EnsureGoal {
        dedupe_key: key.into(),
        title: "Diagnose the checkout timeout".into(),
        outcome: "A supported diagnosis and a tested fix.".into(),
        acceptance_criteria: vec![
            "Cite the failure evidence.".into(),
            "Verify the fix.".into(),
        ],
        rationale: "Reduce recurring failures.".into(),
        trigger_ids: None,
        concern_ids: None,
        observation_ids: None,
        assessment_refs: None,
        request_id: request_id.into(),
    }
}

fn task(request_id: &str, goal_id: &str) -> EnsureTask {
    EnsureTask {
        goal_id: goal_id.into(),
        dedupe_key: "investigate".into(),
        title: "Investigate the reported timeout".into(),
        action: "Inspect the captured event and checkout retry path.".into(),
        expected_result: "A diagnosis with evidence or a precise follow-up question.".into(),
        depends_on: None,
        required_capabilities: Some(vec!["repository-read".into(), "sentry-read".into()]),
        priority: 0,
        not_before: None,
        request_id: request_id.into(),
    }
}

fn policy(request_id: &str, kind: PolicyKind) -> CreatePolicyItem {
    CreatePolicyItem {
        kind,
        title: "Production checkout guidance".into(),
        instruction: "Investigate checkout timeouts without changing production.".into(),
        scope: Some(fields(
            json!({"project": "checkout", "environment": ["production"]}),
        )),
        request_id: request_id.into(),
    }
}

fn fields(value: Value) -> serde_json::Map<String, Value> {
    match value {
        Value::Object(fields) => fields,
        other => panic!("expected an object fixture, got {other:?}"),
    }
}

fn read(session: &VaultSession<'_>, id: &str, revision: Option<u64>) -> Record {
    session
        .read_record(ReadItem {
            item_id: id.into(),
            revision,
        })
        .expect("read persisted record")
}

fn reference(id: &str, revision: u64) -> BasisRef {
    BasisRef {
        item_id: id.into(),
        revision,
    }
}

fn link(relation: &str, target_id: &str, target_revision: u64) -> RecordLink {
    RecordLink {
        relation: relation.into(),
        target_id: target_id.into(),
        target_revision,
    }
}

fn assert_receipt(
    session: &VaultSession<'_>,
    request_id: &str,
    operation: &str,
    result: &impl Serialize,
) {
    let receipt = session
        .get_request_receipt(request_id)
        .unwrap()
        .expect("recover the original mutation result");
    assert_eq!(receipt.request_id, request_id);
    assert_eq!(receipt.operation, operation);
    assert_eq!(receipt.result, serde_json::to_value(result).unwrap());
}

#[test]
fn test_vlt_006_episode_and_capture_have_independent_keys() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(PLANNER, Mode::Work);
    let established = capture(&work, "event-1");
    let first = work
        .ingest_trigger(event("initial-ingest"))
        .expect("ingest a Sentry episode");
    assert_eq!(
        first.created,
        IngestCreated {
            trigger: true,
            observation: false
        }
    );
    assert_eq!(first.observation, established);
    assert_eq!(first.trigger.kind, RecordKind::Trigger);
    assert_eq!(first.trigger.state, TriggerState::Open);
    assert_eq!(first.trigger.payload.source, source());
    assert_eq!(first.trigger.payload.episode_key, "initial");
    assert_eq!(
        first.trigger.payload.observation_ids,
        [established.id.clone()]
    );
    assert_eq!(
        first.trigger.links,
        [link("evidenced_by", &established.id, established.revision)]
    );

    let other = Vault::open(&root.0).unwrap();
    let collector = other.session(REVIEWER, Mode::Work);
    let repeat = collector.ingest_trigger(event("same-episode")).unwrap();
    assert_eq!(
        repeat.created,
        IngestCreated {
            trigger: false,
            observation: false
        }
    );
    assert_eq!(repeat.trigger, first.trigger);
    assert_eq!(repeat.observation, first.observation);

    let follow_up = IngestTrigger {
        source_version: Some("event-2".into()),
        body: "A new occurrence includes a retry stack.".into(),
        ..event("follow-up")
    };
    let extended = collector.ingest_trigger(follow_up.clone()).unwrap();
    assert_eq!(
        extended.created,
        IngestCreated {
            trigger: false,
            observation: true
        }
    );
    assert_eq!(extended.trigger.id, first.trigger.id);
    assert!(extended.trigger.revision > first.trigger.revision);
    assert_ne!(extended.observation.id, established.id);
    assert_eq!(extended.observation.body, follow_up.body);
    assert_receipt(&collector, "follow-up", "ingest_trigger", &extended);
    assert_eq!(extended.trigger.payload.observation_ids.len(), 2);
    assert!(
        extended
            .trigger
            .payload
            .observation_ids
            .contains(&established.id)
    );
    assert!(
        extended
            .trigger
            .payload
            .observation_ids
            .contains(&extended.observation.id)
    );
    assert_eq!(extended.trigger.links.len(), 2);
    assert!(extended.trigger.links.contains(&link(
        "evidenced_by",
        &extended.observation.id,
        extended.observation.revision
    )));
    assert_eq!(
        work.ingest_trigger(IngestTrigger {
            request_id: "repeat-follow-up".into(),
            ..follow_up
        })
        .unwrap()
        .trigger,
        extended.trigger
    );
    assert_eq!(
        work.read_item(&established.id, Some(established.revision))
            .unwrap(),
        established
    );

    let reopened = collector
        .ingest_trigger(IngestTrigger {
            episode_key: "reopen-2".into(),
            ..event("reopened")
        })
        .unwrap();
    assert_eq!(
        reopened.created,
        IngestCreated {
            trigger: true,
            observation: false
        }
    );
    assert_ne!(reopened.trigger.id, first.trigger.id);
    assert_eq!(reopened.observation, established);

    let mut sources = [source(), source(), source(), source()];
    sources[0].service = "logs".into();
    sources[1].namespace = "example/staging".into();
    sources[2].object_type = "event".into();
    sources[3].object_id = "CHECKOUT-43".into();
    let mut ids = vec![first.trigger.id, reopened.trigger.id];
    for (index, source) in sources.into_iter().enumerate() {
        let distinct = collector
            .ingest_trigger(IngestTrigger {
                source,
                ..event(&format!("source-part-{index}"))
            })
            .unwrap();
        assert!(distinct.created.trigger);
        assert!(!ids.contains(&distinct.trigger.id));
        ids.push(distinct.trigger.id);
    }
}

#[test]
fn test_vlt_006_conflicting_capture_leaves_no_episode_or_receipt() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(PLANNER, Mode::Work);
    let original = capture(&work, "event-1");
    let corrected = IngestTrigger {
        episode_key: "reopen-2".into(),
        ..event("retry")
    };
    let conflict = work
        .ingest_trigger(IngestTrigger {
            body: "Different content under the existing explicit source version.".into(),
            ..corrected.clone()
        })
        .expect_err("reject conflicting body");
    assert!(
        matches!(conflict, VaultError::SourceVersionConflict { item_id } if item_id == original.id)
    );

    let reopened = Vault::open(&root.0).unwrap();
    let work = reopened.session(PLANNER, Mode::Work);
    let changes = work.changes(Changes::default()).unwrap().changes;
    assert!(changes.iter().all(|change| {
        change.kind == RecordKind::Observation
            && change.item_id == original.id
            && change.revision == original.revision
    }));
    assert!(work.get_request_receipt("retry").unwrap().is_none());
    assert!(
        work.list_items(ListItems {
            kind: Some(RecordKind::Trigger),
            ..Default::default()
        })
        .unwrap()
        .items
        .is_empty()
    );
    assert_eq!(work.read_item(&original.id, None).unwrap(), original);
    let success = work.ingest_trigger(corrected).unwrap();
    assert_eq!(
        success.created,
        IngestCreated {
            trigger: true,
            observation: false
        }
    );
    assert_eq!(success.observation, original);
}

#[test]
fn test_vlt_007_policy_modes_and_protected_fields() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let editor = vault.session("process:policy", Mode::Policy);
    let work = vault.session(PLANNER, Mode::Work);
    let reader = vault.session("process:policy", Mode::Read);
    let mut policies = Vec::new();

    for (kind, record_kind, key) in [
        (PolicyKind::Concern, RecordKind::Concern, "concern"),
        (PolicyKind::Guardrail, RecordKind::Guardrail, "guardrail"),
    ] {
        let args = policy(key, kind);
        for denied in [&work, &reader] {
            assert!(matches!(
                denied.create_policy_item(args.clone()),
                Err(VaultError::CapabilityDenied {
                    operation: "create_policy_item"
                })
            ));
        }
        let created = editor
            .create_policy_item(args.clone())
            .expect("policy mode creates guidance");
        assert!(created.created);
        assert_receipt(&reader, key, "create_policy_item", &created);
        let original = created.item;
        assert!(!original.id.is_empty());
        assert_eq!(original.kind, record_kind);
        assert_eq!(original.state, PolicyState::Active);
        assert_eq!(original.payload.instruction, args.instruction);
        assert_eq!(original.payload.scope, args.scope.unwrap());
        assert_eq!((original.revision, original.content_revision), (1, 1));
        assert_eq!(original.created_by, "process:policy");
        assert_eq!(original.updated_by, original.created_by);
        assert_eq!(original.content_updated_by, original.created_by);
        assert!(!original.created_at.is_empty());
        assert_eq!(original.created_at, original.updated_at);
        assert_eq!(original.created_at, original.content_updated_at);

        let edit = UpdatePolicyItem {
            item_id: original.id.clone(),
            expected_revision: original.revision,
            patch: fields(
                json!({"instruction": "Escalate a recurring timeout to the service owner."}),
            ),
            request_id: format!("edit-{key}"),
        };
        for denied in [&work, &reader] {
            assert!(matches!(
                denied.update_policy_item(edit.clone()),
                Err(VaultError::CapabilityDenied {
                    operation: "update_policy_item"
                })
            ));
        }
        for session in [&work, &editor] {
            session
                .update_item(UpdateItem {
                    item_id: original.id.clone(),
                    expected_revision: original.revision,
                    patch: edit.patch.clone(),
                    request_id: format!("generic-{key}"),
                })
                .expect_err("policy changes require the dedicated operation");
        }
        editor
            .update_policy_item(UpdatePolicyItem {
                patch: fields(
                    json!({"instruction": "A mixed patch must be atomic.", "created_by": "forged"}),
                ),
                ..edit.clone()
            })
            .expect_err("reject a forged policy author");
        assert_eq!(
            read(&reader, &original.id, None),
            Record::Policy(original.clone())
        );
        let revised = editor
            .update_policy_item(edit.clone())
            .expect("revise policy");
        assert_receipt(&reader, &edit.request_id, "update_policy_item", &revised);
        assert_eq!(revised.item.id, original.id);
        assert_eq!(revised.item.revision, original.revision + 1);
        assert_eq!(revised.item.content_revision, original.content_revision + 1);
        assert_eq!(
            revised.item.payload.instruction,
            "Escalate a recurring timeout to the service owner."
        );
        assert_eq!(
            read(&reader, &original.id, Some(1)),
            Record::Policy(original)
        );
        policies.push(revised.item);
    }

    let evidence = capture(&work, "event-1");
    for session in [&work, &editor] {
        session
            .update_item(UpdateItem {
                item_id: evidence.id.clone(),
                expected_revision: evidence.revision,
                patch: fields(json!({"body": "rewritten evidence"})),
                request_id: "rewrite-observation".into(),
            })
            .expect_err("captured evidence is immutable");
    }
    assert_eq!(reader.read_item(&evidence.id, None).unwrap(), evidence);

    let assessment = work
        .create_assessment(hypothesis(
            "use-guardrail",
            vec![reference(&policies[1].id, policies[1].revision)],
        ))
        .unwrap();
    assert!(assessment.item.links.contains(&link(
        "based_on",
        &policies[1].id,
        policies[1].revision
    )));

    let planned = work
        .ensure_goal(EnsureGoal {
            concern_ids: Some(vec![policies[0].id.clone()]),
            ..goal("use-concern", "checkout")
        })
        .unwrap();
    assert!(planned.item.links.contains(&link(
        "motivated_by",
        &policies[0].id,
        policies[0].revision
    )));
}

#[test]
fn test_vlt_008_competing_assessments_preserve_exact_versions() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(PLANNER, Mode::Work);
    let evidence = capture(&work, "event-1");
    let basis = reference(&evidence.id, evidence.revision);
    let args = hypothesis("retry-hypothesis", vec![basis]);
    let created = work
        .create_assessment(args.clone())
        .expect("assess before any goal exists");
    assert!(created.created);
    assert_receipt(&work, &args.request_id, "create_assessment", &created);
    let original = created.item;
    assert_eq!(original.kind, RecordKind::Assessment);
    assert_eq!(original.state, AssessmentState::Active);
    assert_eq!((original.revision, original.content_revision), (1, 1));
    assert_eq!(original.created_by, PLANNER);
    assert_eq!(original.body, args.body);
    assert_eq!(original.payload.conclusion, args.conclusion);
    assert_eq!(original.payload.scope, args.scope);
    assert_eq!(original.payload.uncertainty, args.uncertainty);
    assert_eq!(
        original.links,
        [link("based_on", &evidence.id, evidence.revision)]
    );
    let plain = serde_json::to_value(&original).unwrap();
    assert_eq!(plain["kind"], "assessment");
    assert!(plain["payload"].get("basis").is_none());

    let competing = work
        .create_assessment(CreateAssessment {
            conclusion: "An upstream outage is the likelier cause.".into(),
            request_id: "upstream-hypothesis".into(),
            ..args
        })
        .unwrap()
        .item;
    assert_ne!(competing.id, original.id);
    assert_eq!(competing.state, AssessmentState::Active);
    assert_eq!(competing.links, original.links);

    let other = Vault::open(&root.0).unwrap();
    let author = other.session(REVIEWER, Mode::Work);
    let edit = UpdateItem {
        item_id: original.id.clone(),
        expected_revision: original.revision,
        patch: fields(json!({"body": "The empty response precedes the retries in both traces."})),
        request_id: "amend-explanation".into(),
    };
    // Allow UTC timestamps stored with whole-second precision to advance.
    thread::sleep(Duration::from_millis(1050));
    let Record::Assessment(revised) = author.update_item(edit.clone()).unwrap().item else {
        panic!("expected an updated Assessment");
    };
    assert_eq!(revised.body, edit.patch["body"].as_str().unwrap());
    assert_eq!(revised.links, original.links);
    assert_eq!(revised.revision, original.revision + 1);
    assert_eq!(revised.content_revision, original.content_revision + 1);
    assert_eq!(revised.created_at, original.created_at);
    assert_eq!(revised.created_by, original.created_by);
    assert_eq!(revised.updated_by, REVIEWER);
    assert_eq!(revised.content_updated_by, REVIEWER);
    assert_eq!(revised.content_updated_at, revised.updated_at);
    assert_ne!(revised.content_updated_at, original.content_updated_at);

    let stale = UpdateItem {
        request_id: "stale-assessment".into(),
        ..edit
    };
    assert!(matches!(
        author.update_item(stale),
        Err(VaultError::RevisionConflict { item_id, expected_revision, current_revision })
            if item_id == original.id && expected_revision == original.revision && current_revision == revised.revision
    ));
    let forged = UpdateItem {
        item_id: original.id.clone(),
        expected_revision: revised.revision,
        patch: fields(json!({"body": "try to overwrite the record", "content_revision": 500})),
        request_id: "forged-assessment".into(),
    };
    author
        .update_item(forged)
        .expect_err("reject a forged content revision");
    assert_eq!(
        read(&work, &original.id, None),
        Record::Assessment(revised.clone())
    );

    let third = author.update_item(UpdateItem {
        item_id: revised.id.clone(),
        expected_revision: revised.revision,
        patch: fields(json!({"uncertainty": "Compare the retry configuration against the deployed build."})),
        request_id: "amend-uncertainty".into(),
    }).unwrap().item;
    assert_eq!(
        read(&work, &original.id, Some(original.revision)),
        Record::Assessment(original.clone())
    );
    assert_eq!(
        read(&work, &original.id, Some(revised.revision)),
        Record::Assessment(revised.clone())
    );
    assert_eq!(read(&work, &original.id, None), third);
    assert_eq!(
        read(&work, &competing.id, None),
        Record::Assessment(competing.clone())
    );
    assert!(matches!(
        work.read_record(ReadItem { item_id: original.id.clone(), revision: Some(99) }),
        Err(VaultError::MissingRevision { item_id, revision: 99 }) if item_id == original.id
    ));
}

#[test]
fn test_vlt_008_basis_requires_existing_local_revisions_or_a_note() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.create_subdirectory("selected")).unwrap();
    let foreign = Vault::initialize(&root.create_subdirectory("competing")).unwrap();
    let work = vault.session(PLANNER, Mode::Work);
    let evidence = capture(&work, "event-1");
    let external = capture(&foreign.session(PLANNER, Mode::Work), "event-1");

    for basis in [
        reference(&evidence.id, 2),
        reference(&external.id, external.revision),
    ] {
        work.create_assessment(hypothesis("invalid-basis", vec![basis]))
            .expect_err("reject an unavailable revision in the selected vault");
    }
    let blank = CreateAssessment {
        basis_note: " \t ".into(),
        ..hypothesis("working-assumption", Vec::new())
    };
    assert!(matches!(
        work.create_assessment(blank.clone()),
        Err(VaultError::ValidationError {
            field: "basis_note"
        })
    ));
    let assumption = work
        .create_assessment(CreateAssessment {
            basis_note: "Working assumption pending the next Sentry capture.".into(),
            ..blank
        })
        .unwrap()
        .item;
    assert!(assumption.links.is_empty());
    assert_eq!(
        assumption.payload.basis_note,
        "Working assumption pending the next Sentry capture."
    );

    let derived = work
        .create_assessment(hypothesis(
            "based-on-assessment",
            vec![reference(&assumption.id, assumption.revision)],
        ))
        .unwrap()
        .item;
    assert_eq!(
        derived.links,
        [link("based_on", &assumption.id, assumption.revision)]
    );
}

#[test]
fn test_vlt_009_goal_keys_compare_definitions_and_keep_pinned_inputs() {
    let root = TestDirectory::new();
    let path = root.create_subdirectory("selected");
    let vault = Vault::initialize(&path).unwrap();
    let work = vault.session(PLANNER, Mode::Work);
    let standalone = work
        .ensure_goal(goal("default-definition", "standalone"))
        .expect("ensure first goal");
    assert!(standalone.created && standalone.definition_matches);
    let explicit_empty = work
        .ensure_goal(EnsureGoal {
            trigger_ids: Some(vec![]),
            concern_ids: Some(vec![]),
            observation_ids: Some(vec![]),
            assessment_refs: Some(vec![]),
            ..goal("explicit-empty", "standalone")
        })
        .unwrap();
    assert!(!explicit_empty.created && explicit_empty.definition_matches);
    assert_eq!(explicit_empty.item, standalone.item);

    let ingested = work.ingest_trigger(event("event")).unwrap();
    let concern = vault
        .session("process:policy", Mode::Policy)
        .create_policy_item(policy("policy", PolicyKind::Concern))
        .unwrap()
        .item;
    let assessment = work
        .create_assessment(hypothesis(
            "analysis",
            vec![reference(
                &ingested.observation.id,
                ingested.observation.revision,
            )],
        ))
        .unwrap()
        .item;
    let pinned = reference(&assessment.id, assessment.revision);
    let Record::Assessment(revised) = work
        .update_item(UpdateItem {
            item_id: assessment.id.clone(),
            expected_revision: assessment.revision,
            patch: fields(json!({"conclusion": "An upstream timeout better fits the traces."})),
            request_id: "revise-analysis".into(),
        })
        .unwrap()
        .item
    else {
        panic!("expected an updated Assessment");
    };

    let definition = EnsureGoal {
        trigger_ids: Some(vec![ingested.trigger.id.clone()]),
        concern_ids: Some(vec![concern.id.clone()]),
        observation_ids: Some(vec![ingested.observation.id.clone()]),
        assessment_refs: Some(vec![pinned]),
        ..goal("checkout-plan", "checkout")
    };
    let original = work.ensure_goal(definition.clone()).unwrap();
    assert!(original.created && original.definition_matches);
    assert_eq!(original.item.state, GoalState::Active);
    assert_eq!(
        original.item.payload.acceptance_criteria,
        definition.acceptance_criteria
    );
    for expected in [
        link(
            "triggered_by",
            &ingested.trigger.id,
            ingested.trigger.revision,
        ),
        link(
            "evidenced_by",
            &ingested.observation.id,
            ingested.observation.revision,
        ),
        link("motivated_by", &concern.id, concern.revision),
        link("informed_by", &assessment.id, assessment.revision),
    ] {
        assert!(
            original.item.links.contains(&expected),
            "missing {expected:?}"
        );
    }

    let reopened = Vault::open(&path).unwrap();
    let other = reopened.session(REVIEWER, Mode::Work);
    let repeated = other
        .ensure_goal(EnsureGoal {
            request_id: "later".into(),
            ..definition.clone()
        })
        .unwrap();
    assert!(!repeated.created && repeated.definition_matches);
    assert_eq!(repeated.item, original.item);

    let mut variants = vec![definition.clone(); 6];
    variants[0].acceptance_criteria.reverse();
    variants[1].observation_ids = None;
    variants[2].concern_ids = None;
    variants[3].trigger_ids = None;
    variants[4].assessment_refs = Some(vec![reference(&revised.id, revised.revision)]);
    variants[5].outcome = "Determine whether to prioritize the issue.".into();
    for (index, mut variant) in variants.into_iter().enumerate() {
        variant.request_id = format!("variant-{index}");
        let mismatch = other.ensure_goal(variant).unwrap();
        assert!(!mismatch.created && !mismatch.definition_matches);
        assert_eq!(mismatch.item, original.item);
    }

    let mut invalid = vec![definition.clone(); 5];
    invalid[0].observation_ids = Some(vec![assessment.id.clone()]);
    invalid[1].assessment_refs = Some(vec![reference(&assessment.id, revised.revision + 1)]);
    invalid[2].assessment_refs = Some(vec![reference(
        &ingested.observation.id,
        ingested.observation.revision,
    )]);
    invalid[3].concern_ids = Some(vec![ingested.trigger.id.clone()]);
    invalid[4].trigger_ids = Some(vec![ingested.observation.id.clone()]);
    for (index, mut candidate) in invalid.into_iter().enumerate() {
        candidate.request_id = format!("invalid-{index}");
        other
            .ensure_goal(candidate)
            .expect_err("validate references even for an existing key");
    }
    assert_eq!(
        read(&other, &original.item.id, None),
        Record::Goal(original.item.clone())
    );

    let second = other
        .ensure_goal(EnsureGoal {
            request_id: "independent-plan".into(),
            dedupe_key: "checkout-mitigation".into(),
            ..definition
        })
        .unwrap();
    assert!(second.created);
    assert_ne!(second.item.id, original.item.id);
    assert_eq!(second.item.links, original.item.links);

    let foreign = Vault::initialize(&root.create_subdirectory("competing")).unwrap();
    let outsider = foreign.session(PLANNER, Mode::Work);
    outsider
        .ensure_goal(EnsureGoal {
            observation_ids: Some(vec![ingested.observation.id]),
            ..goal("foreign-goal", "checkout")
        })
        .expect_err("reject foreign evidence");
    let local_to_foreign = outsider
        .ensure_goal(goal("foreign-goal", "checkout"))
        .unwrap();
    assert!(local_to_foreign.created);
    assert_ne!(local_to_foreign.item.id, original.item.id);
}

#[test]
fn test_vlt_009_independent_planners_ensure_one_goal() {
    let root = TestDirectory::new();
    let first = Vault::initialize(&root.0).unwrap();
    let second = Vault::open(&root.0).unwrap();
    let start = Barrier::new(2);
    let (left, right) = thread::scope(|scope| {
        let writer = scope.spawn(|| {
            start.wait();
            first
                .session(PLANNER, Mode::Work)
                .ensure_goal(goal("plan", "checkout"))
        });
        start.wait();
        let right = second
            .session(REVIEWER, Mode::Work)
            .ensure_goal(goal("plan", "checkout"));
        (writer.join().unwrap(), right)
    });
    let left = left.expect("first planner can ensure");
    let right = right.expect("second planner can ensure");
    assert_ne!(left.created, right.created);
    assert!(left.definition_matches && right.definition_matches);
    assert_eq!(left.item, right.item);
}

#[test]
fn test_vlt_009_task_keys_are_scoped_to_the_owning_goal() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(PLANNER, Mode::Work);
    let first = work
        .ensure_goal(goal("first-goal", "checkout"))
        .unwrap()
        .item;
    let second = work
        .ensure_goal(goal("second-goal", "monitoring"))
        .unwrap()
        .item;
    let definition = task("first-task", &first.id);
    let first_task = work
        .ensure_task(definition.clone())
        .expect("ensure the first goal's task");
    assert!(first_task.created && first_task.definition_matches);
    assert_receipt(&work, &definition.request_id, "ensure_task", &first_task);
    assert_eq!(first_task.item.kind, RecordKind::Task);
    assert_eq!(first_task.item.state, TaskState::Ready);
    assert_eq!(first_task.item.payload.goal_id, first.id);
    assert_eq!(first_task.item.payload.action, definition.action);
    assert_eq!(
        first_task.item.payload.expected_result,
        definition.expected_result
    );
    assert_eq!(
        first_task.item.payload.required_capabilities,
        definition.required_capabilities.clone().unwrap()
    );
    assert!(
        first_task
            .item
            .links
            .contains(&link("part_of", &first.id, first.revision))
    );

    let repeated = work
        .ensure_task(EnsureTask {
            request_id: "same-task".into(),
            depends_on: Some(vec![]),
            ..definition.clone()
        })
        .unwrap();
    assert!(!repeated.created && repeated.definition_matches);
    assert_eq!(first_task.item, repeated.item);

    let different = work
        .ensure_task(EnsureTask {
            request_id: "different-task-definition".into(),
            action: "Inspect monitoring rather than the captured event.".into(),
            ..definition.clone()
        })
        .unwrap();
    assert!(!different.created && !different.definition_matches);
    assert_eq!(first_task.item, different.item);

    let same_key = work.ensure_task(task("second-task", &second.id)).unwrap();
    assert!(same_key.created && same_key.definition_matches);
    assert_ne!(first_task.item.id, same_key.item.id);

    let dependent = EnsureTask {
        dedupe_key: "verify".into(),
        depends_on: Some(vec![first_task.item.id.clone()]),
        ..task("verification", &first.id)
    };
    work.ensure_task(EnsureTask {
        depends_on: Some(vec![same_key.item.id]),
        ..dependent.clone()
    })
    .expect_err("reject a dependency belonging to another goal");
    work.ensure_task(EnsureTask {
        depends_on: Some(vec![first.id.clone()]),
        ..dependent.clone()
    })
    .expect_err("reject a dependency of the wrong kind");
    let verified = work
        .ensure_task(dependent)
        .expect("accept a local sibling dependency");
    assert!(verified.created);
    assert_eq!(
        verified.item.payload.depends_on,
        [first_task.item.id.clone()]
    );

    work.ensure_task(task("wrong-owner", &first_task.item.id))
        .expect_err("owning item must be a goal");
}

#[test]
fn test_vlt_010_linked_triage_validates_evidence_and_keeps_its_episode_open() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(PLANNER, Mode::Work);
    let outside = capture(&work, "outside-this-episode");
    let decision = RecordTriage {
        trigger_id: "missing-trigger".into(),
        expected_revision: 1,
        disposition: TriageDisposition::Linked,
        reviewed_observation_ids: vec![outside.id.clone()],
        rationale: "Follow up on the reported checkout failure.".into(),
        goal_ids: None,
        review_after: None,
        request_id: "triage".into(),
    };
    assert!(matches!(
        work.record_triage(RecordTriage {
            disposition: TriageDisposition::Dismissed,
            ..decision.clone()
        }),
        Err(VaultError::MissingItem { item_id }) if item_id == decision.trigger_id
    ));

    let incoming = work.ingest_trigger(event("initial-ingest")).unwrap();
    let planned = work
        .ensure_goal(EnsureGoal {
            trigger_ids: Some(vec![incoming.trigger.id.clone()]),
            observation_ids: Some(vec![incoming.observation.id.clone()]),
            ..goal("goal", "checkout")
        })
        .unwrap()
        .item;
    let args = RecordTriage {
        trigger_id: incoming.trigger.id.clone(),
        expected_revision: incoming.trigger.revision,
        goal_ids: Some(vec![planned.id]),
        ..decision
    };
    work.record_triage(args.clone())
        .expect_err("reviewed evidence must belong to this episode");
    assert_eq!(
        read(&work, &incoming.trigger.id, None),
        Record::Trigger(incoming.trigger.clone())
    );
    assert!(
        work.get_request_receipt(&args.request_id)
            .unwrap()
            .is_none()
    );

    let corrected = RecordTriage {
        reviewed_observation_ids: vec![incoming.observation.id.clone()],
        ..args
    };
    let triaged = work.record_triage(corrected.clone()).unwrap();
    assert_receipt(&work, &corrected.request_id, "record_triage", &triaged);
    let linked = triaged.item;
    assert_eq!(linked.id, incoming.trigger.id);
    assert_eq!(linked.state, TriggerState::Open);
    assert_eq!(
        linked.payload.episode_key,
        incoming.trigger.payload.episode_key
    );
    assert_eq!(linked.revision, incoming.trigger.revision + 1);
    let triage = linked
        .payload
        .triage
        .as_ref()
        .expect("persist the triage decision");
    assert_eq!(triage.disposition, TriageDisposition::Linked);
    assert_eq!(triage.rationale, corrected.rationale);
    assert_eq!(triage.goal_ids, corrected.goal_ids.clone().unwrap());
    assert_eq!(
        triage.reviewed_observation_ids,
        corrected.reviewed_observation_ids
    );

    let followup = work
        .ingest_trigger(IngestTrigger {
            source_version: Some("event-2".into()),
            ..event("new-event")
        })
        .unwrap();
    assert_eq!(followup.trigger.id, linked.id);
    assert_eq!(followup.trigger.state, TriggerState::Open);
    assert_ne!(followup.observation.id, incoming.observation.id);
    assert_eq!(followup.trigger.payload.triage, linked.payload.triage);
    assert!(
        followup
            .trigger
            .payload
            .observation_ids
            .contains(&followup.observation.id)
    );
    assert_eq!(
        read(&work, &linked.id, Some(linked.revision)),
        Record::Trigger(linked.clone())
    );

    assert!(matches!(
        work.record_triage(RecordTriage {
            request_id: "outdated-triage".into(),
            expected_revision: linked.revision,
            ..corrected
        }),
        Err(VaultError::RevisionConflict { item_id, expected_revision, current_revision })
            if item_id == linked.id && expected_revision == linked.revision && current_revision == followup.trigger.revision
    ));
    assert_eq!(
        read(&work, &linked.id, None),
        Record::Trigger(followup.trigger)
    );
}

#[test]
fn test_vlt_011_receipts_keep_array_order_and_share_the_actor_namespace() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(PLANNER, Mode::Work);
    let definition = goal("shared-request", "checkout");
    let created = work
        .ensure_goal(definition.clone())
        .expect("commit a goal and receipt");
    let target = work.get_request_receipt("shared-request").unwrap().unwrap();
    assert_eq!(target.operation, "ensure_goal");
    assert_eq!(target.actor, PLANNER);
    assert_eq!(target.request_id, definition.request_id);
    assert_eq!(target.result, serde_json::to_value(&created).unwrap());

    let mut reversed = definition.clone();
    reversed.acceptance_criteria.reverse();
    assert!(matches!(
        work.ensure_goal(reversed.clone()),
        Err(VaultError::IdempotencyConflict { request_id }) if request_id == "shared-request"
    ));
    assert!(matches!(
        work.ensure_task(task("shared-request", &created.item.id)),
        Err(VaultError::IdempotencyConflict { request_id }) if request_id == "shared-request"
    ));
    assert!(matches!(
        work.add_observation(AddObservation {
            title: "Checkout timeout".into(),
            body: "A subsequent provider event.".into(),
            source: source(),
            source_version: Some("later-event".into()),
            capture_selector: "full".into(),
            captured_at: None,
            source_occurred_at: None,
            source_url: None,
            is_partial: false,
            request_id: "shared-request".into(),
        }),
        Err(VaultError::IdempotencyConflict { request_id }) if request_id == "shared-request"
    ));
    let observation = capture(&work, "observation-namespace");
    assert!(matches!(
        work.ensure_goal(goal("observation-namespace", "another-goal")),
        Err(VaultError::IdempotencyConflict { request_id }) if request_id == "observation-namespace"
    ));
    let legacy = work.get_receipt("observation-namespace").unwrap().unwrap();
    assert_eq!(legacy.result.item, observation);
    assert_eq!(
        work.get_request_receipt("observation-namespace")
            .unwrap()
            .unwrap()
            .result,
        serde_json::to_value(legacy.result).unwrap()
    );

    let other = vault.session(REVIEWER, Mode::Work);
    assert!(
        other
            .get_request_receipt("shared-request")
            .unwrap()
            .is_none()
    );
    let mismatch = other.ensure_goal(reversed).unwrap();
    assert!(!mismatch.created && !mismatch.definition_matches);
    assert_eq!(mismatch.item, created.item);
    let other_receipt = other
        .get_request_receipt("shared-request")
        .unwrap()
        .unwrap();
    assert_ne!(other_receipt.payload_hash, target.payload_hash);

    let mut equivalent = definition;
    equivalent.trigger_ids = Some(vec![]);
    assert_eq!(work.ensure_goal(equivalent).unwrap(), created);
    assert_eq!(
        work.get_request_receipt("shared-request").unwrap().unwrap(),
        target
    );
}

fn edit_outcome(item_id: &str, expected_revision: u64) -> UpdateItem {
    UpdateItem {
        item_id: item_id.into(),
        expected_revision,
        patch: fields(json!({"outcome": "Publish a supported diagnosis with verification."})),
        request_id: "edit-outcome".into(),
    }
}

#[test]
fn test_vlt_011_replay_history_and_changes_survive_a_fresh_process() {
    const DIR: &str = "VAULT_EVAL_PLANNER_DIRECTORY";
    const GOAL: &str = "VAULT_EVAL_PLANNER_GOAL";
    if let Some(path) = env::var_os(DIR) {
        let vault = Vault::open(&PathBuf::from(path)).unwrap();
        let work = vault.session(PLANNER, Mode::Work);
        let goal_id = env::var(GOAL).unwrap();
        let receipt = work.get_request_receipt("edit-outcome").unwrap().unwrap();
        let recorded: EditResult<Record> = serde_json::from_value(receipt.result).unwrap();
        assert_eq!(receipt.operation, "update_item");
        assert_eq!(
            work.update_item(edit_outcome(&goal_id, 1)).unwrap(),
            recorded
        );
        assert_eq!(read(&work, &goal_id, Some(2)), recorded.item);
        assert_ne!(read(&work, &goal_id, None), recorded.item);
        let page = work.changes(Changes::default()).unwrap();
        let revisions: Vec<_> = page
            .changes
            .iter()
            .filter(|change| change.item_id == goal_id && change.kind == RecordKind::Goal)
            .map(|change| change.revision)
            .collect();
        assert_eq!(revisions, [1, 2, 3]);
        return;
    }

    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(PLANNER, Mode::Work);
    let created = work
        .ensure_goal(goal("first-goal", "checkout"))
        .expect("commit a goal")
        .item;
    let edit = edit_outcome(&created.id, created.revision);
    let prior = work.update_item(edit.clone()).unwrap();
    let Record::Goal(revised) = &prior.item else {
        panic!("expected an updated goal");
    };
    let latest = work
        .update_item(UpdateItem {
            expected_revision: revised.revision,
            patch: fields(json!({"outcome": "Publish a diagnosis and a tested draft fix."})),
            request_id: "further-edit".into(),
            ..edit.clone()
        })
        .unwrap();
    assert_eq!(read(&work, &created.id, None), latest.item);
    assert_eq!(work.update_item(edit.clone()).unwrap(), prior);

    let failed_id = "failed-edit";
    assert!(matches!(
        work.update_item(UpdateItem {
            request_id: failed_id.into(),
            ..edit
        }),
        Err(VaultError::RevisionConflict { .. })
    ));
    assert!(work.get_request_receipt(failed_id).unwrap().is_none());
    let no_op = work.ensure_goal(goal("fresh-ensure", "checkout")).unwrap();
    assert!(!no_op.created);
    assert_eq!(Record::Goal(no_op.item), latest.item);
    let receipt = work.get_request_receipt("fresh-ensure").unwrap().unwrap();
    let result: EnsureResult<Goal> = serde_json::from_value(receipt.result).unwrap();
    assert_eq!(Record::Goal(result.item), latest.item);
    drop(vault);

    let child = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "test_vlt_011_replay_history_and_changes_survive_a_fresh_process",
        ])
        .env(DIR, &root.0)
        .env(GOAL, &created.id)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "fresh process could not recover planner history:\n{}{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr),
    );
}

#[test]
fn test_vlt_011_lists_only_filtered_vault_summaries_in_bounded_pages() {
    let root = TestDirectory::new();
    let path = root.create_subdirectory("selected");
    let vault = Vault::initialize(&path).unwrap();
    let competing = Vault::initialize(&root.create_subdirectory("competing")).unwrap();
    let work = vault.session(PLANNER, Mode::Work);
    let original = capture(&work, "event-1");
    let read_mode = vault.session(REVIEWER, Mode::Read);
    let page = read_mode
        .list_items(ListItems {
            kind: Some(RecordKind::Observation),
            ..Default::default()
        })
        .expect("include observations from the existing capture API");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, original.id);
    assert_eq!(page.items[0].state, ItemState::Recorded);

    let selected_goal = work
        .ensure_goal(goal("selected-goal", "checkout"))
        .unwrap()
        .item;
    let first = work
        .ensure_task(task("first-task", &selected_goal.id))
        .unwrap()
        .item;
    let second = work
        .ensure_task(EnsureTask {
            dedupe_key: "verify".into(),
            ..task("second-task", &selected_goal.id)
        })
        .unwrap()
        .item;
    let unrelated = work
        .ensure_goal(goal("unrelated-goal", "monitoring"))
        .unwrap()
        .item;
    work.ensure_task(task("unrelated-task", &unrelated.id))
        .unwrap();
    let other = competing.session(PLANNER, Mode::Work);
    let competing_goal = other
        .ensure_goal(goal("selected-goal", "checkout"))
        .unwrap()
        .item;
    let competing_task = other
        .ensure_task(task("first-task", &competing_goal.id))
        .unwrap()
        .item;

    let reopened = Vault::open(&path).unwrap();
    let reader = reopened.session(REVIEWER, Mode::Read);
    let filter = ListItems {
        kind: Some(RecordKind::Task),
        state: Some(ItemState::Ready),
        goal_id: Some(selected_goal.id.clone()),
        limit: 1,
        ..Default::default()
    };
    let page = reader.list_items(filter.clone()).unwrap();
    assert_eq!(page.items.len(), 1);
    assert!(page.has_more);
    let cursor = page
        .next_cursor
        .clone()
        .expect("cursor for remaining matching task");
    let rest = reader
        .list_items(ListItems {
            cursor: Some(cursor),
            ..filter.clone()
        })
        .unwrap();
    assert_eq!(rest.items.len(), 1);
    assert!(!rest.has_more);
    let items = [page.items[0].clone(), rest.items[0].clone()];
    for task in [&first, &second] {
        let item = items
            .iter()
            .find(|item| item.id == task.id)
            .expect("find both selected goal tasks");
        assert_eq!(item.kind, RecordKind::Task);
        assert_eq!(item.state, ItemState::Ready);
        assert_eq!(item.title, task.title);
        assert_eq!(item.revision, task.revision);
        assert_eq!(item.content_revision, task.content_revision);
        assert_eq!(item.content_updated_at, task.content_updated_at);
        assert!(serde_json::to_value(item).unwrap().get("body").is_none());
    }
    let wrong_state = reader
        .list_items(ListItems {
            state: Some(ItemState::Done),
            ..filter
        })
        .unwrap();
    assert!(wrong_state.items.is_empty());
    let all_tasks = reader
        .list_items(ListItems {
            kind: Some(RecordKind::Task),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(all_tasks.items.len(), 3);
    assert!(
        !all_tasks
            .items
            .iter()
            .any(|item| item.id == competing_task.id)
    );
    assert!(matches!(
        reader.list_items(ListItems {
            limit: 201,
            ..Default::default()
        }),
        Err(VaultError::ValidationError { field: "limit" })
    ));
    assert_eq!(read(&reader, &first.id, None), Record::Task(first));
    assert_eq!(read(&reader, &second.id, None), Record::Task(second));
}
