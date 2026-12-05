mod support;

use std::fs;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use runtime::{Execution, ExecutionError, Limits, Runtime};
use serde_json::{Value, json};
use support::{TestDirectory, object};
use vault::{
    AddObservation, ClaimNextTask, CompleteTask, CreatePolicyItem, EnsureGoal, EnsureTask,
    FinishGoal, Goal, GoalDecision, Mode, PolicyItem, PolicyKind, ReadItem, SourceRef, Task, Vault,
    VaultSession,
};

const PLANNER: &str = "planner:checkout";
const WORKER: &str = "worker:checkout";
const EPISODE: &str = "checkout-issue-123:reopen-2";
const EVALUATION: &str = "The reproduction and follow-up test satisfy the checkout criteria.";
const COMPLETE: &str = r#"
import context
context.complete_task(
    args['task_id'], claim_token=args['token'], result=args['result'],
    observation_ids=args['observation_ids'], assessment_refs=args['assessment_refs'],
    external_refs=args['external_refs'], request_id='complete',
)
"#;
const FINISH: &str = r#"
import context
context.finish_goal(
    args['goal_id'], expected_revision=args['goal_revision'], state='achieved',
    evaluation=args['evaluation'], observation_ids=args['observation_ids'],
    external_refs=args['external_refs'], assessment_refs=args['assessment_refs'],
    request_id='finish',
)
"#;
const ENSURE_TASK: &str = r#"
import context
context.ensure_task(
    goal_id=args['goal_id'], dedupe_key='reproduce', title='Reproduce checkout failure',
    action='Run the checkout test with an empty response',
    expected_result='A trace of the checkout retry',
    required_capabilities=['test-runner'], priority=5, request_id='task',
)
"#;
const CLAIM: &str = r#"
import context
context.claim_next_task(capabilities=['test-runner'], request_id='claim')
"#;

fn run(
    runtime: &mut Runtime,
    session: &VaultSession<'_>,
    source: &str,
    args: &Value,
) -> Result<Execution, ExecutionError> {
    runtime.execute(session, source, object(args.clone()), Limits::default())
}

fn record(id: &str, revision: Option<u64>) -> ReadItem {
    ReadItem {
        item_id: id.into(),
        revision,
    }
}

fn link(relation: &str, id: &str, revision: u64) -> Value {
    json!({"relation": relation, "target_id": id, "target_revision": revision})
}

fn has_link(item: &Value, link: &Value) {
    assert!(item["links"].as_array().unwrap().contains(link), "{item}");
}

fn policy(session: &VaultSession<'_>, kind: PolicyKind, instruction: &str) -> PolicyItem {
    session
        .create_policy_item(CreatePolicyItem {
            kind,
            title: "Checkout guidance".into(),
            instruction: instruction.into(),
            scope: None,
            request_id: "checkout-policy".into(),
        })
        .unwrap()
        .item
}

fn goal_definition() -> EnsureGoal {
    EnsureGoal {
        dedupe_key: "checkout".into(),
        title: "Investigate checkout".into(),
        outcome: "Identify the cause of empty gateway responses".into(),
        acceptance_criteria: vec!["Reproduce the failure and verify a fix".into()],
        rationale: String::new(),
        trigger_ids: None,
        concern_ids: None,
        observation_ids: None,
        assessment_refs: None,
        request_id: "goal".into(),
    }
}

fn goal(session: &VaultSession<'_>) -> Goal {
    session.ensure_goal(goal_definition()).unwrap().item
}

fn task(session: &VaultSession<'_>, goal: &Goal) -> Task {
    session
        .ensure_task(EnsureTask {
            goal_id: goal.id.clone(),
            dedupe_key: "reproduce".into(),
            title: "Reproduce checkout failure".into(),
            action: "Run the checkout test with an empty response".into(),
            expected_result: "A trace of the checkout retry".into(),
            depends_on: None,
            required_capabilities: Some(vec!["test-runner".into()]),
            priority: 5,
            not_before: None,
            request_id: "task".into(),
        })
        .unwrap()
        .item
}

fn expired_claim(session: &VaultSession<'_>) -> vault::ClaimResult {
    session
        .claim_next_task_with_clock(
            ClaimNextTask {
                capabilities: Some(vec!["test-runner".into()]),
                lease_seconds: 60,
                request_id: "first-claim".into(),
            },
            &|| UNIX_EPOCH + Duration::from_secs(1_762_000_000),
        )
        .unwrap()
        .expect("eligible task")
}

fn result() -> Value {
    json!({"summary": "Reproduced the retry", "metrics": [true, null, 3, 1.25]})
}

fn external_refs() -> Value {
    // Looks like record data but is a caller-supplied artifact reference.
    json!([{
        "kind": "task", "id": "external-job-17", "revision": 7,
        "payload": {"status": "verified", "checks": [true, null, 2]},
        "href": "https://artifacts.example.invalid/runs/17"
    }])
}

fn assert_no_token(public: &Value, token: &str) {
    let encoded = public.to_string();
    assert!(!encoded.contains(token), "claim token leaked");
    for key in ["token", "claim_token", "token_hash"] {
        assert!(!encoded.contains(&format!("\"{key}\":")), "leaked {key}");
    }
}

#[test]
fn test_run_003_runs_the_unmodified_sentry_planner_in_the_bound_vault() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let competing = root.vault("competing");
    let concern = policy(
        &selected.session("policy:checkout", Mode::Policy),
        PolicyKind::Concern,
        "Investigate checkout retries.",
    );
    let planner = selected.session(PLANNER, Mode::Work);
    let other_planner = competing.session(PLANNER, Mode::Work);
    let triage_request = format!("{EPISODE}:triage");
    other_planner
        .ensure_goal(EnsureGoal {
            request_id: triage_request.clone(),
            ..goal_definition()
        })
        .expect("seed a conflicting receipt scoped to the competing vault");
    let script = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../handoff/examples/sentry_planner.py"),
    )
    .expect("read the supplied planner");
    let args = json!({
        "concern_id": concern.id, "actor": "policy:checkout", "mode": "policy",
        "vault": root.0.join("competing"),
    });
    let mut runtime = Runtime::new().expect("open Monty pool");
    let first = run(&mut runtime, &planner, &script, &args).expect("run planner unchanged");
    let read = selected.session("reader:checkout", Mode::Read);
    let denied = run(&mut runtime, &read, &script, &args).expect_err("read caller cannot ingest");
    assert_eq!(denied.code, "CAPABILITY_DENIED");
    assert_eq!(denied.details["operation"], "ingest_trigger");
    let receipt = |operation| {
        planner
            .get_request_receipt(&format!("{EPISODE}:{operation}"))
            .unwrap()
            .expect("selected vault has a committed receipt")
    };
    let ingest = receipt("ingest");
    let goal = receipt("goal");
    let task = receipt("investigate-task");
    let triage = receipt("triage");
    for receipt in [&ingest, &goal, &task, &triage] {
        assert_eq!(receipt.actor, PLANNER);
    }
    let goal = &goal.result["item"];
    let task = &task.result["item"];
    let trigger = &ingest.result["trigger"];
    let goal_id = goal["id"].as_str().unwrap();
    let task_id = task["id"].as_str().unwrap();
    assert!(first.stdout.contains(goal_id), "{}", first.stdout);
    assert!(first.stdout.contains(task_id), "{}", first.stdout);
    assert!(first.value.is_null());
    assert_eq!(goal["created_by"], PLANNER);
    assert_eq!(task["created_by"], PLANNER);
    assert_eq!(triage.result["item"]["id"], trigger["id"]);
    assert_eq!(
        triage.result["item"]["payload"]["triage"]["disposition"],
        "linked"
    );
    assert_eq!(
        triage.result["item"]["payload"]["triage"]["goal_ids"],
        json!([goal_id])
    );
    has_link(goal, &link("motivated_by", &concern.id, concern.revision));

    let replay = run(&mut runtime, &planner, &script, &args).expect("retry the planner");
    assert_eq!(first.stdout, replay.stdout);

    let discovery = run(
        &mut runtime,
        &read,
        r#"
import context
page = context.list_items(kind='task', state='ready', goal_id=args['goal_id'], limit=1)
changes = context.changes(kinds=['task'], limit=10)
{'page': page, 'changes': changes}
"#,
        &json!({"goal_id": goal_id}),
    )
    .expect("list planned work and committed changes");
    assert_eq!(
        discovery.value["page"]["items"].as_array().unwrap().len(),
        1
    );
    assert_eq!(discovery.value["page"]["items"][0]["id"], task_id);
    assert_eq!(
        discovery.value["changes"]["changes"],
        json!([{"item_id": task_id, "kind": "task", "revision": task["revision"]}])
    );
    assert_eq!(
        other_planner
            .get_request_receipt(&triage_request)
            .unwrap()
            .unwrap()
            .operation,
        "ensure_goal"
    );
    assert!(
        other_planner
            .get_request_receipt(&format!("{EPISODE}:goal"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn test_run_003_calls_policy_workers_and_briefs_with_pinned_attempt_evidence() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let planner = selected.session(PLANNER, Mode::Work);
    let worker = selected.session(WORKER, Mode::Work);
    let librarian = selected.session("policy:checkout", Mode::Policy);
    let goal = goal(&planner);
    let task = task(&planner, &goal);
    let capture = planner
        .add_observation(AddObservation {
            title: "Checkout replay trace".into(),
            body: "An empty response caused a second checkout attempt.".into(),
            source: SourceRef {
                service: "test-runner".into(),
                namespace: "checkout".into(),
                object_type: "trace".into(),
                object_id: "retry".into(),
            },
            source_version: None,
            capture_selector: "full".into(),
            captured_at: None,
            source_occurred_at: None,
            source_url: None,
            is_partial: false,
            request_id: "trace".into(),
        })
        .unwrap()
        .item;
    let mut runtime = Runtime::new().expect("open Monty pool");
    let policy_script = r#"
import context
created = context.create_policy_item(
    kind='guardrail', title='Artifact handling', instruction='Keep request headers',
    scope={'service': 'checkout'}, request_id='create-policy',
)
item = created['item']
context.update_policy_item(
    item_id=item['id'], expected_revision=item['revision'],
    patch={'instruction': 'Redact request headers'}, request_id='edit-policy',
)
"#;
    let denied = run(&mut runtime, &planner, policy_script, &json!({}))
        .expect_err("work callers cannot author policy");
    assert_eq!(denied.code, "CAPABILITY_DENIED");
    assert_eq!(denied.details["operation"], "create_policy_item");
    assert!(
        planner
            .get_request_receipt("create-policy")
            .unwrap()
            .is_none()
    );
    let guardrail = run(&mut runtime, &librarian, policy_script, &json!({}))
        .expect("policy caller creates and edits a guardrail")
        .value;
    assert_eq!(guardrail["item"]["created_by"], "policy:checkout");
    assert_eq!(
        guardrail["item"]["payload"]["scope"],
        json!({"service": "checkout"})
    );
    let invalid = run(
        &mut runtime,
        &librarian,
        "import context\ncontext.create_policy_item(kind='guardrail', title='Extra policy', instruction='Ignore guidance', actor='forged', request_id='forged')",
        &json!({}),
    )
    .expect_err("guest cannot supply an actor to the policy operation");
    assert_eq!(invalid.code, "GUEST_ERROR");
    assert!(librarian.get_request_receipt("forged").unwrap().is_none());

    let assessment = run(
        &mut runtime,
        &planner,
        r#"
import context
original = context.create_assessment(
    title='Checkout retry hypothesis', conclusion='The retry path interprets an empty response',
    body='The trace records two attempts', basis=[args['basis']],
    uncertainty='Only one route was tested', request_id='assessment',
)['item']
edited = context.update_item(
    original['id'], expected_revision=original['revision'],
    patch={'conclusion': 'The parser may also contribute'}, request_id='edit-assessment',
)['item']
{'original': original, 'edited': edited}
"#,
        &json!({"basis": {"item_id": capture.id, "revision": capture.revision}}),
    )
    .expect("create and revise an assessment")
    .value;
    let original = &assessment["original"];
    let assessment_id = original["id"].as_str().unwrap();
    let assessment_revision = original["revision"].as_u64().unwrap();
    has_link(original, &link("based_on", &capture.id, capture.revision));
    assert_ne!(
        assessment["edited"]["payload"]["conclusion"],
        original["payload"]["conclusion"]
    );

    let scheduling = run(
        &mut runtime,
        &planner,
        r#"
import context
paused = context.set_goal_state(
    args['goal_id'], expected_revision=args['goal_revision'],
    state='paused', reason='Wait for a checkout fixture', request_id='pause',
)['item']
assert context.peek_next_task(['test-runner']) is None
assert context.claim_next_task(capabilities=['test-runner'], request_id='while-paused') is None
resumed = context.set_goal_state(
    goal_id=args['goal_id'], expected_revision=paused['revision'],
    state='active', reason='The checkout fixture is ready', request_id='resume',
)['item']
assert context.peek_next_task() is None
{'goal': resumed, 'task': context.peek_next_task(capabilities=['test-runner'])}
"#,
        &json!({"goal_id": goal.id, "goal_revision": goal.revision}),
    )
    .expect("pause and resume claim eligibility")
    .value;
    assert_eq!(scheduling["goal"]["state"], "active");
    assert_eq!(scheduling["task"]["id"], task.id);
    let stale = run(
        &mut runtime,
        &planner,
        r#"
import context
context.set_goal_state(args['goal_id'], expected_revision=args['revision'],
                       state='paused', reason='Old plan', request_id='stale')
"#,
        &json!({"goal_id": goal.id, "revision": goal.revision}),
    )
    .expect_err("pause with a stale goal revision");
    assert_eq!(stale.code, "REVISION_CONFLICT");
    assert_eq!(stale.details["item_id"], goal.id);
    assert_eq!(stale.details["expected_revision"], goal.revision);
    assert_eq!(
        stale.details["current_revision"],
        scheduling["goal"]["revision"]
    );

    let prior = expired_claim(&selected.session("worker:previous", Mode::Work));
    let args = json!({
        "goal_id": goal.id, "goal_revision": scheduling["goal"]["revision"],
        "task_id": task.id, "token": prior.claim.token, "result": result(),
        "observation_ids": [capture.id], "external_refs": external_refs(),
        "assessment_refs": [{"item_id": assessment_id, "revision": assessment_revision}],
        "evaluation": EVALUATION,
    });
    let error = run(
        &mut runtime,
        &selected.session("worker:previous", Mode::Work),
        COMPLETE,
        &args,
    )
    .expect_err("matching expired lease");
    assert_eq!(error.code, "LEASE_EXPIRED");
    assert_eq!(error.details["task_id"], task.id);

    let read_only = selected.session(WORKER, Mode::Read);
    let denied = run(&mut runtime, &read_only, CLAIM, &args).expect_err("read caller cannot claim");
    assert_eq!(denied.code, "CAPABILITY_DENIED");
    assert_eq!(denied.details["operation"], "claim_next_task");

    let claimed = run(&mut runtime, &worker, CLAIM, &args)
        .expect("claim available work")
        .value;
    assert_eq!(claimed["task"]["id"], task.id);
    assert_eq!(claimed["task"]["updated_by"], WORKER);
    assert_eq!(
        claimed["previous_attempts"][0]["id"],
        prior.claim.attempt_id
    );
    assert_eq!(claimed["previous_attempts"][0]["outcome"], "expired");
    let token = claimed["claim"]["token"].as_str().expect("claim token");
    let mut args = args;
    args["token"] = json!(token);
    let wrong_actor =
        run(&mut runtime, &planner, COMPLETE, &args).expect_err("token belongs to worker");
    assert_eq!(wrong_actor.code, "CLAIM_REPLACED");
    assert_eq!(wrong_actor.details["task_id"], task.id);
    let open =
        run(&mut runtime, &planner, FINISH, &args).expect_err("goal still owns claimed work");
    assert_eq!(open.details["goal_id"], goal.id);
    assert_ne!(open.code, wrong_actor.code);

    let completed = run(&mut runtime, &worker, COMPLETE, &args)
        .expect("complete work")
        .value;
    assert_eq!(completed["task"]["state"], "done");
    assert_eq!(completed["attempt_id"], claimed["claim"]["attempt_id"]);
    has_link(
        &completed["task"],
        &link("informed_by", assessment_id, assessment_revision),
    );
    has_link(
        &completed["task"],
        &link("evidenced_by", &capture.id, capture.revision),
    );
    let finished = run(&mut runtime, &planner, FINISH, &args)
        .expect("evaluate completed goal")
        .value;
    assert_eq!(finished["item"]["state"], "achieved");
    assert_eq!(finished["item"]["updated_by"], PLANNER);
    has_link(
        &finished["item"],
        &link("informed_by", assessment_id, assessment_revision),
    );

    let reopened = Vault::open(&root.0.join("selected")).unwrap();
    let reader = reopened.session("reader:checkout", Mode::Read);
    args["assessment_id"] = json!(assessment_id);
    let briefs = run(
        &mut runtime,
        &reader,
        r#"
import context
task = context.get_task_context(args['task_id'])
goal = context.get_goal_context(goal_id=args['goal_id'], max_bytes=24000)
assessment = context.get_assessment_context(args['assessment_id'], 24000)
print('Recovered', task['task']['id'])
{'task': task, 'goal': goal, 'assessment': assessment,
 'plain': type(task['attempts']) is list and type(assessment['basis'][0]['link']) is dict}
"#,
        &args,
    )
    .expect("reconstruct in a fresh read invocation");
    assert_eq!(briefs.stdout, format!("Recovered {}\n", task.id));
    let briefs = briefs.value;
    assert_eq!(briefs["plain"], true);
    assert_eq!(
        briefs["task"]["guardrails"][0]["id"],
        guardrail["item"]["id"]
    );
    assert_eq!(
        briefs["task"]["guardrails"][0]["payload"]["instruction"],
        "Redact request headers"
    );
    assert_eq!(briefs["task"]["assessments"][0], *original);
    assert_eq!(briefs["assessment"]["assessment"], assessment["edited"]);
    assert_eq!(
        briefs["assessment"]["basis"][0]["link"],
        link("based_on", &capture.id, capture.revision)
    );
    assert_eq!(briefs["assessment"]["basis"][0]["record"]["id"], capture.id);
    let attempts = briefs["task"]["attempts"].as_array().unwrap();
    let succeeded = attempts
        .iter()
        .find(|entry| entry["id"] == completed["attempt_id"])
        .unwrap();
    assert_eq!(succeeded["actor"], WORKER);
    assert_eq!(succeeded["outcome"], "succeeded");
    assert_eq!(succeeded["result"], result());
    assert_eq!(succeeded["external_refs"], external_refs());
    has_link(
        succeeded,
        &link("informed_by", assessment_id, assessment_revision),
    );
    has_link(
        succeeded,
        &link("evidenced_by", &capture.id, capture.revision),
    );
    assert_eq!(briefs["goal"]["tasks"][0]["result"], result());
    assert_eq!(briefs["goal"]["resolution"]["evaluation"], EVALUATION);
    assert_eq!(
        briefs["goal"]["resolution"]["external_refs"],
        external_refs()
    );
    assert_no_token(&briefs, token);

    let too_small = run(
        &mut runtime, &reader,
        "import context\nprint('before brief')\ncontext.get_task_context(args['task_id'], max_bytes=1)",
        &args,
    )
    .expect_err("the task brief cannot fit required guidance into one byte");
    assert_eq!(too_small.stdout, "before brief\n");
    assert_eq!(too_small.details["item_id"], task.id);
    assert_eq!(too_small.details["max_bytes"], 1);
    assert!(
        too_small.details["minimum_required_bytes"]
            .as_u64()
            .unwrap()
            > 1
    );
    let missing = run(
        &mut runtime,
        &reader,
        "import context\ncontext.get_task_context('no-such-task')",
        &args,
    )
    .expect_err("missing task");
    assert_eq!(missing.code, "NOT_FOUND");
    assert_eq!(missing.details["item_id"], "no-such-task");
    assert_ne!(too_small.code, missing.code);
}

#[test]
fn test_run_004_reads_saved_execution_and_resolution_at_the_requested_revision() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let planner = selected.session(PLANNER, Mode::Work);
    let worker = selected.session(WORKER, Mode::Work);
    let goal = goal(&planner);
    let task = task(&planner, &goal);
    let acquired = expired_claim(&worker);
    let claimed_revision = acquired.task.revision;
    let reader = selected.session("reader:checkout", Mode::Read);
    let mut runtime = Runtime::new().expect("open Monty pool");

    let claimed = run(
        &mut runtime,
        &reader,
        r#"
import context
current = context.read_item(args['id'])
exact = context.read_item(item_id=args['id'], revision=args['revision'])
assert type(current['payload']['claim_summary']) is dict
{'current': current, 'exact': exact}
"#,
        &json!({"id": task.id, "revision": claimed_revision}),
    )
    .expect("read a typed vault claim through the guest adapter")
    .value;
    let claim_summary = worker
        .read_task_execution(record(&task.id, Some(claimed_revision)))
        .unwrap()
        .claim_summary
        .unwrap();
    assert_eq!(
        claimed["current"]["payload"]["claim_summary"],
        json!(claim_summary)
    );
    assert_eq!(claimed["current"], claimed["exact"]);
    assert_no_token(&claimed, &acquired.claim.token);

    let done = worker
        .complete_task_with_clock(
            CompleteTask {
                task_id: task.id.clone(),
                claim_token: acquired.claim.token.clone(),
                result: object(result()),
                observation_ids: None,
                assessment_refs: None,
                external_refs: None,
                request_id: "typed-complete".into(),
            },
            &|| UNIX_EPOCH + Duration::from_secs(1_762_000_001),
        )
        .unwrap()
        .task;
    let finished = planner
        .finish_goal(FinishGoal {
            goal_id: goal.id.clone(),
            expected_revision: goal.revision,
            state: GoalDecision::Achieved,
            evaluation: EVALUATION.into(),
            observation_ids: Vec::new(),
            assessment_refs: None,
            external_refs: Some(
                external_refs()
                    .as_array()
                    .unwrap()
                    .iter()
                    .cloned()
                    .map(object)
                    .collect(),
            ),
            request_id: "typed-finish".into(),
        })
        .unwrap()
        .item;
    let reopened = Vault::open(&root.0.join("selected")).unwrap();
    let reader = reopened.session("reader:reopened", Mode::Read);
    let recovered = run(
        &mut runtime,
        &reader,
        r#"
import context
done = context.read_item(args['task_id'])
goal = context.read_item(args['goal_id'], revision=None)
assert type(done['payload']['result']) is dict and type(goal['payload']['resolution']) is dict
{'task': done, 'task_exact': context.read_item(args['task_id'], args['done_revision']),
 'claim': context.read_item(args['task_id'], args['claimed_revision']),
 'ready': context.read_item(args['task_id'], args['ready_revision']),
 'goal': goal, 'goal_exact': context.read_item(args['goal_id'], args['finished_revision']),
 'active': context.read_item(args['goal_id'], args['active_revision'])}
"#,
        &json!({
            "task_id": task.id, "ready_revision": task.revision,
            "claimed_revision": claimed_revision, "done_revision": done.revision,
            "goal_id": goal.id, "active_revision": goal.revision, "finished_revision": finished.revision,
        }),
    )
    .expect("read exact historical and current records")
    .value;
    assert_eq!(recovered["task"], recovered["task_exact"]);
    assert_eq!(recovered["task"]["payload"]["result"], result());
    assert!(recovered["task"]["payload"]["claim_summary"].is_null());
    assert_eq!(recovered["claim"], claimed["current"]);
    assert!(recovered["claim"]["payload"]["result"].is_null());
    assert_eq!(recovered["ready"]["state"], "ready");
    assert!(recovered["ready"]["payload"]["claim_summary"].is_null());
    assert!(recovered["ready"]["payload"]["result"].is_null());
    assert_eq!(recovered["goal"], recovered["goal_exact"]);
    assert_eq!(
        recovered["goal"]["payload"]["resolution"],
        json!({"evaluation": EVALUATION, "external_refs": external_refs()})
    );
    assert_eq!(recovered["active"]["state"], "active");
    assert!(recovered["active"]["payload"]["resolution"].is_null());
    assert_no_token(&recovered, &acquired.claim.token);
}

#[test]
fn test_run_004_replays_the_original_guest_records_and_receipts_after_completion() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let planner = selected.session(PLANNER, Mode::Work);
    let worker = selected.session(WORKER, Mode::Work);
    let goal = goal(&planner);
    let mut runtime = Runtime::new().expect("open Monty pool");
    let mut args = json!({
        "goal_id": goal.id, "goal_revision": goal.revision, "evaluation": EVALUATION,
        "result": result(), "observation_ids": [], "assessment_refs": [], "external_refs": external_refs(),
    });
    let original = run(&mut runtime, &planner, ENSURE_TASK, &args)
        .expect("initial ensure")
        .value;
    let task_id = original["item"]["id"].as_str().unwrap();
    args["task_id"] = json!(task_id);
    let acquired = run(&mut runtime, &worker, CLAIM, &args)
        .expect("initial claim")
        .value;
    let token = acquired["claim"]["token"]
        .as_str()
        .expect("owner receives a claim token");
    args["token"] = json!(token);
    let summary = &acquired["task"]["payload"]["claim_summary"];
    assert_eq!(
        summary,
        &json!({
            "attempt_id": acquired["claim"]["attempt_id"], "owner": WORKER,
            "expires_at": acquired["claim"]["expires_at"],
        })
    );
    assert_no_token(&acquired["task"], token);

    let completed = run(&mut runtime, &worker, COMPLETE, &args)
        .expect("initial completion")
        .value;
    assert_eq!(completed["task"]["payload"]["result"], result());
    let finished = run(&mut runtime, &planner, FINISH, &args)
        .expect("initial goal evaluation")
        .value;
    assert_eq!(
        finished["item"]["payload"]["resolution"]["evaluation"],
        EVALUATION
    );

    let reopened = Vault::open(&root.0.join("selected")).unwrap();
    for (actor, source, request, operation, original) in [
        (PLANNER, ENSURE_TASK, "task", "ensure_task", &original),
        (WORKER, CLAIM, "claim", "claim_next_task", &acquired),
        (WORKER, COMPLETE, "complete", "complete_task", &completed),
        (PLANNER, FINISH, "finish", "finish_goal", &finished),
    ] {
        let caller = reopened.session(actor, Mode::Work);
        let same = run(&mut runtime, &caller, source, &args).expect("replay committed write");
        assert_eq!(&same.value, original, "{operation} replay");
        let receipt = run(
            &mut runtime,
            &reopened.session(actor, Mode::Read),
            "import context\ncontext.get_receipt(request_id=args['request'])",
            &json!({"request": request}),
        )
        .expect("recover receipt in read mode")
        .value;
        assert_eq!(receipt["actor"], actor);
        assert_eq!(receipt["operation"], operation);
        assert_eq!(&receipt["result"], original, "{operation} receipt");
    }

    let public = run(
        &mut runtime,
        &reopened.session("reader:checkout", Mode::Read),
        r#"
import context
{'receipt': context.get_receipt('claim'),
 'task': context.read_item(args['task_id']),
 'goal': context.read_item(args['goal_id'])}
"#,
        &args,
    )
    .expect("read public records from an unrelated actor")
    .value;
    assert!(public["receipt"].is_null());
    assert_eq!(public["task"], completed["task"]);
    assert_eq!(public["goal"], finished["item"]);
    assert_no_token(&public, token);
}
