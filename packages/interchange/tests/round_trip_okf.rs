mod support;
#[path = "okf/verified_apply.rs"]
mod verified_apply;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use interchange::{apply_import, export, plan_import};
use serde_json::{Value, json};
use vault::{
    AddObservation, Changes, EnsureGoal, ImportAction, ImportResult, ImportSubject, Mode,
    ObservationState, Record, RecordLink, SaveProcedure, SetObservationState, SnapshotLimits,
    SourceRef, VaultError,
};

use support::*;

fn check_export(directory: &Path, vault_id: &str) -> Value {
    let (index, _) = frontmatter(directory, "index.md");
    assert_eq!(index["okf_version"], "0.3");
    assert_eq!(index["x-context-vault"]["profile_version"], "0.2");
    let manifest = manifest(directory);
    assert_eq!(manifest["profile_version"], "0.2");
    assert_eq!(manifest["origin_vault_id"], vault_id);
    let mut actual = actual_hashes(directory);
    actual.remove(MANIFEST).expect("digest the manifest itself");
    assert_eq!(files(&manifest), actual);
    assert!(actual.contains_key("index.md"));
    manifest
}

fn mapped(result: &ImportResult, id: &str, revision: u64) -> u64 {
    let mut matches = result
        .versions
        .iter()
        .filter(|item| item.source == basis(id, revision));
    let target = &matches
        .next()
        .expect("map the represented source version")
        .destination;
    assert!(matches.next().is_none(), "source version was mapped twice");
    assert_eq!(target.item_id, id);
    target.revision
}

fn link(relation: &str, target_id: &str, target_revision: u64) -> RecordLink {
    RecordLink {
        relation: relation.into(),
        target_id: target_id.into(),
        target_revision,
    }
}

#[test]
fn test_okf_001_round_trips_the_seven_kind_handoff_bundle() {
    let root = TestDirectory::new();
    let first = root.vault("first");
    let editor = first.session(ACTOR, Mode::Policy);
    let untouched = editor.changes(Changes::default()).unwrap();
    let fixture = fixture_path();
    let fixture_plan = plan_import(&editor, &fixture, true).expect("plan the supplied bundle");
    reviewed(&fixture_plan);
    assert_eq!(fixture_plan.vault_plan.destination, identity(&first));
    assert_eq!(fixture_plan.input_hashes, actual_hashes(&fixture));
    assert_eq!(fixture_plan.vault_plan.entries.len(), 7);
    for id in fixture_plan.base_revisions.keys() {
        let entry = action(&fixture_plan, id);
        assert_eq!(entry.action, ImportAction::Create);
        assert_eq!(entry.expected_revision, None);
    }
    assert_eq!(editor.changes(Changes::default()).unwrap(), untouched);
    let first_result = apply_import(&editor, &fixture, &fixture_plan, "fixture").unwrap();

    let edited = root.fixture("extension-draft");
    let extension = json!({"ratings":["reviewed", "café"], "count":2, "usable":true});
    // Put an unknown OKF extension before the standard frontmatter fields.
    replace(
        &edited,
        ASSESSMENT,
        "---\ntype: Assessment\n",
        "---\nx-example-review:\n  usable: true\n  count: 2\n  ratings: [reviewed, café]\ntype: Assessment\n",
    );
    let enhanced = root.vault("enhanced");
    let enhancer = enhanced.session(ACTOR, Mode::Policy);
    let enhanced_plan = plan_import(&enhancer, &edited, true).unwrap();
    reviewed(&enhanced_plan);
    let enhanced_result = apply_import(&enhancer, &edited, &enhanced_plan, "extension").unwrap();

    let exported = root.directory("exported");
    export(&enhancer, &exported, SnapshotLimits::default()).unwrap();
    let manifest = check_export(&exported, enhanced.id().as_str());
    let (metadata, _) = frontmatter(&exported, ASSESSMENT);
    assert_eq!(metadata["x-example-review"], extension);

    let second = root.vault("second");
    let receiver = second.session(ACTOR, Mode::Policy);
    let plan = plan_import(&receiver, &exported, true).unwrap();
    reviewed(&plan);
    let result = apply_import(&receiver, &exported, &plan, "reimport").unwrap();
    let cases = [
        (OBSERVATION, "obs_example", "Observation", "recorded"),
        (ASSESSMENT, "asm_example", "Assessment", "active"),
        (
            "concerns/con_example.md",
            "con_example",
            "Concern",
            "active",
        ),
        (
            "guardrails/grd_example.md",
            "grd_example",
            "Guardrail",
            "active",
        ),
        ("triggers/trg_example.md", "trg_example", "Trigger", "open"),
        ("goals/gol_example.md", "gol_example", "Goal", "active"),
        ("tasks/tsk_example.md", "tsk_example", "Task", "ready"),
    ];
    assert_eq!(
        fixture_plan.base_revisions,
        BTreeMap::from(cases.map(|(_, id, _, _)| (id.to_owned(), 1)))
    );
    assert_eq!(result.versions.len(), cases.len());
    for (path, id, kind, state) in cases {
        let (original_header, original_body) = frontmatter(&fixture, path);
        let (header, body) = frontmatter(&exported, path);
        let profile = &header["x-context-vault"];
        assert_eq!(header["type"], kind);
        assert_eq!(header["title"], original_header["title"]);
        assert_eq!(header["status"], "stable");
        assert_eq!(profile["workflow_state"], state);
        assert_eq!(profile["id"], id);
        assert_eq!(profile["profile_version"], "0.2");
        assert_eq!(body.trim(), original_body.trim());
        let exported_revision = mapped(&enhanced_result, id, 1);
        assert_eq!(manifest["base_revisions"][id], exported_revision);
        assert_eq!(profile["revision"], exported_revision);
        let first_record = read(&editor, id, None);
        let second_record = read(&receiver, id, None);
        check_fixture_record(
            &first_record,
            id,
            &first_result,
            &fixture_plan.base_revisions,
            original_body.trim(),
        );
        check_fixture_record(
            &second_record,
            id,
            &result,
            &plan.base_revisions,
            original_body.trim(),
        );
    }

    let reexported = root.directory("reexported");
    export(&receiver, &reexported, SnapshotLimits::default()).unwrap();
    assert_eq!(
        frontmatter(&reexported, ASSESSMENT).0["x-example-review"],
        extension
    );
}

fn check_fixture_record(
    record: &Record,
    id: &str,
    result: &ImportResult,
    bases: &BTreeMap<String, u64>,
    body: &str,
) {
    let pinned = |relation, target_id: &str| {
        link(
            relation,
            target_id,
            mapped(result, target_id, bases[target_id]),
        )
    };
    let (record_id, record_body) = match (id, record) {
        ("obs_example", Record::Observation(item)) => {
            assert_eq!(item.payload.capture_selector, "event-summary");
            assert_eq!(item.payload.source_version, "event-456");
            assert_eq!(item.payload.source.namespace, "example/payments");
            assert_eq!(item.payload.source.object_id, "123");
            assert!(item.payload.is_partial && item.links.is_empty());
            (&item.id, &item.body)
        }
        ("asm_example", Record::Assessment(item)) => {
            assert_eq!(item.links, [pinned("based_on", "obs_example")]);
            (&item.id, &item.body)
        }
        ("con_example" | "grd_example", Record::Policy(item)) => {
            assert_eq!(item.payload.instruction, body);
            (&item.id, &item.body)
        }
        ("trg_example", Record::Trigger(item)) => {
            assert_eq!(item.payload.episode_key, "reopen-2");
            assert_eq!(item.payload.observation_ids, ["obs_example"]);
            assert_eq!(
                item.payload.triage.as_ref().unwrap().goal_ids,
                ["gol_example"]
            );
            assert_eq!(item.links, [pinned("evidenced_by", "obs_example")]);
            (&item.id, &item.body)
        }
        ("gol_example", Record::Goal(item)) => {
            let mut links = item.links.clone();
            links.sort_by(|left, right| left.relation.cmp(&right.relation));
            assert_eq!(
                links,
                [
                    pinned("evidenced_by", "obs_example"),
                    pinned("informed_by", "asm_example"),
                    pinned("motivated_by", "con_example"),
                    pinned("triggered_by", "trg_example")
                ]
            );
            (&item.id, &item.body)
        }
        ("tsk_example", Record::Task(item)) => {
            assert_eq!(item.payload.goal_id, "gol_example");
            assert_eq!(
                item.payload.required_capabilities,
                ["repository-read", "sentry-read"]
            );
            assert_eq!(item.links, [pinned("part_of", "gol_example")]);
            (&item.id, &item.body)
        }
        _ => panic!("unexpected kind for {id}: {record:?}"),
    };
    assert_eq!(record_id, id);
    assert_eq!(record_body, body);
}

#[test]
fn test_okf_001_round_trips_transitively_pinned_history_and_exact_procedure_source() {
    let root = TestDirectory::new();
    let source = root.vault("source");
    let writer = source.session("source-editor", Mode::Work);
    let observation = writer
        .add_observation(AddObservation {
            title: "Checkout trace".into(),
            body:
                "The first attempt returned an empty response.\n\nThe retry succeeded at the café."
                    .into(),
            source: SourceRef {
                service: "traces".into(),
                namespace: "payments".into(),
                object_type: "run".into(),
                object_id: "run-77".into(),
            },
            source_version: Some("capture-3".into()),
            capture_selector: "stderr:3-7".into(),
            captured_at: None,
            source_occurred_at: None,
            source_url: None,
            is_partial: true,
            request_id: "capture".into(),
        })
        .unwrap()
        .item;
    let archived = writer
        .set_observation_state(SetObservationState {
            item_id: observation.id.clone(),
            expected_revision: observation.revision,
            state: ObservationState::Archived,
            request_id: "archive".into(),
        })
        .unwrap()
        .item;
    let support = assessment(
        &writer,
        "support",
        "First support body.\n\n---\n\nCafé trace.",
        vec![basis(&observation.id, observation.revision)],
    );
    let middle = edit(
        &writer,
        &support,
        json!({"body":"Unreferenced intermediate support."}),
        "middle",
    );
    let current_support = edit(
        &writer,
        &middle,
        revision_patch(
            "Current support body.",
            &basis(&archived.id, archived.revision),
        ),
        "current-support",
    );
    let decision = assessment(
        &writer,
        "decision",
        "Historical decision body.",
        vec![basis(&support.id, support.revision)],
    );
    let current_decision = edit(
        &writer,
        &decision,
        revision_patch(
            "Current decision body.",
            &basis(&current_support.id, current_support.revision),
        ),
        "current-decision",
    );
    let goal = writer
        .ensure_goal(EnsureGoal {
            dedupe_key: "review-checkout".into(),
            title: "Review checkout".into(),
            outcome: "Explain the retry".into(),
            acceptance_criteria: vec!["Verify the pinned evidence".into()],
            rationale: String::new(),
            trigger_ids: None,
            concern_ids: None,
            observation_ids: None,
            assessment_refs: Some(vec![basis(&decision.id, decision.revision)]),
            request_id: "goal".into(),
        })
        .unwrap()
        .item;
    let code = "# Preserve both trailing spaces and the newline.  \nreturn {'label': 'café'}\n";
    let saved = writer
        .save_procedure(SaveProcedure {
            alias: "checkout.review".into(),
            description: "Review a checkout trace".into(),
            parameters: json!({"type":"object", "properties":{}, "additionalProperties":false}),
            code: code.into(),
            mode: Mode::Read,
            expected_revision: 0,
            request_id: "save-procedure".into(),
        })
        .unwrap();
    let directory = root.directory("history-export");
    let reader = source.session("source-reader", Mode::Read);
    let historical = [
        (
            &observation.id,
            observation.revision,
            observation.body.as_str(),
        ),
        (&support.id, support.revision, support.body.as_str()),
        (&decision.id, decision.revision, decision.body.as_str()),
    ];
    export(&reader, &directory, SnapshotLimits::default()).unwrap();
    let manifest = check_export(&directory, source.id().as_str());
    let listed = files(&manifest);
    let history_paths: BTreeSet<_> = listed
        .keys()
        .filter(|path| path.starts_with("history/"))
        .cloned()
        .collect();
    assert_eq!(
        history_paths,
        BTreeSet::from(historical.map(|(id, revision, _)| format!("history/{id}/{revision}.md")))
    );
    for (id, revision, expected_body) in historical {
        let (header, body) = frontmatter(&directory, &format!("history/{id}/{revision}.md"));
        assert_eq!(header["x-context-vault"]["id"], *id);
        assert_eq!(header["x-context-vault"]["revision"], revision);
        assert_eq!(body.trim(), expected_body);
    }
    assert_eq!(
        manifest["base_revisions"][&support.id],
        current_support.revision
    );
    assert_eq!(
        manifest["base_revisions"][&decision.id],
        current_decision.revision
    );

    let target = root.vault("target");
    let receiver = target.session(ACTOR, Mode::Work);
    let plan = plan_import(&receiver, &directory, false).unwrap();
    reviewed(&plan);
    assert_eq!(plan.input_hashes, actual_hashes(&directory));
    assert_eq!(plan.vault_plan.versions.len(), 7);
    assert!(plan.vault_plan.entries.iter().any(|entry| entry.subject
        == ImportSubject::Procedure(saved.summary.alias.clone())
        && entry.action == ImportAction::Create));
    let result = apply_import(&receiver, &directory, &plan, "history").unwrap();
    let Record::Goal(imported_goal) = read(&receiver, &goal.id, None) else {
        panic!("expected Goal")
    };
    let decision_revision = mapped(&result, &decision.id, decision.revision);
    let support_revision = mapped(&result, &support.id, support.revision);
    let observation_revision = mapped(&result, &observation.id, observation.revision);
    assert_eq!(
        imported_goal.links,
        [link("informed_by", &decision.id, decision_revision)]
    );
    let Record::Assessment(imported_decision) =
        read(&receiver, &decision.id, Some(decision_revision))
    else {
        panic!("expected historical decision")
    };
    assert_eq!(imported_decision.body, decision.body);
    assert_eq!(
        imported_decision.links,
        [link("based_on", &support.id, support_revision)]
    );
    let Record::Assessment(imported_support) = read(&receiver, &support.id, Some(support_revision))
    else {
        panic!("expected historical support")
    };
    assert_eq!(imported_support.body, support.body);
    assert_eq!(
        imported_support.links,
        [link("based_on", &observation.id, observation_revision)]
    );
    let evidence = receiver
        .read_item(&observation.id, Some(observation_revision))
        .unwrap();
    assert_eq!(evidence.state, ObservationState::Recorded);
    assert_eq!(evidence.body, observation.body);
    assert_eq!(evidence.payload, observation.payload);
    let current_evidence = receiver.read_item(&observation.id, None).unwrap();
    assert_eq!(current_evidence.state, ObservationState::Archived);
    assert_ne!(current_evidence.revision, observation_revision);
    for (expected, historical) in [
        (&current_support, support_revision),
        (&current_decision, decision_revision),
    ] {
        let Record::Assessment(actual) = read(&receiver, &expected.id, None) else {
            panic!("expected current Assessment")
        };
        assert_eq!(actual.body, expected.body);
        assert_ne!(actual.revision, historical);
    }
    let imported = receiver.read_procedure(&saved.summary.alias, None).unwrap();
    assert_eq!(imported.code, code);
    assert_eq!(imported.summary.source_hash, saved.summary.source_hash);
    assert_eq!(imported.summary.parameters, saved.summary.parameters);
    assert_eq!(imported.summary.mode, saved.summary.mode);

    let limited = root.directory("limited");
    let error = export(
        &reader,
        &limited,
        SnapshotLimits {
            max_versions: 4,
            ..SnapshotLimits::default()
        },
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            interchange::InterchangeError::Vault(VaultError::ValidationError {
                field: "max_versions"
            })
        ),
        "{error:?}"
    );
}
