use vault::{OpenTaskState, SetTaskState};
use views::InvocationView;

use super::*;

fn assert_size(view: &Value, budget: usize) -> usize {
    let actual = serde_json::to_vec(view).unwrap().len();
    assert!(actual <= budget);
    assert_eq!(view["encoded_bytes"], actual);
    actual
}

fn contains_ref(entries: &Value, id: &str, revision: u64) -> bool {
    entries
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["item_id"] == id && entry["revision"] == revision)
}

#[test]
fn test_vw_005_task_brief_reports_omissions_and_delivered_evidence() {
    assert_bounded_brief("task");
}

#[test]
fn test_vw_005_goal_brief_reports_omissions_and_delivered_evidence() {
    assert_bounded_brief("goal");
}

#[test]
fn test_vw_005_assessment_brief_reports_omissions_and_delivered_evidence() {
    assert_bounded_brief("assessment");
}

fn assert_bounded_brief(kind: &str) {
    let directory = TestDirectory::new();
    let vault = Vault::initialize(&directory.0).unwrap();
    let author = vault.session("planner", Mode::Policy);
    let body = "\"café\" and a 🧪 sample\n".repeat(2_000);
    let observation = capture_text(&author, "large result", body.clone());
    let interpretation = assess(
        &author,
        "checkout result",
        vec![basis(&observation.id, observation.revision)],
    );
    let goal = goal(&author, vec![], vec![], vec![]);
    let task = task(&author, &goal);
    let guardrail = policy(
        &author,
        PolicyKind::Guardrail,
        "Staging only",
        "Use the staging runner.",
    );
    let worker = vault.session("worker", Mode::Work);
    let claim = claim(&worker, 1_762_000_000);
    let result = complete(
        &worker,
        &claim,
        &observation,
        &interpretation,
        1_762_000_001,
    );
    let revised = revise_assessment(
        &author,
        &interpretation,
        "Newer conclusion from a separate run.",
    );
    let archived = author
        .set_observation_state(SetObservationState {
            item_id: observation.id.clone(),
            expected_revision: observation.revision,
            state: ObservationState::Archived,
            request_id: "archive-result".into(),
        })
        .unwrap()
        .item;

    let reader = vault.session("reader", Mode::Read);
    let operation = format!("get_{kind}_context");
    let read = |view: &InvocationView<'_, '_>, budget| match kind {
        "task" => ("/evidence/0", view.get_task_context(&task.id, budget)),
        "goal" => (
            "/tasks/0/evidence/0",
            view.get_goal_context(&goal.id, budget),
        ),
        "assessment" => (
            "/basis/0/record",
            view.get_assessment_context(&interpretation.id, budget),
        ),
        _ => panic!("unknown brief kind {kind}"),
    };
    let full_budget = 128 * 1024;
    let (_, full) = read(&InvocationView::new(&reader, "full-brief"), full_budget);
    let full = full.unwrap();
    let view = InvocationView::new(&reader, "compact-brief");
    let (evidence_path, compact) = read(&view, MAX_BYTES);
    let compact = compact.unwrap();
    let evidence = compact
        .pointer(evidence_path)
        .expect("brief includes evidence");
    assert_eq!(full.pointer(evidence_path).unwrap()["body"], body);
    assert_eq!(evidence.get("body"), None);
    assert_eq!(evidence["id"], observation.id);
    assert_eq!(evidence["revision"], observation.revision);
    assert_eq!(evidence["title"], observation.title);
    assert!(assert_size(&full, full_budget) > assert_size(&compact, MAX_BYTES));
    assert!(full["omitted"].as_array().unwrap().is_empty());
    assert!(contains_ref(
        &full["included"],
        &observation.id,
        observation.revision
    ));
    assert!(contains_ref(
        &compact["included"],
        &observation.id,
        observation.revision
    ));
    assert!(compact["omitted"].as_array().unwrap().iter().any(|entry| {
        entry["item_id"] == observation.id
            && entry["revision"] == observation.revision
            && entry["field"] == "body"
    }));
    assert!(!contains_ref(
        &compact["included"],
        &observation.id,
        archived.revision
    ));

    let interpretation_revision = if kind == "assessment" {
        revised.revision
    } else {
        interpretation.revision
    };
    assert!(contains_ref(
        &compact["included"],
        &interpretation.id,
        interpretation_revision
    ));
    match kind {
        "task" => {
            assert_eq!(compact["task"]["payload"]["action"], task.payload.action);
            assert_eq!(
                compact["task"]["payload"]["expected_result"],
                task.payload.expected_result
            );
            assert_eq!(compact["goal"]["payload"]["outcome"], goal.payload.outcome);
            assert_eq!(
                compact["goal"]["payload"]["acceptance_criteria"],
                json!(goal.payload.acceptance_criteria)
            );
            assert_eq!(
                entry(&compact["guardrails"], &guardrail.id)["payload"]["instruction"],
                guardrail.payload.instruction
            );
        }
        "goal" => {
            assert_eq!(compact["goal"]["payload"]["outcome"], goal.payload.outcome);
            assert_eq!(
                compact["goal"]["payload"]["acceptance_criteria"],
                json!(goal.payload.acceptance_criteria)
            );
            assert_eq!(compact["tasks"][0]["result"], result);
        }
        _ => {
            assert_eq!(
                compact["assessment"]["payload"]["conclusion"],
                revised.payload.conclusion
            );
            assert_eq!(compact["basis"][0]["review"]["state"], "archived");
        }
    }

    let report = reader.materializations("compact-brief").unwrap();
    let event = report
        .events
        .iter()
        .find(|event| event.content.item_id == observation.id)
        .expect("the delivered evidence envelope must be counted");
    assert_eq!(event.invocation_id, "compact-brief");
    assert_eq!(event.actor, "reader");
    assert_eq!(event.content.revision, observation.revision);
    assert_eq!(event.content.operation, operation);
    assert_eq!(event.content.line_range, None);
    assert_eq!(event.content.bytes, evidence.to_string().len());
    assert!(report.events.iter().all(|event| contains_ref(
        &compact["included"],
        &event.content.item_id,
        event.content.revision
    )));
}

#[test]
fn test_vw_005_budget_error_is_retryable_and_missing_is_distinct() {
    let directory = TestDirectory::new();
    let vault = Vault::initialize(&directory.0).unwrap();
    let author = vault.session("planner", Mode::Policy);
    let goal = goal(&author, vec![], vec![], vec![]);
    let task = task(&author, &goal);
    let instructions = "Use \"staging\". Réservé à l’équipe.\n".repeat(400);
    let guardrail = policy(
        &author,
        PolicyKind::Guardrail,
        "Staging only",
        &instructions,
    );
    let other_rule = policy(
        &author,
        PolicyKind::Guardrail,
        "Redact logs",
        "Remove identifying data.",
    );
    let reader = vault.session("reader", Mode::Read);
    let view = InvocationView::new(&reader, "budget-retry");
    let budget = 512;
    let error = view.get_task_context(&task.id, budget).unwrap_err();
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
    assert!(minimum_required_bytes >= serde_json::to_vec(&instructions).unwrap().len());

    for kind in ["task", "goal", "assessment"] {
        let missing = format!("{kind}-missing");
        let result = match kind {
            "task" => view.get_task_context(&missing, budget),
            "goal" => view.get_goal_context(&missing, budget),
            _ => view.get_assessment_context(&missing, budget),
        };
        assert!(
            matches!(result, Err(ViewError::Vault(VaultError::MissingItem { item_id })) if item_id == missing)
        );
    }
    assert!(
        reader
            .materializations("budget-retry")
            .unwrap()
            .events
            .is_empty()
    );

    let compact = view
        .get_task_context(&task.id, minimum_required_bytes)
        .unwrap();
    assert_eq!(
        assert_size(&compact, minimum_required_bytes),
        minimum_required_bytes
    );
    for rule in [&guardrail, &other_rule] {
        assert_eq!(
            entry(&compact["guardrails"], &rule.id)["payload"]["instruction"],
            rule.payload.instruction
        );
        assert!(contains_ref(&compact["included"], &rule.id, rule.revision));
    }
    assert_eq!(compact["task"]["payload"]["action"], task.payload.action);
    assert_eq!(
        compact["task"]["payload"]["expected_result"],
        task.payload.expected_result
    );
    assert_eq!(compact["goal"]["payload"]["outcome"], goal.payload.outcome);
    assert_eq!(
        compact["goal"]["payload"]["acceptance_criteria"],
        json!(goal.payload.acceptance_criteria)
    );
}

#[test]
fn test_vw_005_task_brief_reports_current_dependency_outcomes() {
    let directory = TestDirectory::new();
    let vault = Vault::initialize(&directory.0).unwrap();
    let author = vault.session("planner", Mode::Policy);
    let goal = goal(&author, vec![], vec![], vec![]);
    let completed = task(&author, &goal);
    let make_task = |name: &str, depends_on: Option<Vec<String>>| {
        author
            .ensure_task(EnsureTask {
                goal_id: goal.id.clone(),
                dedupe_key: name.into(),
                title: name.into(),
                action: "Check retry behaviour.".into(),
                expected_result: "A reproducible test run.".into(),
                depends_on,
                required_capabilities: None,
                priority: 0,
                not_before: None,
                request_id: format!("create-{name}"),
            })
            .unwrap()
            .item
    };
    let cancelled = make_task("manual reproduction", None);
    let successor = make_task(
        "compare traces",
        Some(vec![completed.id.clone(), cancelled.id.clone()]),
    );
    let cancelled = author
        .set_task_state(SetTaskState {
            task_id: cancelled.id,
            expected_revision: cancelled.revision,
            state: OpenTaskState::Cancelled,
            reason: "The staging image already has a checkout stub.".into(),
            revoke_claim: false,
            request_id: "cancel-manual".into(),
        })
        .unwrap()
        .item;
    let worker = vault.session("worker", Mode::Work);
    let claim = claim(&worker, 1_762_000_000);
    assert_eq!(claim.task.id, completed.id);
    let observation = capture(&worker, "reproduction outcome");
    let assessment = assess(
        &worker,
        "verified reproduction",
        vec![basis(&observation.id, observation.revision)],
    );
    let result = complete(&worker, &claim, &observation, &assessment, 1_762_000_001);
    let reader = vault.session("reader", Mode::Read);
    let Record::Task(done) = reader
        .read_record(ReadItem {
            item_id: completed.id,
            revision: None,
        })
        .unwrap()
    else {
        panic!("expected the completed predecessor");
    };

    let view = brief(
        get_task_context(&reader, &successor.id, MAX_BYTES),
        MAX_BYTES,
    );
    let dependencies = view["dependencies"]
        .as_array()
        .expect("brief includes dependency outcomes");
    assert_eq!(dependencies.len(), 2);
    for (task, state, result) in [
        (&done, "done", result),
        (&cancelled, "cancelled", Value::Null),
    ] {
        let dependency = dependencies
            .iter()
            .find(|entry| entry["item_id"] == task.id)
            .unwrap();
        assert_eq!(dependency["revision"], task.revision);
        assert_eq!(dependency["state"], state);
        assert_eq!(dependency["result"], result);
        assert!(contains_ref(&view["included"], &task.id, task.revision));
    }
}
