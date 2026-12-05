use std::env;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{Map, Value, json};
use vault::{
    AddObservation, Assessment, AttemptOutcome, BasisRef, Change, Changes, ClaimNextTask,
    ClaimResult, CompleteTask, CreateAssessment, EditResult, EnsureGoal, EnsureTask, FinishGoal,
    Goal, GoalDecision, GoalState, IngestTrigger, Mode, Observation, PeekNextTask, ReadItem,
    Record, RecordKind, RecordLink, RecordTriage, SourceRef, TaskState, TriageDisposition, Trigger,
    TriggerState, UpdateItem, Vault, VaultError, VaultSession,
};

mod support;
use support::TestDirectory;

const PLANNER: &str = "process:planner";
const WORKER: &str = "process:worker";
const OTHER: &str = "process:other-worker";
const EVALUATION: &str =
    "The original trace identifies the timeout, and the regression run verifies the fix.";

fn object(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn source() -> SourceRef {
    SourceRef {
        service: "sentry".into(),
        namespace: "example/payments".into(),
        object_type: "issue".into(),
        object_id: "CHECKOUT-42".into(),
    }
}

fn goal(key: &str) -> EnsureGoal {
    EnsureGoal {
        dedupe_key: key.into(),
        title: "Investigate the checkout timeout".into(),
        outcome: "A supported diagnosis and a verified fix.".into(),
        acceptance_criteria: vec![
            "Cite evidence of the timeout.".into(),
            "Verify the fix with a regression run.".into(),
        ],
        rationale: "Prevent recurring checkout failures.".into(),
        trigger_ids: None,
        concern_ids: None,
        observation_ids: None,
        assessment_refs: None,
        request_id: format!("goal-{key}"),
    }
}

fn task(goal_id: &str, key: &str, priority: i64) -> EnsureTask {
    EnsureTask {
        goal_id: goal_id.into(),
        dedupe_key: key.into(),
        title: format!("Investigate checkout: {key}"),
        action: "Inspect the checkout trace and reproduce the failure.".into(),
        expected_result: "A diagnosis supported by a regression run.".into(),
        depends_on: None,
        required_capabilities: None,
        priority,
        not_before: None,
        request_id: format!("task-{key}"),
    }
}

fn claim(request_id: &str) -> ClaimNextTask {
    ClaimNextTask {
        capabilities: None,
        lease_seconds: 600,
        request_id: request_id.into(),
    }
}

fn complete(task_id: &str, token: &str, request_id: &str) -> CompleteTask {
    CompleteTask {
        task_id: task_id.into(),
        claim_token: token.into(),
        result: object(json!({
            "summary": "The checkout timeout no longer reproduces.",
            "verification": {"failed": 0, "cases": ["empty gateway response", "delayed reply"]}
        })),
        observation_ids: None,
        assessment_refs: None,
        external_refs: None,
        request_id: request_id.into(),
    }
}

fn finish(goal: &Goal, request_id: &str, state: GoalDecision) -> FinishGoal {
    FinishGoal {
        goal_id: goal.id.clone(),
        expected_revision: goal.revision,
        state,
        evaluation: EVALUATION.into(),
        observation_ids: Vec::new(),
        assessment_refs: None,
        external_refs: None,
        request_id: request_id.into(),
    }
}

fn capture(session: &VaultSession<'_>, version: &str) -> Observation {
    session
        .add_observation(AddObservation {
            source: source(),
            source_version: Some(version.into()),
            title: "Checkout regression run".into(),
            body: "The test passed on an empty response and a delayed reply.".into(),
            capture_selector: "stdout".into(),
            captured_at: None,
            source_occurred_at: None,
            source_url: None,
            is_partial: false,
            request_id: version.into(),
        })
        .unwrap()
        .item
}

fn basis(id: &str, revision: u64) -> BasisRef {
    BasisRef {
        item_id: id.into(),
        revision,
    }
}

fn link(relation: &str, id: &str, revision: u64) -> RecordLink {
    RecordLink {
        relation: relation.into(),
        target_id: id.into(),
        target_revision: revision,
    }
}

fn revision(item_id: &str, revision: u64) -> ReadItem {
    ReadItem {
        item_id: item_id.into(),
        revision: Some(revision),
    }
}

fn read(session: &VaultSession<'_>, item_id: &str, revision: Option<u64>) -> Record {
    session
        .read_record(ReadItem {
            item_id: item_id.into(),
            revision,
        })
        .expect("read a local record")
}

fn revise_assessment(session: &VaultSession<'_>, original: &Assessment) -> Assessment {
    let updated = session
        .update_item(UpdateItem {
            item_id: original.id.clone(),
            expected_revision: original.revision,
            patch: object(json!({"conclusion": "New traces also implicate the response parser."})),
            request_id: format!("revise-assessment-{}", original.revision),
        })
        .unwrap();
    let Record::Assessment(assessment) = updated.item else {
        panic!("expected a revised Assessment");
    };
    assessment
}

struct Investigation {
    goal: Goal,
    trigger: Trigger,
    observation: Observation,
    assessment: Assessment,
}

fn investigation(planner: &VaultSession<'_>) -> Investigation {
    let incoming = planner
        .ingest_trigger(IngestTrigger {
            source: source(),
            episode_key: "checkout-timeout".into(),
            title: "Checkout timeout".into(),
            body: "The gateway logged an empty response before checkout timed out.".into(),
            source_version: Some("original-trace".into()),
            capture_selector: "full".into(),
            captured_at: None,
            source_occurred_at: None,
            source_url: None,
            is_partial: false,
            request_id: "ingest".into(),
        })
        .unwrap();
    let observation = incoming.observation;
    let assessment = planner
        .create_assessment(CreateAssessment {
            title: "Retry hypothesis".into(),
            conclusion: "The retry loop mishandles empty gateway responses.".into(),
            body: "An empty response preceded every retry in the captured trace.".into(),
            basis: vec![basis(&observation.id, observation.revision)],
            scope: "Checkout retries".into(),
            uncertainty: "A downstream timeout is also possible.".into(),
            basis_note: String::new(),
            tags: None,
            request_id: "assess".into(),
        })
        .unwrap()
        .item;
    let goal = planner
        .ensure_goal(EnsureGoal {
            trigger_ids: Some(vec![incoming.trigger.id.clone()]),
            observation_ids: Some(vec![observation.id.clone()]),
            assessment_refs: Some(vec![basis(&assessment.id, assessment.revision)]),
            ..goal("checkout")
        })
        .unwrap()
        .item;
    let trigger = planner
        .record_triage(RecordTriage {
            trigger_id: incoming.trigger.id,
            expected_revision: incoming.trigger.revision,
            disposition: TriageDisposition::Linked,
            reviewed_observation_ids: vec![observation.id.clone()],
            rationale: "Investigate the timeout under the checkout goal.".into(),
            goal_ids: Some(vec![goal.id.clone()]),
            review_after: None,
            request_id: "triage".into(),
        })
        .unwrap()
        .item;
    assert_eq!(trigger.state, TriggerState::Open);
    assert_eq!(
        trigger.payload.triage.as_ref().unwrap().disposition,
        TriageDisposition::Linked
    );
    Investigation {
        goal,
        trigger,
        observation,
        assessment,
    }
}

fn assert_receipt(
    session: &VaultSession<'_>,
    actor: &str,
    request_id: &str,
    operation: &str,
    original: &impl Serialize,
) {
    let receipt = session.get_request_receipt(request_id).unwrap().unwrap();
    assert_eq!(receipt.actor, actor);
    assert_eq!(receipt.request_id, request_id);
    assert_eq!(receipt.operation, operation);
    assert_eq!(receipt.result, serde_json::to_value(original).unwrap());
}

fn assert_only_change(session: &VaultSession<'_>, after: String, expected: Change) {
    let page = session
        .changes(Changes {
            after: Some(after),
            ..Changes::default()
        })
        .unwrap();
    assert_eq!(page.changes, [expected]);
    assert!(!page.has_more);
}

#[test]
fn test_vlt_012_peek_and_claim_respect_eligibility_and_rank() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.create_subdirectory("selected")).unwrap();
    let other_vault = Vault::initialize(&root.create_subdirectory("competing")).unwrap();
    let planner = vault.session(PLANNER, Mode::Work);
    let read_only = vault.session(WORKER, Mode::Read);
    let worker = vault.session(WORKER, Mode::Work);
    let goal_id = planner.ensure_goal(goal("checkout")).unwrap().item.id;
    let outsider = other_vault.session(PLANNER, Mode::Work);
    let foreign_goal = outsider.ensure_goal(goal("checkout")).unwrap().item.id;
    outsider
        .ensure_task(task(&foreign_goal, "foreign", i64::MAX))
        .unwrap();

    let caps = Some(vec!["logs".into(), "repo".into()]);
    let predecessor = planner
        .ensure_task(EnsureTask {
            required_capabilities: caps.clone(),
            ..task(&goal_id, "predecessor", -1)
        })
        .unwrap()
        .item;
    let dependent = planner
        .ensure_task(EnsureTask {
            depends_on: Some(vec![predecessor.id.clone()]),
            ..task(&goal_id, "dependent", 100)
        })
        .unwrap()
        .item;
    planner
        .ensure_task(EnsureTask {
            not_before: Some("9999-12-31T23:59:59Z".into()),
            ..task(&goal_id, "future", 90)
        })
        .unwrap();
    planner
        .ensure_task(EnsureTask {
            required_capabilities: Some(vec!["logs".into(), "deployment".into()]),
            ..task(&goal_id, "missing-capability", 80)
        })
        .unwrap();

    let earlier = planner
        .ensure_task(EnsureTask {
            not_before: Some("2000-01-01T00:00:00+00:00".into()),
            required_capabilities: caps.clone(),
            ..task(&goal_id, "earlier-tie", 10)
        })
        .unwrap()
        .item;
    let later = planner
        .ensure_task(EnsureTask {
            not_before: Some("2000-01-01T00:00:00.250Z".into()),
            required_capabilities: caps,
            ..task(&goal_id, "later-tie", 10)
        })
        .unwrap()
        .item;

    let capabilities = Some(vec!["repo".into(), "logs".into(), "extra".into()]);
    let preview = PeekNextTask {
        capabilities: capabilities.clone(),
    };
    let before = read_only.changes(Changes::default()).unwrap();
    for _ in 0..2 {
        assert_eq!(
            read_only.peek_next_task(preview.clone()).unwrap(),
            Some(earlier.clone())
        );
    }
    assert_eq!(read_only.changes(Changes::default()).unwrap(), before);
    assert_eq!(
        read(&read_only, &earlier.id, None),
        Record::Task(earlier.clone())
    );
    assert!(
        read_only
            .list_task_attempts(&earlier.id)
            .unwrap()
            .is_empty()
    );

    let partial = Some(vec!["logs".into()]);
    assert!(
        read_only
            .peek_next_task(PeekNextTask {
                capabilities: partial.clone()
            })
            .unwrap()
            .is_none()
    );
    assert!(
        worker
            .claim_next_task(ClaimNextTask {
                capabilities: partial,
                ..claim("insufficient-capabilities")
            })
            .unwrap()
            .is_none()
    );

    for (request, expected) in [
        ("earlier", &earlier),
        ("later", &later),
        ("prerequisite", &predecessor),
    ] {
        let acquired = worker
            .claim_next_task(ClaimNextTask {
                capabilities: capabilities.clone(),
                ..claim(request)
            })
            .unwrap()
            .expect("claim an eligible task");
        assert_eq!(acquired.task.id, expected.id);
        assert_eq!(acquired.task.state, TaskState::Claimed);
        if expected.id == predecessor.id {
            assert!(read_only.peek_next_task(preview.clone()).unwrap().is_none());
            worker
                .complete_task(complete(
                    &predecessor.id,
                    &acquired.claim.token,
                    "prerequisite-done",
                ))
                .unwrap();
        }
    }
    assert_eq!(
        read_only.peek_next_task(preview).unwrap(),
        Some(dependent.clone())
    );
    assert_eq!(
        worker
            .claim_next_task(claim("claim-dependent"))
            .unwrap()
            .unwrap()
            .task
            .id,
        dependent.id,
    );
}

#[test]
fn test_vlt_012_independent_claimants_commit_one_attempt_and_replay() {
    let root = TestDirectory::new();
    let first = Vault::initialize(&root.0).unwrap();
    let second = Vault::open(&root.0).unwrap();
    let planner = first.session(PLANNER, Mode::Work);
    let goal = planner.ensure_goal(goal("checkout")).unwrap().item;
    let definition = task(&goal.id, "investigate", 0);
    let ready = planner.ensure_task(definition.clone()).unwrap().item;
    let read_only = second.session(WORKER, Mode::Read);
    let initial = read_only.changes(Changes::default()).unwrap();
    let args = claim("shared-claim-key");
    assert!(matches!(
        read_only.claim_next_task(args.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "claim_next_task"
        })
    ));

    let start = Barrier::new(2);
    let (left, right) = thread::scope(|scope| {
        let left = scope.spawn(|| {
            start.wait();
            first
                .session(WORKER, Mode::Work)
                .claim_next_task(args.clone())
        });
        start.wait();
        let right = second
            .session(OTHER, Mode::Work)
            .claim_next_task(args.clone());
        (left.join().unwrap().unwrap(), right.unwrap())
    });
    let (actor, loser, acquired) = match (left, right) {
        (Some(acquired), None) => (WORKER, OTHER, acquired),
        (None, Some(acquired)) => (OTHER, WORKER, acquired),
        results => panic!("expected one live claim, got {results:?}"),
    };
    let ClaimResult {
        task: claimed,
        claim: lease,
        previous_attempts,
    } = &acquired;
    assert_eq!(claimed.id, ready.id);
    assert_eq!(claimed.state, TaskState::Claimed);
    assert_eq!(claimed.revision, ready.revision + 1);
    assert_eq!(claimed.updated_by, actor);
    assert!(previous_attempts.is_empty());
    assert!(!lease.attempt_id.is_empty() && !lease.token.is_empty());
    assert_eq!(lease.attempt, 1);
    let execution = second
        .session(actor, Mode::Read)
        .read_task_execution(revision(&claimed.id, claimed.revision))
        .unwrap();
    let summary = execution.claim_summary.as_ref().unwrap();
    assert_eq!(summary.attempt_id, lease.attempt_id);
    assert_eq!(summary.owner, actor);
    assert_eq!(summary.expires_at, lease.expires_at);

    let reopened = Vault::open(&root.0).unwrap();
    let reader = reopened.session(actor, Mode::Read);
    assert_eq!(
        read(&reader, &ready.id, Some(ready.revision)),
        Record::Task(ready.clone())
    );
    assert_eq!(
        read(&reader, &ready.id, None),
        Record::Task(claimed.clone())
    );
    let attempts = reader.list_task_attempts(&ready.id).unwrap();
    let [attempt] = attempts.as_slice() else {
        panic!("expected exactly one committed attempt, got {attempts:?}");
    };
    assert_eq!(attempt.id, lease.attempt_id);
    assert_eq!(attempt.task_id, ready.id);
    assert_eq!(attempt.attempt, lease.attempt);
    assert_eq!(attempt.actor, actor);
    assert_eq!(attempt.expires_at, lease.expires_at);
    assert!(attempt.finished_at.is_none() && attempt.outcome.is_none());
    for serialized in [
        serde_json::to_string(claimed).unwrap(),
        serde_json::to_string(attempt).unwrap(),
    ] {
        assert!(
            !serialized.contains(&lease.token),
            "public reads disclose a claim token"
        );
    }
    assert_only_change(
        &reader,
        initial.next_cursor,
        Change {
            item_id: ready.id,
            kind: RecordKind::Task,
            revision: claimed.revision,
        },
    );
    assert_receipt(
        &reader,
        actor,
        &args.request_id,
        "claim_next_task",
        &acquired,
    );
    let losing_session = reopened.session(loser, Mode::Work);
    assert_receipt(
        &losing_session,
        loser,
        &args.request_id,
        "claim_next_task",
        &Option::<ClaimResult>::None,
    );
    let winner = reopened.session(actor, Mode::Work);
    assert_eq!(
        winner.claim_next_task(args.clone()).unwrap().as_ref(),
        Some(&acquired)
    );
    assert!(matches!(
        winner.claim_next_task(ClaimNextTask { lease_seconds: 60, ..args.clone() }),
        Err(VaultError::IdempotencyConflict { request_id }) if request_id == args.request_id
    ));
    assert!(matches!(
        reader.claim_next_task(args.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "claim_next_task"
        })
    ));
    let ensured = planner
        .ensure_task(EnsureTask {
            request_id: "ensure-while-claimed".into(),
            ..definition
        })
        .unwrap();
    assert!(!ensured.created && ensured.definition_matches);
    assert_eq!(ensured.item, *claimed);
    let followup = planner
        .ensure_task(task(&goal.id, "follow-up", 0))
        .unwrap()
        .item;
    assert!(losing_session.claim_next_task(args).unwrap().is_none());
    assert_eq!(
        losing_session
            .claim_next_task(claim("fresh-poll"))
            .unwrap()
            .unwrap()
            .task
            .id,
        followup.id
    );
}

#[test]
fn test_vlt_012_rejects_zero_and_overlong_leases_without_acquiring_work() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let worker = vault.session(WORKER, Mode::Work);
    let goal_id = worker.ensure_goal(goal("checkout")).unwrap().item.id;
    let ready = worker
        .ensure_task(task(&goal_id, "investigate", 0))
        .unwrap()
        .item;
    let before = worker.changes(Changes::default()).unwrap();
    for lease_seconds in [0, 3_601] {
        assert!(matches!(
            worker.claim_next_task(ClaimNextTask {
                lease_seconds,
                ..claim("retry")
            }),
            Err(VaultError::ValidationError {
                field: "lease_seconds"
            })
        ));
        assert!(worker.get_request_receipt("retry").unwrap().is_none());
        assert_eq!(read(&worker, &ready.id, None), Record::Task(ready.clone()));
        assert_eq!(worker.changes(Changes::default()).unwrap(), before);
    }
    assert!(
        worker
            .claim_next_task(ClaimNextTask {
                lease_seconds: 3_600,
                ..claim("retry")
            })
            .unwrap()
            .is_some()
    );
}

#[test]
fn test_vlt_013_unclaimed_task_cannot_be_completed() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let worker = vault.session(WORKER, Mode::Work);
    let goal_id = worker.ensure_goal(goal("checkout")).unwrap().item.id;
    let ready = worker
        .ensure_task(task(&goal_id, "investigate", 0))
        .unwrap()
        .item;
    let args = complete(&ready.id, "never-issued", "unclaimed");
    assert!(matches!(
        worker.complete_task(args),
        Err(VaultError::ClaimReplaced { task_id }) if task_id == ready.id
    ));
    assert_eq!(read(&worker, &ready.id, None), Record::Task(ready.clone()));
    assert!(worker.get_request_receipt("unclaimed").unwrap().is_none());
    assert!(worker.list_task_attempts(&ready.id).unwrap().is_empty());
}

#[test]
fn test_vlt_013_completion_commits_evidence_and_closes_only_the_claim() {
    let root = TestDirectory::new();
    let selected = root.create_subdirectory("selected");
    let vault = Vault::initialize(&selected).unwrap();
    let foreign = Vault::initialize(&root.create_subdirectory("foreign")).unwrap();
    let planner = vault.session(PLANNER, Mode::Work);
    let worker = vault.session(WORKER, Mode::Work);
    let Investigation {
        goal,
        trigger,
        observation,
        assessment,
    } = investigation(&planner);
    let revised = revise_assessment(&planner, &assessment);
    assert_ne!(revised.payload.conclusion, assessment.payload.conclusion);
    let foreign_evidence = capture(&foreign.session(WORKER, Mode::Work), "foreign-result");
    let evidence = capture(&worker, "result");
    let ready = planner
        .ensure_task(task(&goal.id, "investigate", 0))
        .unwrap()
        .item;
    let acquired = worker.claim_next_task(claim("start")).unwrap().unwrap();
    let before = worker.changes(Changes::default()).unwrap();
    let attempts_before = worker.list_task_attempts(&ready.id).unwrap();
    assert_eq!(attempts_before.len(), 1);

    let artifact = object(json!({
        "uri": "https://artifacts.example/checkout/regression-23",
        "checks": {"suite": "checkout", "passed": true}
    }));
    let args = CompleteTask {
        observation_ids: Some(vec![evidence.id.clone()]),
        assessment_refs: Some(vec![basis(&assessment.id, assessment.revision)]),
        external_refs: Some(vec![artifact.clone()]),
        ..complete(&ready.id, &acquired.claim.token, "finish-task")
    };
    let independent = Vault::open(&selected).unwrap();
    let other = independent.session(OTHER, Mode::Work);
    let read_only = independent.session(WORKER, Mode::Read);
    assert!(matches!(
        other.complete_task(args.clone()),
        Err(VaultError::ClaimReplaced { task_id }) if task_id == ready.id
    ));
    assert!(matches!(
        read_only.complete_task(args.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "complete_task"
        })
    ));
    assert!(matches!(
        worker.complete_task(CompleteTask { claim_token: format!("{}-wrong", args.claim_token), ..args.clone() }),
        Err(VaultError::ClaimReplaced { task_id }) if task_id == ready.id
    ));
    assert!(matches!(
        worker.complete_task(CompleteTask {
            observation_ids: Some(vec![evidence.id.clone(), assessment.id.clone()]),
            ..args.clone()
        }),
        Err(VaultError::ValidationError {
            field: "observation_ids"
        })
    ));
    assert!(matches!(
        worker.complete_task(CompleteTask { observation_ids: Some(vec![foreign_evidence.id.clone()]), ..args.clone() }),
        Err(VaultError::MissingItem { item_id }) if item_id == foreign_evidence.id
    ));
    let nonexistent = revised.revision + 1;
    assert!(matches!(
        worker.complete_task(CompleteTask { assessment_refs: Some(vec![basis(&assessment.id, nonexistent)]), ..args.clone() }),
        Err(VaultError::MissingRevision { item_id, revision }) if item_id == assessment.id && revision == nonexistent
    ));
    assert!(matches!(
        worker.complete_task(CompleteTask {
            assessment_refs: Some(vec![basis(&observation.id, observation.revision)]),
            ..args.clone()
        }),
        Err(VaultError::ValidationError {
            field: "assessment_refs"
        })
    ));

    assert_eq!(
        read(&read_only, &ready.id, None),
        Record::Task(acquired.task.clone())
    );
    assert_eq!(
        read_only.list_task_attempts(&ready.id).unwrap(),
        attempts_before
    );
    assert_eq!(read_only.changes(Changes::default()).unwrap(), before);
    for reader in [&read_only, &other] {
        assert!(
            reader
                .get_request_receipt(&args.request_id)
                .unwrap()
                .is_none()
        );
    }

    let completed = worker
        .complete_task(args.clone())
        .expect("complete with a live token");
    let done = &completed.task;
    assert_eq!(done.id, ready.id);
    assert_eq!(done.state, TaskState::Done);
    assert_eq!(done.revision, acquired.task.revision + 1);
    assert_eq!(done.updated_by, WORKER);
    let execution = read_only
        .read_task_execution(revision(&done.id, done.revision))
        .unwrap();
    assert_eq!(execution.result.as_ref(), Some(&args.result));
    assert!(execution.claim_summary.is_none());
    let previous = read_only
        .read_task_execution(revision(&done.id, acquired.task.revision))
        .unwrap();
    assert!(previous.result.is_none());
    assert_eq!(
        previous.claim_summary.unwrap().attempt_id,
        acquired.claim.attempt_id
    );
    assert_eq!(completed.attempt_id, acquired.claim.attempt_id);
    assert!(!completed.goal_paused && !completed.needs_goal_reassessment);
    let references = [
        link("evidenced_by", &evidence.id, evidence.revision),
        link("informed_by", &assessment.id, assessment.revision),
    ];
    assert!(
        references
            .iter()
            .all(|reference| done.links.contains(reference))
    );
    assert_eq!(
        read(&read_only, &ready.id, None),
        Record::Task(done.clone())
    );
    assert_eq!(
        read(&read_only, &ready.id, Some(acquired.task.revision)),
        Record::Task(acquired.task.clone())
    );
    assert_eq!(
        read(&read_only, &evidence.id, Some(evidence.revision)),
        Record::Observation(evidence)
    );
    assert_eq!(
        read(&read_only, &assessment.id, Some(assessment.revision)),
        Record::Assessment(assessment.clone())
    );
    let attempts = read_only.list_task_attempts(&ready.id).unwrap();
    let [attempt] = attempts.as_slice() else {
        panic!("expected one completed attempt");
    };
    assert_eq!(attempt.id, completed.attempt_id);
    assert_eq!(attempt.actor, WORKER);
    assert_eq!(attempt.outcome, Some(AttemptOutcome::Succeeded));
    assert!(attempt.finished_at.is_some());
    assert_eq!(attempt.result.as_ref(), Some(&args.result));
    assert_eq!(attempt.external_refs, [artifact]);
    assert!(
        references
            .iter()
            .all(|reference| attempt.links.contains(reference))
    );
    assert_eq!(read(&read_only, &goal.id, None), Record::Goal(goal));
    assert_eq!(
        read(&read_only, &trigger.id, None),
        Record::Trigger(trigger)
    );
    assert_only_change(
        &read_only,
        before.next_cursor,
        Change {
            item_id: ready.id.clone(),
            kind: RecordKind::Task,
            revision: done.revision,
        },
    );
    assert_receipt(
        &read_only,
        WORKER,
        &args.request_id,
        "complete_task",
        &completed,
    );
    assert!(matches!(
        read_only.complete_task(args.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "complete_task"
        })
    ));
    let reopened_worker = independent.session(WORKER, Mode::Work);
    let after = read_only.changes(Changes::default()).unwrap();
    assert_eq!(
        reopened_worker.complete_task(args.clone()).unwrap(),
        completed
    );
    assert!(matches!(
        reopened_worker.claim_next_task(claim(&args.request_id)),
        Err(VaultError::IdempotencyConflict { request_id }) if request_id == args.request_id
    ));
    assert!(matches!(
        reopened_worker.complete_task(CompleteTask { request_id: "second-completion".into(), ..args }),
        Err(VaultError::ClaimReplaced { task_id }) if task_id == ready.id
    ));
    assert_eq!(read_only.list_task_attempts(&ready.id).unwrap(), attempts);
    assert_eq!(read_only.changes(Changes::default()).unwrap(), after);
    assert!(matches!(
        foreign.session(WORKER, Mode::Read).list_task_attempts(&ready.id),
        Err(VaultError::MissingItem { item_id }) if item_id == ready.id
    ));
}

#[test]
fn test_vlt_012_paused_goal_excludes_its_ready_task_until_resumed() {
    use vault::{OpenGoalState, SetGoalState};

    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let planner = vault.session(PLANNER, Mode::Work);
    let worker = vault.session(WORKER, Mode::Work);
    let reader = vault.session(OTHER, Mode::Read);
    let goal = planner.ensure_goal(goal("checkout")).unwrap().item;
    let ready = planner
        .ensure_task(task(&goal.id, "trace", 10))
        .unwrap()
        .item;
    let pause = SetGoalState {
        goal_id: goal.id.clone(),
        expected_revision: goal.revision,
        state: OpenGoalState::Paused,
        reason: "Wait for the upstream trace.".into(),
        request_id: "pause-checkout".into(),
    };
    assert!(matches!(
        reader.set_goal_state(pause.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "set_goal_state"
        })
    ));
    let paused = planner.set_goal_state(pause.clone()).unwrap();
    assert_eq!(paused.item.state, GoalState::Paused);
    assert_eq!(
        planner.set_goal_state(pause.clone()).unwrap().item,
        paused.item
    );
    assert_eq!(read(&reader, &ready.id, None), Record::Task(ready.clone()));
    assert!(
        reader
            .peek_next_task(PeekNextTask::default())
            .unwrap()
            .is_none()
    );
    assert!(worker.claim_next_task(claim("paused")).unwrap().is_none());
    assert!(reader.list_task_attempts(&ready.id).unwrap().is_empty());

    let mut resume = SetGoalState {
        state: OpenGoalState::Active,
        reason: "Trace is available.".into(),
        request_id: "resume-checkout".into(),
        ..pause
    };
    assert!(matches!(planner.set_goal_state(resume.clone()),
        Err(VaultError::RevisionConflict { current_revision, .. }) if current_revision == paused.item.revision));
    resume.expected_revision = paused.item.revision;
    assert_eq!(
        planner.set_goal_state(resume).unwrap().item.state,
        GoalState::Active
    );
    assert_eq!(
        reader
            .peek_next_task(PeekNextTask::default())
            .unwrap()
            .unwrap()
            .id,
        ready.id
    );
    assert_eq!(
        worker
            .claim_next_task(claim("resumed"))
            .unwrap()
            .unwrap()
            .task
            .id,
        ready.id
    );
}

#[test]
fn test_vlt_013_expiry_and_replacement_do_not_let_an_old_worker_complete() {
    let root = TestDirectory::new();
    let seconds = Arc::new(AtomicU64::new(1_800_000_000));
    let clock = {
        let seconds = Arc::clone(&seconds);
        move || UNIX_EPOCH + Duration::from_secs(seconds.load(Ordering::SeqCst))
    };
    let vault = Vault::initialize(&root.0).unwrap();
    let worker = vault.session(WORKER, Mode::Work);
    let goal_id = worker.ensure_goal(goal("checkout")).unwrap().item.id;
    let task = worker
        .ensure_task(task(&goal_id, "investigate", 0))
        .unwrap()
        .item;
    let short = ClaimNextTask {
        lease_seconds: 1,
        ..claim("short-lease")
    };
    let original = worker
        .claim_next_task_with_clock(short.clone(), &clock)
        .unwrap()
        .unwrap();
    let history = worker.list_task_attempts(&task.id).unwrap();
    assert!(
        worker
            .peek_next_task_with_clock(PeekNextTask::default(), &clock)
            .unwrap()
            .is_none()
    );
    seconds.fetch_add(1, Ordering::SeqCst);

    let old_completion = complete(&task.id, &original.claim.token, "stale-completion");
    assert!(matches!(
        worker.complete_task_with_clock(old_completion.clone(), &clock),
        Err(VaultError::LeaseExpired { task_id }) if task_id == task.id
    ));
    assert_eq!(
        read(&worker, &task.id, None),
        Record::Task(original.task.clone())
    );
    assert_eq!(worker.list_task_attempts(&task.id).unwrap(), history);
    assert!(
        worker
            .get_request_receipt(&old_completion.request_id)
            .unwrap()
            .is_none()
    );

    let another_handle = Vault::open(&root.0).unwrap();
    let successor = another_handle.session(OTHER, Mode::Work);
    let replacement = successor
        .claim_next_task_with_clock(claim("replacement"), &clock)
        .unwrap()
        .unwrap();
    assert_eq!(replacement.task.id, task.id);
    assert_eq!(replacement.claim.attempt, original.claim.attempt + 1);
    assert_ne!(replacement.claim.attempt_id, original.claim.attempt_id);
    assert_ne!(replacement.claim.token, original.claim.token);
    let attempts = successor.list_task_attempts(&task.id).unwrap();
    let [expired, open] = attempts.as_slice() else {
        panic!("expected expired and live attempts");
    };
    assert_eq!(expired.id, original.claim.attempt_id);
    assert_eq!(expired.actor, WORKER);
    assert_eq!(expired.outcome, Some(AttemptOutcome::Expired));
    assert_eq!(replacement.previous_attempts, [expired.clone()]);
    assert_eq!(open.id, replacement.claim.attempt_id);
    assert_eq!(open.actor, OTHER);
    assert_eq!(open.outcome, None);
    assert!(matches!(
        worker.complete_task_with_clock(old_completion, &clock),
        Err(VaultError::ClaimReplaced { task_id }) if task_id == task.id
    ));
    assert_eq!(
        worker.claim_next_task_with_clock(short, &clock).unwrap(),
        Some(original)
    );
    assert_eq!(
        read(&successor, &task.id, None),
        Record::Task(replacement.task)
    );
    assert_eq!(successor.list_task_attempts(&task.id).unwrap(), attempts);
}

#[test]
fn test_vlt_014_abandonment_requires_revision_evaluation_and_local_evidence() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.create_subdirectory("selected")).unwrap();
    let foreign = Vault::initialize(&root.create_subdirectory("competing")).unwrap();
    let planner = vault.session(PLANNER, Mode::Policy);
    let other = foreign.session(PLANNER, Mode::Work);
    let Investigation {
        goal,
        trigger,
        observation,
        assessment,
    } = investigation(&planner);
    let outside = capture(&other, "another-vault");
    let original = finish(&goal, "finish-goal", GoalDecision::Abandoned);
    let mut guest_args = serde_json::to_value(&original).unwrap();
    guest_args["state"] = json!("active");
    assert!(serde_json::from_value::<FinishGoal>(guest_args.clone()).is_err());
    guest_args.as_object_mut().unwrap().remove("state");
    assert!(serde_json::from_value::<FinishGoal>(guest_args).is_err());
    let read_only = vault.session(PLANNER, Mode::Read);
    let revised = planner
        .update_item(UpdateItem {
            item_id: goal.id.clone(),
            expected_revision: goal.revision,
            patch: object(json!({"rationale": "The timeout blocks checkout verification."})),
            request_id: "refine-goal".into(),
        })
        .unwrap();
    let Record::Goal(revised) = revised.item else {
        panic!("expected a revised Goal")
    };
    let args = FinishGoal {
        expected_revision: revised.revision,
        ..original.clone()
    };
    let before = planner.changes(Changes::default()).unwrap();

    assert!(matches!(
        read_only.finish_goal(args.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "finish_goal"
        })
    ));
    assert!(matches!(
        planner.finish_goal(original),
        Err(VaultError::RevisionConflict { item_id, expected_revision, current_revision })
            if item_id == goal.id && expected_revision == goal.revision && current_revision == revised.revision
    ));
    assert!(matches!(
        planner.finish_goal(FinishGoal {
            evaluation: " \n\t".into(),
            ..args.clone()
        }),
        Err(VaultError::ValidationError {
            field: "evaluation"
        })
    ));
    assert!(matches!(
        planner.finish_goal(FinishGoal { observation_ids: vec![outside.id.clone()], ..args.clone() }),
        Err(VaultError::MissingItem { item_id }) if item_id == outside.id
    ));
    assert!(matches!(
        planner.finish_goal(FinishGoal {
            observation_ids: vec![assessment.id.clone()],
            ..args.clone()
        }),
        Err(VaultError::ValidationError {
            field: "observation_ids"
        })
    ));
    assert!(matches!(
        planner.finish_goal(FinishGoal {
            assessment_refs: Some(vec![basis(&assessment.id, assessment.revision + 1)]),
            ..args.clone()
        }),
        Err(VaultError::MissingRevision { item_id, revision })
            if item_id == assessment.id && revision == assessment.revision + 1
    ));
    assert!(matches!(
        planner.finish_goal(FinishGoal {
            assessment_refs: Some(vec![basis(&observation.id, observation.revision)]),
            ..args.clone()
        }),
        Err(VaultError::ValidationError {
            field: "assessment_refs"
        })
    ));
    assert_eq!(planner.changes(Changes::default()).unwrap(), before);
    assert_eq!(read(&read_only, &goal.id, None), Record::Goal(revised));
    assert!(
        planner
            .get_request_receipt(&args.request_id)
            .unwrap()
            .is_none()
    );

    // An open task under a different goal must not block this decision.
    let different_goal = planner.ensure_goal(self::goal("unrelated")).unwrap().item;
    let unrelated = planner
        .ensure_task(task(&different_goal.id, "unrelated", 1))
        .unwrap()
        .item;
    let abandoned = planner.finish_goal(FinishGoal {
        evaluation: "The trace identifies the timeout, but the fix cannot be verified before the service is retired.".into(),
        observation_ids: vec![observation.id],
        ..args.clone()
    }).unwrap();
    assert_eq!(abandoned.item.state, GoalState::Abandoned);
    assert_eq!(
        abandoned.item.payload.acceptance_criteria,
        goal.payload.acceptance_criteria
    );
    assert_eq!(
        read(&read_only, &trigger.id, None),
        Record::Trigger(trigger)
    );
    assert_eq!(
        read(&read_only, &unrelated.id, None),
        Record::Task(unrelated)
    );
    assert_receipt(
        &read_only,
        PLANNER,
        &args.request_id,
        "finish_goal",
        &abandoned,
    );
}

#[test]
fn test_vlt_014_achieved_goal_keeps_evaluation_and_exact_evidence_in_a_fresh_process() {
    const DIRECTORY: &str = "VAULT_EVAL_FINISHED_GOAL_DIRECTORY";
    const GOAL_ID: &str = "VAULT_EVAL_FINISHED_GOAL_ID";
    const REQUEST: &str = "evaluate-checkout";
    if let Some(path) = env::var_os(DIRECTORY) {
        let vault = Vault::open(&PathBuf::from(path)).unwrap();
        let reader = vault.session(PLANNER, Mode::Read);
        let goal_id = env::var(GOAL_ID).unwrap();
        let Record::Goal(goal) = read(&reader, &goal_id, None) else {
            panic!("expected a Goal")
        };
        let receipt = reader.get_request_receipt(REQUEST).unwrap().unwrap();
        let result: EditResult<Goal> = serde_json::from_value(receipt.result).unwrap();
        assert_eq!(result.item, goal);
        assert_eq!(goal.state, GoalState::Achieved);
        assert_eq!(
            reader
                .read_goal_resolution(revision(&goal.id, goal.revision))
                .unwrap()
                .unwrap()
                .evaluation,
            EVALUATION
        );
        let Record::Goal(previous) = read(&reader, &goal.id, Some(goal.revision - 1)) else {
            panic!("expected the goal's previous version");
        };
        assert_eq!(previous.state, GoalState::Active);
        assert!(
            reader
                .read_goal_resolution(revision(&previous.id, previous.revision))
                .unwrap()
                .is_none()
        );
        assert!(previous.links.iter().all(|link| goal.links.contains(link)));
        let pinned: Vec<_> = goal
            .links
            .iter()
            .filter(|link| link.relation == "informed_by")
            .collect();
        assert_eq!(pinned.len(), 2);
        for link in pinned {
            let historical = read(&reader, &link.target_id, Some(link.target_revision));
            assert!(
                matches!(&historical, Record::Assessment(item) if item.revision == link.target_revision)
            );
            assert_ne!(historical, read(&reader, &link.target_id, None));
        }
        for link in goal
            .links
            .iter()
            .filter(|link| link.relation == "evidenced_by")
        {
            assert!(matches!(
                read(&reader, &link.target_id, Some(link.target_revision)),
                Record::Observation(item) if item.id == link.target_id && item.revision == link.target_revision
            ));
        }
        return;
    }

    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let planner = vault.session(PLANNER, Mode::Work);
    let worker = vault.session(WORKER, Mode::Work);
    let Investigation {
        goal,
        trigger,
        observation,
        assessment,
    } = investigation(&planner);
    let ready = planner
        .ensure_task(task(&goal.id, "investigate", 0))
        .unwrap()
        .item;
    let revised = revise_assessment(&planner, &assessment);
    revise_assessment(&planner, &revised);
    let evidence = capture(&worker, "verified-fix");
    let artifact = object(json!({"url": "https://artifacts.example/checkout/run-8", "build": 8}));
    let args = FinishGoal {
        observation_ids: vec![evidence.id.clone()],
        assessment_refs: Some(vec![basis(&revised.id, revised.revision)]),
        external_refs: Some(vec![artifact.clone()]),
        ..finish(&goal, REQUEST, GoalDecision::Achieved)
    };

    for state in [GoalDecision::Achieved, GoalDecision::Abandoned] {
        assert!(matches!(
            planner.finish_goal(FinishGoal { state, ..args.clone() }),
            Err(VaultError::GoalHasOpenTasks { goal_id }) if goal_id == goal.id
        ));
    }
    assert_eq!(read(&planner, &goal.id, None), Record::Goal(goal.clone()));
    assert!(planner.get_request_receipt(REQUEST).unwrap().is_none());
    let acquired = worker
        .claim_next_task(claim("claim-investigation"))
        .unwrap()
        .unwrap();
    assert!(matches!(
        planner.finish_goal(args.clone()),
        Err(VaultError::GoalHasOpenTasks { goal_id }) if goal_id == goal.id
    ));
    let completed = worker
        .complete_task(CompleteTask {
            observation_ids: Some(vec![evidence.id.clone()]),
            ..complete(&ready.id, &acquired.claim.token, "record-investigation")
        })
        .unwrap();
    assert_eq!(read(&planner, &goal.id, None), Record::Goal(goal.clone()));
    let before = planner.changes(Changes::default()).unwrap();

    let evaluated = planner.finish_goal(args.clone()).unwrap();
    let achieved = &evaluated.item;
    assert_eq!(achieved.id, goal.id);
    assert_eq!(achieved.state, GoalState::Achieved);
    assert_eq!(achieved.revision, goal.revision + 1);
    assert_eq!(
        achieved.payload.acceptance_criteria,
        goal.payload.acceptance_criteria
    );
    let resolution = planner
        .read_goal_resolution(revision(&achieved.id, achieved.revision))
        .unwrap()
        .unwrap();
    assert_eq!(resolution.evaluation, args.evaluation);
    assert_eq!(resolution.external_refs, [artifact]);
    for expected in [
        link("evidenced_by", &observation.id, observation.revision),
        link("evidenced_by", &evidence.id, evidence.revision),
        link("informed_by", &assessment.id, assessment.revision),
        link("informed_by", &revised.id, revised.revision),
    ] {
        assert!(achieved.links.contains(&expected), "missing {expected:?}");
    }
    assert_eq!(read(&planner, &trigger.id, None), Record::Trigger(trigger));
    assert_eq!(
        read(&planner, &ready.id, None),
        Record::Task(completed.task)
    );
    assert_only_change(
        &planner,
        before.next_cursor,
        Change {
            item_id: goal.id.clone(),
            kind: RecordKind::Goal,
            revision: achieved.revision,
        },
    );
    let after = planner.changes(Changes::default()).unwrap();
    assert_eq!(planner.finish_goal(args.clone()).unwrap(), evaluated);
    assert_receipt(&planner, PLANNER, REQUEST, "finish_goal", &evaluated);
    assert!(matches!(
        planner.finish_goal(FinishGoal { state: GoalDecision::Abandoned, ..args.clone() }),
        Err(VaultError::IdempotencyConflict { request_id }) if request_id == REQUEST
    ));
    assert!(matches!(
        vault.session(PLANNER, Mode::Read).finish_goal(args.clone()),
        Err(VaultError::CapabilityDenied {
            operation: "finish_goal"
        })
    ));
    assert!(worker.get_request_receipt(REQUEST).unwrap().is_none());
    assert!(matches!(
        worker.finish_goal(args),
        Err(VaultError::RevisionConflict { item_id, .. }) if item_id == goal.id
    ));
    assert_eq!(planner.changes(Changes::default()).unwrap(), after);
    drop(vault);

    let child = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "test_vlt_014_achieved_goal_keeps_evaluation_and_exact_evidence_in_a_fresh_process",
        ])
        .env(DIRECTORY, &root.0)
        .env(GOAL_ID, &goal.id)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "reading evaluated goal in a fresh process failed:\n{}{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr),
    );
}
