use std::{collections::BTreeSet, sync::Barrier, thread};

use runtime::CommitStatus;
use sha2::{Digest, Sha256};
use vault::{
    BasisRef, Changes, CheckOutcome, CommitReceipt, CreateAssessment, CreatePolicyItem, EnsureGoal,
    EnsureTask, Goal, IngestResult, IngestTrigger, Mode, PolicyItem, PolicyKind, RecordCheck,
    RecordKind, RecordTriage, TriageDisposition, Vault,
};

use super::*;

const WORKER_NEXT: &str = "builtin.worker.next";
const INBOX: &str = "builtin.inbox";
const REVIEW_DUE: &str = "builtin.review_due";
const CHANGED: &str = "builtin.changed";
const GOAL_BRIEF: &str = "builtin.goal.brief";
const ASSESSMENT_BRIEF: &str = "builtin.assessment.brief";

fn goal(session: &VaultSession<'_>, trigger_id: Option<&str>) -> Goal {
    session
        .ensure_goal(EnsureGoal {
            dedupe_key: "checkout".into(),
            title: "Verify the retry".into(),
            outcome: "Preserve the checkout response".into(),
            acceptance_criteria: vec!["Retry reproduces safely".into()],
            rationale: "A captured failure warrants a test".into(),
            trigger_ids: trigger_id.map(|id| vec![id.into()]),
            concern_ids: None,
            observation_ids: None,
            assessment_refs: None,
            request_id: "goal".into(),
        })
        .unwrap()
        .item
}

fn task(session: &VaultSession<'_>, goal: &Goal) -> vault::Task {
    session
        .ensure_task(EnsureTask {
            goal_id: goal.id.clone(),
            dedupe_key: "retry".into(),
            title: "Reproduce the retry".into(),
            action: "Run the checkout fixture".into(),
            expected_result: "One trace".into(),
            depends_on: None,
            required_capabilities: Some(vec!["test-runner".into()]),
            priority: 0,
            not_before: None,
            request_id: "task".into(),
        })
        .unwrap()
        .item
}

fn policy(session: &VaultSession<'_>, kind: PolicyKind, instruction: &str) -> PolicyItem {
    session
        .create_policy_item(CreatePolicyItem {
            kind,
            title: "Checkout guidance".into(),
            instruction: instruction.into(),
            scope: None,
            request_id: "guidance".into(),
        })
        .unwrap()
        .item
}

fn ingest(session: &VaultSession<'_>, episode: &str, version: &str) -> IngestResult {
    let capture = observation(episode, &format!("Checkout retry trace {version}"));
    session
        .ingest_trigger(IngestTrigger {
            source: capture.source,
            episode_key: episode.into(),
            title: capture.title,
            body: capture.body,
            source_version: Some(version.into()),
            capture_selector: "full".into(),
            captured_at: None,
            source_occurred_at: None,
            source_url: None,
            is_partial: false,
            request_id: format!("{episode}-{version}"),
        })
        .unwrap()
}

fn triage(
    session: &VaultSession<'_>,
    capture: &IngestResult,
    disposition: TriageDisposition,
    goal_id: Option<&str>,
    review_after: Option<&str>,
) {
    session
        .record_triage(RecordTriage {
            trigger_id: capture.trigger.id.clone(),
            expected_revision: capture.trigger.revision,
            disposition,
            reviewed_observation_ids: vec![capture.observation.id.clone()],
            rationale: "Reviewed the original trace".into(),
            goal_ids: goal_id.map(|id| vec![id.into()]),
            review_after: review_after.map(str::to_owned),
            request_id: format!("triage-{}", capture.trigger.id),
        })
        .unwrap();
}

fn ids(items: &Value) -> BTreeSet<&str> {
    items
        .as_array()
        .expect("bounded list of candidates")
        .iter()
        .map(|item| item["id"].as_str().expect("candidate ID"))
        .collect()
}

#[test]
fn test_run_009_catalog_exposes_six_reserved_sources_and_their_schemas() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let mut runtime = Runtime::new().unwrap();
    let work = vault.session(ACTOR, Mode::Work);
    let read = vault.session(ACTOR, Mode::Read);
    let user = exec(
        &mut runtime,
        &work,
        r#"
import context
context.save_procedure(alias='checkout.custom', description='Custom checkout view',
    parameters={'type': 'object'}, code='args', mode='read', expected_revision=0, request_id='custom')
"#,
        json!({}),
    );
    assert_eq!(user.execution.result.unwrap().value["revision"], 1);
    assert_eq!(
        user.execution.receipts,
        [CommitReceipt {
            operation: "save_procedure",
            request_id: "custom".into(),
            replayed: false,
        }]
    );

    let catalog = exec(
        &mut runtime,
        &read,
        "import context\ncontext.list_procedures()",
        json!({}),
    )
    .execution
    .result
    .unwrap()
    .value;
    let entries = catalog.as_array().unwrap();
    let builtin_aliases: BTreeSet<_> = entries
        .iter()
        .filter_map(|entry| {
            entry["alias"]
                .as_str()
                .filter(|alias| alias.starts_with("builtin."))
        })
        .collect();
    assert_eq!(
        builtin_aliases,
        BTreeSet::from([
            INBOX,
            WORKER_NEXT,
            GOAL_BRIEF,
            ASSESSMENT_BRIEF,
            CHANGED,
            REVIEW_DUE
        ])
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry["alias"] == "checkout.custom")
    );

    for (alias, mode, required) in [
        (INBOX, "read", None),
        (WORKER_NEXT, "work", Some("request_id")),
        (GOAL_BRIEF, "read", Some("goal_id")),
        (ASSESSMENT_BRIEF, "read", Some("assessment_id")),
        (CHANGED, "read", None),
        (REVIEW_DUE, "read", None),
    ] {
        let entry = entries
            .iter()
            .find(|entry| entry["alias"] == alias)
            .unwrap();
        assert_eq!(entry["mode"], mode);
        assert_eq!(entry["parameters"]["type"], "object");
        assert_eq!(entry["api_version"], vault::PROCEDURE_API_VERSION);
        assert!(entry.get("code").is_none());
        if let Some(required) = required {
            assert!(
                entry["parameters"]["required"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(required))
            );
            let invalid = run(&mut runtime, &work, alias, json!({}));
            let error = invalid
                .execution
                .result
                .expect_err("required argument is validated");
            assert_eq!(error.code, "VALIDATION_ERROR");
            assert_eq!(error.details["field"], "args");
        }
        let revision = entry["revision"].as_u64().unwrap();
        assert!(revision > 0);
        let sources = exec(
            &mut runtime,
            &read,
            r#"
import context
[context.read_procedure(args['alias']),
 context.read_procedure(alias=args['alias'], revision=args['revision'])]
"#,
            json!({"alias": alias, "revision": revision}),
        )
        .execution
        .result
        .unwrap()
        .value;
        assert_eq!(sources[0], sources[1]);
        let code = sources[0]["code"].as_str().unwrap();
        assert!(!code.trim().is_empty());
        assert_eq!(
            entry["source_hash"],
            format!("{:x}", Sha256::digest(code.as_bytes()))
        );
        for field in [
            "alias",
            "revision",
            "source_hash",
            "parameters",
            "mode",
            "api_version",
        ] {
            assert_eq!(sources[0][field], entry[field], "{alias}: {field}");
        }
        let custom = format!("team.{alias}");
        let copied = exec(
            &mut runtime,
            &work,
            r#"import context
d = context.read_procedure(args['builtin'])
context.save_procedure(alias=args['custom'], description=d['description'], code=d['code'],
    parameters=d['parameters'], mode=d['mode'], expected_revision=0, request_id=args['custom'])"#,
            json!({"builtin": alias, "custom": custom}),
        )
        .execution
        .result
        .expect("copy the discovered source and schema")
        .value;
        assert_eq!(copied["parameters"], entry["parameters"]);
        assert_eq!(copied["source_hash"], entry["source_hash"]);
        if alias == INBOX {
            let copy = run(
                &mut runtime,
                &read,
                &custom,
                json!({"cursor": null, "limit": 1}),
            );
            let original = run(&mut runtime, &read, INBOX, json!({"limit": 1}));
            assert_eq!(
                copy.execution.result.unwrap().value,
                original.execution.result.unwrap().value
            );
        }
        if alias == CHANGED {
            let executed = runtime.run(
                &read,
                alias,
                object(json!({"limit": 1})),
                Some(revision),
                Limits::default(),
            );
            executed
                .execution
                .result
                .expect("run the discovered revision");
            assert_eq!(
                executed.metadata.procedures,
                [runtime::ResolvedProcedure {
                    alias: alias.into(),
                    revision,
                    source_hash: entry["source_hash"].as_str().unwrap().into(),
                }]
            );
        }
        if alias == REVIEW_DUE {
            let description = entry["description"].as_str().unwrap();
            for term in ["freshness", "contradicted", "confirmed"] {
                assert!(description.contains(term), "{description}");
            }
        }
    }
    let protected = exec(
        &mut runtime,
        &vault.session(ACTOR, Mode::Policy),
        r#"
import context
context.save_procedure(alias='builtin.worker.next', description='Overwrite built-in',
    parameters={'type': 'object'}, code='None', mode='work', expected_revision=0, request_id='override')
"#,
        json!({}),
    );
    let error = protected
        .execution
        .result
        .expect_err("built-in source cannot be replaced");
    assert_eq!(error.code, "VALIDATION_ERROR");
    assert_eq!(error.details["field"], "alias");
    assert!(protected.execution.receipts.is_empty());
    assert!(work.get_request_receipt("override").unwrap().is_none());
}

#[test]
fn test_run_009_worker_next_claims_atomically_and_delivers_mandatory_guidance() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let read = vault.session(ACTOR, Mode::Read);
    let goal = goal(&work, None);
    let task = task(&work, &goal);
    let guardrail = policy(
        &vault.session("maintainer", Mode::Policy),
        PolicyKind::Guardrail,
        "Save the draft locally and do not post it.",
    );
    let mut runtime = Runtime::new().unwrap();
    let args = json!({"capabilities": ["test-runner"], "request_id": "poll"});
    let denied = run(&mut runtime, &read, WORKER_NEXT, args.clone());
    let error = denied
        .execution
        .result
        .expect_err("read caller cannot acquire work");
    assert_eq!(error.code, "CAPABILITY_DENIED");
    assert_eq!(error.details["operation"], "claim_next_task");
    assert!(denied.execution.receipts.is_empty());
    assert!(read.read_live_claim(&task.id).unwrap().is_none());

    let path = root.0.join("selected");
    let barrier = Barrier::new(2);
    let replies = thread::scope(|scope| {
        [ACTOR, "worker:competing"]
            .map(|actor| {
                let path = &path;
                let barrier = &barrier;
                let args = args.clone();
                scope.spawn(move || {
                    barrier.wait();
                    let opened = Vault::open(path).unwrap();
                    let session = opened.session(actor, Mode::Work);
                    let mut runtime = Runtime::new().unwrap();
                    (actor, run(&mut runtime, &session, WORKER_NEXT, args))
                })
            })
            .map(|handle| handle.join().unwrap())
    });
    let mut claimed = 0;
    let mut idle = 0;
    for (actor, report) in replies {
        let value = report.execution.result.unwrap().value;
        assert_eq!(report.metadata.procedures.len(), 1);
        assert_eq!(report.metadata.procedures[0].alias, WORKER_NEXT);
        assert_eq!(report.execution.commit_status, CommitStatus::Committed);
        assert_eq!(
            report.execution.receipts,
            [CommitReceipt {
                operation: "claim_next_task",
                request_id: "poll".into(),
                replayed: false,
            }]
        );
        let session = vault.session(actor, Mode::Read);
        let receipt = session.get_request_receipt("poll").unwrap().unwrap();
        if value["status"] == "claimed" {
            claimed += 1;
            assert_eq!(value["claim"]["task"]["id"], task.id);
            assert_eq!(
                value["claim"]["task"]["payload"]["claim_summary"]["owner"],
                actor
            );
            assert_eq!(value["claim"]["claim"], receipt.result["claim"]);
            assert_eq!(value["context"]["goal"]["id"], goal.id);
            assert!(
                value["context"]["guardrails"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|entry| entry["id"] == guardrail.id
                        && entry["payload"]["instruction"] == guardrail.payload.instruction)
            );
            assert_eq!(
                session.read_live_claim(&task.id).unwrap().unwrap().owner,
                actor
            );
        } else {
            idle += 1;
            assert_eq!(value["status"], "idle");
            assert!(receipt.result.is_null());
            let replay = run(
                &mut runtime,
                &vault.session(actor, Mode::Work),
                WORKER_NEXT,
                args.clone(),
            );
            assert_eq!(replay.execution.result.unwrap().value, value);
            assert!(replay.execution.receipts[0].replayed);
        }
    }
    assert_eq!((claimed, idle), (1, 1));
    assert_eq!(read.list_task_attempts(&task.id).unwrap().len(), 1);
}

#[test]
fn test_run_009_worker_next_retains_the_claim_when_required_guidance_exceeds_budget() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let task = task(&work, &goal(&work, None));
    policy(
        &vault.session("maintainer", Mode::Policy),
        PolicyKind::Guardrail,
        &"instruction ".repeat(3_000),
    );
    let args = json!({"capabilities": ["test-runner"], "request_id": "unanswered"});
    let failed = run(
        &mut Runtime::new().unwrap(),
        &work,
        WORKER_NEXT,
        args.clone(),
    );
    let error = failed
        .execution
        .result
        .expect_err("mandatory instructions cannot be omitted");
    assert_eq!(error.code, "BRIEF_BUDGET_EXCEEDED");
    assert_eq!(error.details["item_id"], task.id);
    let budget = error.details["max_bytes"].as_u64().unwrap();
    assert!(error.details["minimum_required_bytes"].as_u64().unwrap() > budget);
    assert_eq!(failed.execution.commit_status, CommitStatus::Partial);
    assert_eq!(
        failed.execution.receipts,
        [CommitReceipt {
            operation: "claim_next_task",
            request_id: "unanswered".into(),
            replayed: false,
        }]
    );

    let reopened = Vault::open(&root.0.join("selected")).unwrap();
    let reader = reopened.session(ACTOR, Mode::Read);
    let mut fresh = Runtime::new().unwrap();
    let recovery = fresh
        .execute(
            &reader,
            r#"
import context
receipt = context.get_receipt('unanswered')
{'receipt': receipt, 'live': context.read_live_claim(receipt['result']['task']['id'])}
"#,
            object(json!({})),
            Limits::default(),
        )
        .expect("recover the token in a fresh Monty session")
        .value;
    let claim = &recovery["receipt"]["result"]["claim"];
    assert_eq!(recovery["receipt"]["actor"], ACTOR);
    assert_eq!(recovery["live"]["owner"], ACTOR);
    assert_eq!(claim["attempt_id"], recovery["live"]["attempt_id"]);
    assert!(
        claim["token"]
            .as_str()
            .is_some_and(|token| !token.is_empty())
    );
    assert!(recovery["live"].get("token").is_none());

    let replay = run(
        &mut fresh,
        &reopened.session(ACTOR, Mode::Work),
        WORKER_NEXT,
        args,
    );
    assert_eq!(
        replay.execution.result.unwrap_err().code,
        "BRIEF_BUDGET_EXCEEDED"
    );
    assert_eq!(replay.execution.commit_status, CommitStatus::Partial);
    assert_eq!(
        replay.execution.receipts,
        [CommitReceipt {
            operation: "claim_next_task",
            request_id: "unanswered".into(),
            replayed: true,
        }]
    );
    assert_eq!(reader.list_task_attempts(&task.id).unwrap().len(), 1);
}

#[test]
fn test_run_009_inbox_continues_a_filtered_scan_and_retains_existing_goal_links() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let read = vault.session(ACTOR, Mode::Read);
    let reviewed = ingest(&work, "reviewed", "first");
    let revised = ingest(&work, "revised", "first");
    let untriaged = ingest(&work, "new", "first");
    let goal = goal(&work, Some(&revised.trigger.id));
    triage(
        &work,
        &reviewed,
        TriageDisposition::Linked,
        Some(&goal.id),
        None,
    );
    triage(
        &work,
        &revised,
        TriageDisposition::Linked,
        Some(&goal.id),
        None,
    );
    let revised = ingest(&work, "revised", "second").trigger;
    let concern = policy(
        &vault.session("maintainer", Mode::Policy),
        PolicyKind::Concern,
        "Investigate checkout retries.",
    );
    let mut runtime = Runtime::new().unwrap();
    let mut cursor = Value::Null;
    let mut seen = BTreeSet::new();
    let mut concerns = BTreeSet::new();
    let mut continued = false;
    let mut finished = false;
    for _ in 0..8 {
        let page = run(
            &mut runtime,
            &read,
            INBOX,
            json!({"cursor": cursor, "limit": 1}),
        )
        .execution
        .result
        .expect("read a page of the planner inbox")
        .value;
        let triggers = page["triggers"].as_array().unwrap();
        assert!(triggers.len() <= 1);
        for entry in triggers {
            let id = entry["id"].as_str().unwrap();
            assert!(seen.insert(id.to_owned()));
            if id == revised.id {
                assert!(
                    entry["goal_ids"]
                        .as_array()
                        .unwrap()
                        .contains(&json!(goal.id))
                );
            }
        }
        concerns.extend(ids(&page["concerns"]).into_iter().map(str::to_owned));
        if !page["has_more"].as_bool().unwrap() {
            finished = true;
            break;
        }
        let next = &page["next_cursor"];
        assert!(next.is_string());
        assert_ne!(next, &cursor);
        cursor = next.clone();
        continued = true;
    }
    assert!(finished && continued);
    assert_eq!(seen, BTreeSet::from([untriaged.trigger.id, revised.id]));
    assert_eq!(concerns, BTreeSet::from([concern.id]));
}

#[test]
fn test_run_009_brief_aliases_preserve_pinned_evidence_and_changed_pages_are_bounded() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let read = vault.session(ACTOR, Mode::Read);
    let before = work.changes(Changes::default()).unwrap().through;
    let evidence = work
        .add_observation(observation("basis", "Evidence from the original run"))
        .unwrap()
        .item;
    let assessment = work
        .create_assessment(CreateAssessment {
            title: "Checkout retries".into(),
            conclusion: "The fixture caused a retry".into(),
            body: "Evidence from the original run".into(),
            basis: vec![BasisRef {
                item_id: evidence.id.clone(),
                revision: evidence.revision,
            }],
            scope: "Checkout path".into(),
            uncertainty: "Only one retry was observed".into(),
            basis_note: String::new(),
            tags: None,
            request_id: "assessment".into(),
        })
        .unwrap()
        .item;
    work.set_observation_state(vault::SetObservationState {
        item_id: evidence.id.clone(),
        expected_revision: evidence.revision,
        state: vault::ObservationState::Archived,
        request_id: "archive".into(),
    })
    .unwrap();
    let goal = goal(&work, None);
    let task = task(&work, &goal);

    let mut runtime = Runtime::new().unwrap();
    let pack = run(
        &mut runtime,
        &read,
        ASSESSMENT_BRIEF,
        json!({"assessment_id": assessment.id, "max_bytes": 8_000}),
    )
    .execution
    .result
    .unwrap()
    .value;
    assert_eq!(
        pack["assessment"]["payload"]["uncertainty"],
        assessment.payload.uncertainty
    );
    assert_eq!(
        pack["assessment"]["payload"]["scope"],
        assessment.payload.scope
    );
    assert_eq!(pack["basis"][0]["record"], json!(evidence));
    assert_eq!(pack["basis"][0]["review"]["state"], "archived");
    assert!(serde_json::to_vec(&pack).unwrap().len() <= 8_000);

    let goal_pack = run(
        &mut runtime,
        &read,
        GOAL_BRIEF,
        json!({"goal_id": goal.id, "max_bytes": 8_000}),
    )
    .execution
    .result
    .unwrap()
    .value;
    assert_eq!(
        goal_pack["goal"]["payload"]["outcome"],
        goal.payload.outcome
    );
    assert_eq!(
        goal_pack["goal"]["payload"]["acceptance_criteria"],
        json!(goal.payload.acceptance_criteria)
    );
    assert_eq!(goal_pack["tasks"][0]["task"]["id"], task.id);
    assert!(serde_json::to_vec(&goal_pack).unwrap().len() <= 8_000);

    let expected = read
        .changes(Changes {
            after: Some(before.clone()),
            through: None,
            kinds: Some(vec![RecordKind::Task]),
            limit: 1,
        })
        .unwrap();
    assert!(expected.changes.is_empty());
    assert!(expected.has_more);
    let mut page = run(
        &mut runtime,
        &read,
        CHANGED,
        json!({"after": before, "limit": 1, "kinds": ["task"]}),
    )
    .execution
    .result
    .unwrap()
    .value;
    assert_eq!(page, json!(expected));
    let mut records = Vec::new();
    for _ in 0..5 {
        if page["has_more"] == false {
            break;
        }
        page = run(&mut runtime, &read, CHANGED, json!({
            "after": page["next_cursor"], "through": page["through"], "limit": 1, "kinds": ["task"],
        })).execution.result.unwrap().value;
        records.extend(page["changes"].as_array().unwrap().iter().cloned());
    }
    assert_eq!(page["has_more"], false);
    assert_eq!(
        records,
        [json!({"item_id": task.id, "revision": task.revision, "kind": "task"})]
    );
}

#[test]
fn test_run_009_review_due_separates_freshness_checks_from_unrelated_scopes() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let read = vault.session(ACTOR, Mode::Read);
    let due = ingest(&work, "due", "initial");
    let future = ingest(&work, "future", "initial");
    triage(
        &work,
        &due,
        TriageDisposition::Deferred,
        None,
        Some("2000-01-01T00:00:00Z"),
    );
    triage(
        &work,
        &future,
        TriageDisposition::Deferred,
        None,
        Some("2100-01-01T00:00:00Z"),
    );
    let stale = work
        .add_observation(observation("stale", "Old route evidence"))
        .unwrap()
        .item;
    let unrelated = work
        .add_observation(observation(
            "other-scope",
            "Evidence with a disputed method",
        ))
        .unwrap()
        .item;
    let evidence = work
        .add_observation(observation("recheck", "Evidence from today's check"))
        .unwrap()
        .item;
    let check = |item: &vault::Observation, scope: &str, outcome, request_id: &str| {
        work.record_check(RecordCheck {
            item_id: item.id.clone(),
            expected_content_revision: item.content_revision,
            outcome,
            method: "Rerun the checkout fixture".into(),
            scope: scope.into(),
            evidence_ids: vec![evidence.id.clone()],
            note: "Compared with the most recent trace".into(),
            request_id: request_id.into(),
        })
        .unwrap();
    };
    check(
        &stale,
        "freshness",
        CheckOutcome::Contradicted,
        "check-stale",
    );
    check(&stale, "method", CheckOutcome::Confirmed, "method-ok");
    check(
        &unrelated,
        "method",
        CheckOutcome::Contradicted,
        "method-failed",
    );
    let mut runtime = Runtime::new().unwrap();
    let mut reviews = |limit: usize| {
        let mut cursor = Value::Null;
        let mut deferred = BTreeSet::new();
        let mut stale = BTreeSet::new();
        let mut continued = false;
        for _ in 0..12 {
            let page = run(
                &mut runtime,
                &read,
                REVIEW_DUE,
                json!({"due_at": "2000-01-01T00:00:00Z", "cursor": cursor, "limit": limit}),
            )
            .execution
            .result
            .expect("read due review candidates")
            .value;
            let deferred_page = ids(&page["deferred_triggers"]);
            let stale_page = ids(&page["stale_observations"]);
            assert!(deferred_page.len() <= limit);
            assert!(stale_page.len() <= limit);
            for id in deferred_page {
                assert!(
                    deferred.insert(id.to_owned()),
                    "duplicate deferred trigger {id}"
                );
            }
            for id in stale_page {
                assert!(
                    stale.insert(id.to_owned()),
                    "duplicate stale observation {id}"
                );
            }
            if !page["has_more"].as_bool().unwrap() {
                return (deferred, stale, continued);
            }
            let next = &page["next_cursor"];
            assert!(next.is_string());
            assert_ne!(next, &cursor);
            cursor = next.clone();
            continued = true;
        }
        panic!("review cursor did not reach the end of the fixture");
    };
    let (deferred, reported, continued) = reviews(1);
    assert!(continued);
    assert_eq!(deferred, BTreeSet::from([due.trigger.id]));
    assert_eq!(reported, BTreeSet::from([stale.id.clone()]));
    check(&stale, "freshness", CheckOutcome::Confirmed, "fresh-again");
    let (_, reported, _) = reviews(20);
    assert!(reported.is_empty());
}
