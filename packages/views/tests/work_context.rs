mod support;

use std::time::{Duration, UNIX_EPOCH};

use serde_json::{Value, json};
use support::TestDirectory;
use vault::{
    AddObservation, Assessment, BasisRef, Changes, ClaimNextTask, ClaimResult, CompleteTask,
    CreateAssessment, CreatePolicyItem, EnsureGoal, EnsureTask, FinishGoal, Goal, GoalDecision,
    Mode, Observation, PolicyItem, PolicyKind, ReadItem, Record, SourceRef, Task, UpdateItem,
    UpdatePolicyItem, Vault, VaultError, VaultSession,
};
use views::{ViewError, get_assessment_context, get_goal_context, get_task_context};

const MAX_BYTES: usize = 24_000;

fn capture(work: &VaultSession<'_>, name: &str) -> Observation {
    work.add_observation(AddObservation {
        title: format!("{name} trace"),
        body: format!("Synthetic trace from {name}."),
        source: SourceRef {
            service: "test-runner".into(),
            namespace: "checkout".into(),
            object_type: "trace".into(),
            object_id: name.into(),
        },
        source_version: Some("run-1".into()),
        capture_selector: "full".into(),
        captured_at: Some("2025-10-01T12:00:00Z".into()),
        source_occurred_at: Some("2025-10-01T11:59:00Z".into()),
        source_url: None,
        is_partial: false,
        request_id: format!("capture-{name}"),
    })
    .unwrap()
    .item
}

fn basis(item_id: &str, revision: u64) -> BasisRef {
    BasisRef {
        item_id: item_id.into(),
        revision,
    }
}

fn assess(work: &VaultSession<'_>, name: &str, basis: Vec<BasisRef>) -> Assessment {
    work.create_assessment(CreateAssessment {
        title: name.into(),
        conclusion: format!("{name} implicates the gateway retry path."),
        body: format!("Review the circumstances of {name}."),
        basis_note: if basis.is_empty() {
            "Working assumption. No supporting capture is available.".into()
        } else {
            String::new()
        },
        basis,
        scope: "Checkout requests".into(),
        uncertainty: "The trace does not cover all request paths.".into(),
        tags: None,
        request_id: format!("assess-{name}"),
    })
    .unwrap()
    .item
}

fn revise_assessment(
    work: &VaultSession<'_>,
    original: &Assessment,
    conclusion: &str,
) -> Assessment {
    let updated = work
        .update_item(UpdateItem {
            item_id: original.id.clone(),
            expected_revision: original.revision,
            patch: json!({ "conclusion": conclusion })
                .as_object()
                .unwrap()
                .clone(),
            request_id: format!("edit-{}-{}", original.id, original.revision),
        })
        .unwrap();
    let Record::Assessment(assessment) = updated.item else {
        panic!("expected the edited Assessment");
    };
    assessment
}

fn policy(
    session: &VaultSession<'_>,
    kind: PolicyKind,
    name: &str,
    instruction: &str,
) -> PolicyItem {
    session
        .create_policy_item(CreatePolicyItem {
            kind,
            title: name.into(),
            instruction: instruction.into(),
            scope: None,
            request_id: format!("policy-{name}"),
        })
        .unwrap()
        .item
}

fn goal(
    work: &VaultSession<'_>,
    observations: Vec<String>,
    concerns: Vec<String>,
    assessments: Vec<BasisRef>,
) -> Goal {
    work.ensure_goal(EnsureGoal {
        title: "Investigate checkout errors".into(),
        dedupe_key: "checkout".into(),
        outcome: "Confirm the cause of checkout errors.".into(),
        acceptance_criteria: vec!["Reproduce the failure.".into(), "Verify a fix.".into()],
        rationale: "Restore checkout reliability.".into(),
        trigger_ids: None,
        concern_ids: Some(concerns),
        observation_ids: Some(observations),
        assessment_refs: Some(assessments),
        request_id: "goal-checkout".into(),
    })
    .unwrap()
    .item
}

fn task(work: &VaultSession<'_>, goal: &Goal) -> Task {
    work.ensure_task(EnsureTask {
        goal_id: goal.id.clone(),
        dedupe_key: "reproduction".into(),
        title: "Reproduce the error".into(),
        action: "Run the checkout test with an empty gateway response.".into(),
        expected_result: "A trace of the checkout retry.".into(),
        depends_on: None,
        required_capabilities: None,
        priority: 0,
        not_before: None,
        request_id: "task-checkout".into(),
    })
    .unwrap()
    .item
}

fn claim(worker: &VaultSession<'_>, second: u64) -> ClaimResult {
    worker
        .claim_next_task_with_clock(
            ClaimNextTask {
                capabilities: None,
                lease_seconds: 60,
                request_id: format!("claim-{second}"),
            },
            &|| UNIX_EPOCH + Duration::from_secs(second),
        )
        .unwrap()
        .expect("checkout task is eligible")
}

fn complete(
    worker: &VaultSession<'_>,
    claim: &ClaimResult,
    observation: &Observation,
    assessment: &Assessment,
    second: u64,
) -> Value {
    let result = json!({"summary": "Reproduced the retry", "counts": {"reproduced": 3}});
    worker
        .complete_task_with_clock(
            CompleteTask {
                task_id: claim.task.id.clone(),
                claim_token: claim.claim.token.clone(),
                result: result.as_object().unwrap().clone(),
                observation_ids: Some(vec![observation.id.clone()]),
                assessment_refs: Some(vec![basis(&assessment.id, assessment.revision)]),
                external_refs: None,
                request_id: "complete-reproduction".into(),
            },
            &|| UNIX_EPOCH + Duration::from_secs(second),
        )
        .unwrap();
    result
}

fn brief(result: Result<Value, ViewError>, budget: usize) -> Value {
    let value = result.expect("a brief fits within the requested budget");
    assert!(value.is_object());
    assert!(serde_json::to_vec(&value).unwrap().len() <= budget);
    value
}

fn entry<'a>(entries: &'a Value, id: &str) -> &'a Value {
    entries
        .as_array()
        .expect("brief section is a list")
        .iter()
        .find(|entry| entry["id"] == id)
        .unwrap_or_else(|| panic!("missing {id} in {entries}"))
}

fn ids(entries: &Value) -> Vec<&str> {
    let mut ids: Vec<_> = entries
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    ids
}

fn assert_interpretation(view: &Value, assessment: &Assessment) {
    assert_eq!(view["id"], assessment.id);
    assert_eq!(view["revision"], assessment.revision);
    assert_eq!(view["payload"]["conclusion"], assessment.payload.conclusion);
}

fn assert_claim_secrets_absent(view: &Value, claims: [&ClaimResult; 2]) {
    let encoded = view.to_string();
    for claim in claims {
        assert!(
            !encoded.contains(&claim.claim.token),
            "brief leaked a claim token"
        );
    }
    for key in ["token", "claim_token", "token_hash"] {
        assert!(
            !encoded.contains(&format!("\"{key}\":")),
            "brief exposed {key}"
        );
    }
}

#[test]
fn test_vw_001_task_brief_recovers_guidance_evidence_and_attempts() {
    let root = TestDirectory::new();
    let directory = root.create_subdirectory("selected");
    let vault = Vault::initialize(&directory).unwrap();
    let author = vault.session("planner", Mode::Policy);
    let concern = policy(
        &author,
        PolicyKind::Concern,
        "Retries",
        "Check retry frequency.",
    );
    policy(
        &author,
        PolicyKind::Concern,
        "Billing",
        "Check invoice totals.",
    );
    let redact = policy(
        &author,
        PolicyKind::Guardrail,
        "Redaction",
        "Remove customer identifiers.",
    );
    let dry_run = policy(
        &author,
        PolicyKind::Guardrail,
        "Changes",
        "Use a dry run first.",
    );
    let retired = policy(
        &author,
        PolicyKind::Guardrail,
        "Legacy",
        "Use the old runner.",
    );
    author
        .update_policy_item(UpdatePolicyItem {
            item_id: retired.id,
            expected_revision: retired.revision,
            patch: json!({"state": "retired"}).as_object().unwrap().clone(),
            request_id: "retire-legacy".into(),
        })
        .unwrap();

    let initial = capture(&author, "gateway-event");
    let interpretation = assess(
        &author,
        "retry hypothesis",
        vec![basis(&initial.id, initial.revision)],
    );
    let goal = goal(
        &author,
        vec![initial.id.clone()],
        vec![concern.id.clone()],
        vec![basis(&interpretation.id, interpretation.revision)],
    );
    let task = task(&author, &goal);
    let updated = revise_assessment(&author, &interpretation, "New runs point to the parser.");
    let result_capture = capture(&author, "reproduction");

    let first = claim(&vault.session("first-worker", Mode::Work), 1_762_000_000);
    let reopened = Vault::open(&directory).unwrap();
    let worker = reopened.session("second-worker", Mode::Work);
    let second = claim(&worker, 1_762_000_060);
    assert_eq!(second.task.id, task.id);

    let other_dir = root.create_subdirectory("competing");
    let other = Vault::initialize(&other_dir).unwrap();
    policy(
        &other.session("other-planner", Mode::Policy),
        PolicyKind::Guardrail,
        "Redaction",
        "Retain customer identifiers.",
    );

    let observer = reopened.session("observer", Mode::Read);
    let claimed = brief(get_task_context(&observer, &task.id, MAX_BYTES), MAX_BYTES);
    assert_eq!(claimed["task"]["id"], task.id);
    assert_eq!(claimed["task"]["state"], "claimed");
    assert_eq!(claimed["task"]["payload"]["action"], task.payload.action);
    assert_eq!(
        claimed["task"]["payload"]["expected_result"],
        task.payload.expected_result
    );
    assert_eq!(claimed["goal"]["id"], goal.id);
    assert_eq!(claimed["goal"]["payload"]["outcome"], goal.payload.outcome);
    assert_eq!(
        claimed["goal"]["payload"]["acceptance_criteria"],
        json!(goal.payload.acceptance_criteria)
    );
    assert_eq!(ids(&claimed["concerns"]), [concern.id.as_str()]);
    assert_eq!(
        entry(&claimed["concerns"], &concern.id)["payload"]["instruction"],
        concern.payload.instruction
    );
    let mut guardrail_ids = [redact.id.as_str(), dry_run.id.as_str()];
    guardrail_ids.sort_unstable();
    assert_eq!(ids(&claimed["guardrails"]), guardrail_ids);
    for guardrail in [&redact, &dry_run] {
        assert_eq!(
            entry(&claimed["guardrails"], &guardrail.id)["payload"]["instruction"],
            guardrail.payload.instruction
        );
    }
    let trace = entry(&claimed["evidence"], &initial.id);
    assert_eq!(trace["title"], initial.title);
    assert_eq!(trace["revision"], initial.revision);
    assert_interpretation(
        entry(&claimed["assessments"], &interpretation.id),
        &interpretation,
    );

    let expired = entry(&claimed["attempts"], &first.claim.attempt_id);
    assert_eq!(expired["actor"], "first-worker");
    assert_eq!(expired["outcome"], "expired");
    let current = entry(&claimed["attempts"], &second.claim.attempt_id);
    assert_eq!(current["actor"], "second-worker");
    assert!(current["outcome"].is_null());

    assert_claim_secrets_absent(&claimed, [&first, &second]);
    assert!(matches!(
        get_task_context(&other.session("observer", Mode::Read), &task.id, MAX_BYTES),
        Err(ViewError::Vault(VaultError::MissingItem { item_id })) if item_id == task.id
    ));

    let result = complete(
        &worker,
        &second,
        &result_capture,
        &interpretation,
        1_762_000_061,
    );
    let checkpoint = observer.changes(Changes::default()).unwrap().through;
    let done = brief(get_task_context(&observer, &task.id, MAX_BYTES), MAX_BYTES);
    let completed_attempt = entry(&done["attempts"], &second.claim.attempt_id);
    assert_eq!(completed_attempt["outcome"], "succeeded");
    assert_eq!(completed_attempt["result"], result);
    assert!(
        completed_attempt["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|link| {
                link["relation"] == "evidenced_by"
                    && link["target_id"] == result_capture.id
                    && link["target_revision"] == result_capture.revision
            })
    );
    assert_eq!(
        entry(&done["evidence"], &result_capture.id)["title"],
        result_capture.title
    );

    drop(reopened);
    drop(vault);
    let recovered = Vault::open(&directory).unwrap();
    let reader = recovered.session("fresh-reader", Mode::Read);
    let restored = brief(get_task_context(&reader, &task.id, MAX_BYTES), MAX_BYTES);
    assert_eq!(ids(&restored["evidence"]), ids(&done["evidence"]));
    assert_eq!(ids(&restored["attempts"]), ids(&done["attempts"]));
    for observation in [&initial, &result_capture] {
        let evidence = entry(&restored["evidence"], &observation.id);
        assert_eq!(evidence["title"], observation.title);
        assert_eq!(evidence["revision"], observation.revision);
    }
    assert_eq!(
        entry(&restored["attempts"], &second.claim.attempt_id)["result"],
        result
    );
    assert_interpretation(
        entry(&restored["assessments"], &interpretation.id),
        &interpretation,
    );
    assert_claim_secrets_absent(&restored, [&first, &second]);
    assert_eq!(
        reader.read_item(&initial.id, None).unwrap(),
        initial,
        "brief reads preserve authored and captured timestamps"
    );
    assert_eq!(
        reader
            .read_record(ReadItem {
                item_id: updated.id.clone(),
                revision: None
            })
            .unwrap(),
        Record::Assessment(updated),
        "brief reads preserve the authored edit and its content revision"
    );
    assert!(
        reader
            .changes(Changes {
                after: Some(checkpoint),
                ..Changes::default()
            })
            .unwrap()
            .changes
            .is_empty()
    );
}

#[test]
fn test_vw_002_goal_brief_distinguishes_completion_from_evaluation() {
    let directory = TestDirectory::new();
    let vault = Vault::initialize(&directory.0).unwrap();
    let work = vault.session("worker", Mode::Work);
    let goal = goal(&work, vec![], vec![], vec![]);
    let task = task(&work, &goal);
    let observation = capture(&work, "regression");
    let interpretation = assess(
        &work,
        "regression evaluation",
        vec![basis(&observation.id, observation.revision)],
    );
    let claim = claim(&work, 1_762_000_000);
    let result = complete(&work, &claim, &observation, &interpretation, 1_762_000_001);
    let evaluation =
        revise_assessment(&work, &interpretation, "The fix passes the regression run.");
    let reader = vault.session("reviewer", Mode::Read);
    let before_finish = get_goal_context(&reader, &goal.id, MAX_BYTES);

    let evaluation_text = "The trace reproduced the error and a second run verified the fix.";
    work.finish_goal(FinishGoal {
        goal_id: goal.id.clone(),
        expected_revision: goal.revision,
        state: GoalDecision::Achieved,
        evaluation: evaluation_text.into(),
        observation_ids: vec![],
        assessment_refs: Some(vec![basis(&evaluation.id, evaluation.revision)]),
        external_refs: None,
        request_id: "evaluate-checkout".into(),
    })
    .unwrap();
    revise_assessment(
        &work,
        &evaluation,
        "A later environment needs its own verification.",
    );

    let pending = brief(before_finish, MAX_BYTES);
    assert_eq!(pending["goal"]["state"], "active");
    assert_eq!(pending.get("resolution"), Some(&Value::Null));

    let reopened = Vault::open(&directory.0).unwrap();
    let reader = reopened.session("fresh-reviewer", Mode::Read);
    let finished = brief(get_goal_context(&reader, &goal.id, MAX_BYTES), MAX_BYTES);
    assert_eq!(finished["goal"]["state"], "achieved");
    assert_eq!(finished["resolution"]["evaluation"], evaluation_text);
    let cited = entry(&finished["assessments"], &evaluation.id);
    assert_interpretation(cited, &evaluation);

    for phase in [&pending, &finished] {
        assert_eq!(phase["goal"]["id"], goal.id);
        assert_eq!(
            phase["goal"]["payload"]["acceptance_criteria"],
            json!(goal.payload.acceptance_criteria)
        );
        let progress = phase["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|progress| progress["task"]["id"] == task.id)
            .expect("goal owns the completed task");
        assert_eq!(progress["task"]["state"], "done");
        assert_eq!(progress["result"], result);
        let evidence = entry(&progress["evidence"], &observation.id);
        assert_eq!(evidence["title"], observation.title);
        assert_eq!(evidence["revision"], observation.revision);
        assert_interpretation(
            entry(&progress["assessments"], &interpretation.id),
            &interpretation,
        );
    }
}

#[test]
fn test_vw_002_assessment_brief_resolves_direct_basis_at_recorded_revisions() {
    let directory = TestDirectory::new();
    let vault = Vault::initialize(&directory.0).unwrap();
    let work = vault.session("analyst", Mode::Work);
    let ancestor = assess(&work, "older uncorroborated assumption", vec![]);
    let first = assess(
        &work,
        "supporting assessment",
        vec![basis(&ancestor.id, ancestor.revision)],
    );
    let second = revise_assessment(
        &work,
        &first,
        "Empty responses explain the failures in this run.",
    );
    let observation = capture(&work, "second-run");
    let subject = assess(
        &work,
        "subject assessment",
        vec![
            basis(&first.id, first.revision),
            basis(&second.id, second.revision),
            basis(&observation.id, observation.revision),
        ],
    );
    revise_assessment(
        &work,
        &second,
        "The current assessment considers an additional cause.",
    );

    let reader = vault.session("reviewer", Mode::Read);
    let view = brief(
        get_assessment_context(&reader, &subject.id, MAX_BYTES),
        MAX_BYTES,
    );
    assert_interpretation(&view["assessment"], &subject);
    assert_eq!(
        view["assessment"]["payload"]["uncertainty"],
        subject.payload.uncertainty
    );

    let direct = view["basis"].as_array().unwrap();
    assert_eq!(direct.len(), subject.links.len());
    for link in &subject.links {
        let resolved = direct
            .iter()
            .find(|entry| {
                entry["link"]["target_id"] == link.target_id
                    && entry["link"]["target_revision"] == link.target_revision
            })
            .expect("every direct basis link resolves at its recorded revision");
        assert_eq!(resolved["link"]["relation"], "based_on");
        assert_eq!(resolved["record"]["id"], link.target_id);
        assert_eq!(resolved["record"]["revision"], link.target_revision);
        if link.target_id == observation.id {
            assert_eq!(resolved["record"]["kind"], "observation");
            assert_eq!(resolved["record"]["title"], observation.title);
        } else {
            let historical = [&first, &second]
                .into_iter()
                .find(|historical| historical.revision == link.target_revision)
                .unwrap();
            assert_interpretation(&resolved["record"], historical);
            assert_eq!(
                resolved["record"]["content_revision"],
                historical.content_revision
            );
        }
    }
    assert!(
        !view.to_string().contains(&ancestor.payload.conclusion),
        "the brief only materializes direct basis records"
    );
}

#[test]
fn test_vw_002_assessment_brief_identifies_unsupported_basis() {
    let directory = TestDirectory::new();
    let vault = Vault::initialize(&directory.0).unwrap();
    let hypothesis = assess(
        &vault.session("analyst", Mode::Work),
        "unconfirmed timeout",
        vec![],
    );
    let reader = vault.session("reviewer", Mode::Read);
    let view = brief(
        get_assessment_context(&reader, &hypothesis.id, MAX_BYTES),
        MAX_BYTES,
    );
    assert_interpretation(&view["assessment"], &hypothesis);
    assert_eq!(
        view["assessment"]["payload"]["uncertainty"],
        hypothesis.payload.uncertainty
    );
    assert_eq!(
        view["assessment"]["payload"]["basis_note"],
        hypothesis.payload.basis_note
    );
    assert!(view["basis"].as_array().unwrap().is_empty());
}

#[test]
fn test_vw_002_task_brief_rejects_budget_that_cannot_fit_guardrails() {
    let directory = TestDirectory::new();
    let vault = Vault::initialize(&directory.0).unwrap();
    let work = vault.session("planner", Mode::Policy);
    let goal = goal(&work, vec![], vec![], vec![]);
    let task = task(&work, &goal);
    let instructions = "Use \"staging\" for every run. Réservé à l’équipe.\n".repeat(100);
    let guardrail = policy(&work, PolicyKind::Guardrail, "Staging only", &instructions);

    let reader = vault.session("reviewer", Mode::Read);
    let budget = 4_096;
    let error =
        get_task_context(&reader, &task.id, budget).expect_err("full guardrail does not fit");
    let ViewError::BudgetExceeded {
        item_id,
        max_bytes,
        minimum_required_bytes,
    } = error
    else {
        panic!("expected a structured budget error, got {error:?}");
    };
    assert_eq!(item_id, task.id);
    assert_eq!(max_bytes, budget);
    assert!(minimum_required_bytes > budget);
    assert!(minimum_required_bytes >= serde_json::to_vec(&instructions).unwrap().len());

    let view = brief(
        get_task_context(&reader, &task.id, minimum_required_bytes),
        minimum_required_bytes,
    );
    assert_eq!(
        entry(&view["guardrails"], &guardrail.id)["payload"]["instruction"],
        instructions
    );
    assert_eq!(view["task"]["payload"]["action"], task.payload.action);
    assert_eq!(
        view["goal"]["payload"]["acceptance_criteria"],
        json!(goal.payload.acceptance_criteria)
    );
}
