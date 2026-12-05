use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use vault::*;

#[path = "snapshots/same_origin.rs"]
mod same_origin;
#[path = "snapshots/export.rs"]
mod snapshot_export;
#[path = "snapshots/import.rs"]
mod snapshot_import;
mod support;
use support::TestDirectory;

const SOURCE: &str = "source-planner";
const DESTINATION: &str = "destination-planner";
const WORKER: &str = "worker-with-private-lease";
const PROCEDURE: &str = "checkout.review";
const RESULT: &str = "The recorded checkout regression passed.";
const EVALUATION: &str = "Both checkout retry criteria were met.";
const EXTENSION: &str = "example.review";

fn decode<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

fn identity(vault: &Vault) -> SnapshotIdentity {
    SnapshotIdentity {
        vault_id: vault.id().as_str().into(),
        change_log_epoch: vault.change_log_epoch().as_str().into(),
    }
}

fn capture(object_id: &str, request_id: &str) -> AddObservation {
    decode(json!({
        "title": "Captured checkout trace", "body": "The café checkout retry follows a delayed response.",
        "source": {"service": "trace", "namespace": "checkout",
                   "object_type": "run", "object_id": object_id},
        "source_version": "checkout-build-7", "capture_selector": "stderr",
        "is_partial": true, "request_id": request_id
    }))
}

fn goal_args(key: &str, request_id: &str) -> EnsureGoal {
    decode(json!({
        "dedupe_key": key, "title": "Verify checkout retry",
        "outcome": "A verified checkout retry",
        "acceptance_criteria": ["Record the trace", "Verify the retry"],
        "request_id": request_id
    }))
}

fn task_args(owner: &Goal, key: &str, priority: i64) -> EnsureTask {
    decode(json!({
        "goal_id": owner.id, "dedupe_key": key, "title": key,
        "action": "Review the recorded checkout trace.", "expected_result": "A reviewed trace.",
        "priority": priority, "request_id": format!("task-{key}")
    }))
}

fn basis(id: &str, revision: u64) -> BasisRef {
    BasisRef {
        item_id: id.into(),
        revision,
    }
}

fn assess(session: &VaultSession<'_>, key: &str, inputs: Vec<BasisRef>) -> Assessment {
    session
        .create_assessment(CreateAssessment {
            title: key.into(),
            conclusion: "A delayed reply is sufficient to trigger the retry.".into(),
            body: format!("Original evidence for {key}."),
            basis: inputs,
            scope: "Synthetic checkout run".into(),
            uncertainty: "One run observed".into(),
            basis_note: "Working explanation before further evidence arrives.".into(),
            tags: Some(vec!["retry".into()]),
            request_id: key.into(),
        })
        .unwrap()
        .item
}

fn edit(session: &VaultSession<'_>, id: &str, revision: u64, patch: Value, key: &str) -> Record {
    session
        .update_item(UpdateItem {
            item_id: id.into(),
            expected_revision: revision,
            patch: decode(patch),
            request_id: key.into(),
        })
        .unwrap()
        .item
}

fn policy(session: &VaultSession<'_>, kind: PolicyKind, key: &str) -> PolicyItem {
    session
        .create_policy_item(CreatePolicyItem {
            kind,
            title: key.into(),
            instruction: "Retain the trace for review.".into(),
            scope: Some(decode(json!({"project": "checkout"}))),
            request_id: key.into(),
        })
        .unwrap()
        .item
}

fn procedure(
    alias: &str,
    expected_revision: u64,
    mode: Mode,
    code: &str,
    key: &str,
) -> SaveProcedure {
    SaveProcedure {
        alias: alias.into(),
        expected_revision,
        mode,
        code: code.into(),
        description: "Review the selected checkout run.".into(),
        parameters: json!({"type":"object", "properties":{"label":{"type":["null","string"]}},
                            "required":["label"], "additionalProperties":false}),
        request_id: key.into(),
    }
}

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000 + seconds)
}

fn claim(session: &VaultSession<'_>, key: &str) -> ClaimResult {
    session
        .claim_next_task_with_clock(
            ClaimNextTask {
                capabilities: None,
                lease_seconds: 60,
                request_id: key.into(),
            },
            &|| at(0),
        )
        .unwrap()
        .unwrap()
}

fn read(id: &str, revision: Option<u64>) -> ReadItem {
    ReadItem {
        item_id: id.into(),
        revision,
    }
}

fn feed(session: &VaultSession<'_>) -> ChangePage {
    session.changes(Changes::default()).unwrap()
}

fn portable(record: &impl Serialize) -> PortableRecord {
    PortableRecord {
        record: serde_json::to_value(record).unwrap(),
        current: true,
        extensions: Map::new(),
        provenance: Vec::new(),
        state_reason: None,
        task: None,
        goal_resolution: None,
    }
}

fn batch(origin: &Vault, records: Vec<PortableRecord>) -> ImportBatch {
    ImportBatch {
        snapshot: VaultSnapshot {
            origin: identity(origin),
            records,
            procedures: Vec::new(),
        },
        adopt_policy: false,
    }
}

fn export(session: &VaultSession<'_>) -> VaultSnapshot {
    session
        .export_snapshot(SnapshotLimits::default())
        .expect("export a portable snapshot")
}

fn version<'a>(snapshot: &'a VaultSnapshot, id: &str, revision: u64) -> &'a PortableRecord {
    snapshot
        .records
        .iter()
        .find(|entry| entry.record["id"] == id && entry.record["revision"] == revision)
        .unwrap_or_else(|| panic!("missing snapshot version {id}@{revision}"))
}

fn mapped<'a>(versions: &'a [VersionMapping], source: &BasisRef) -> &'a BasisRef {
    let mut mappings = versions.iter().filter(|entry| &entry.source == source);
    let destination = &mappings
        .next()
        .expect("map represented revision")
        .destination;
    assert!(
        mappings.next().is_none(),
        "source version mapped more than once"
    );
    assert_eq!(destination.item_id, source.item_id);
    destination
}

fn action(plan: &ImportPlan, subject: ImportSubject) -> &ImportEntry {
    let mut entries = plan.entries.iter().filter(|entry| entry.subject == subject);
    let entry = entries
        .next()
        .unwrap_or_else(|| panic!("no plan entry for {subject:?}"));
    assert!(
        entries.next().is_none(),
        "duplicate plan entry for {subject:?}"
    );
    entry
}

fn assert_conflict(conflicts: &[ImportConflict], code: ImportConflictCode, subject: ImportSubject) {
    assert!(
        conflicts.contains(&ImportConflict {
            code,
            subject: subject.clone()
        }),
        "expected {code:?} for {subject:?}, got {conflicts:?}"
    );
}

fn rejected(result: Result<ImportResult, VaultError>) -> Vec<ImportConflict> {
    match result.expect_err("reject the import") {
        VaultError::ImportRejected { conflicts } => conflicts,
        error => panic!("expected structured import conflicts, got {error:?}"),
    }
}

struct WorkHistory {
    incoming: IngestResult,
    evidence: Observation,
    archived: Observation,
    support: Assessment,
    unused_support_revision: u64,
    current_support: Assessment,
    decision: Assessment,
    current_decision: Assessment,
    completed_goal: Goal,
    done: Task,
    held: ClaimResult,
    ready: Task,
    active_goal: Goal,
    concern: PolicyItem,
    guardrail: PolicyItem,
    procedure: ProcedureRevision,
}

fn history(vault: &Vault) -> WorkHistory {
    let editor = vault.session(SOURCE, Mode::Policy);
    let worker = vault.session(WORKER, Mode::Work);
    let incoming = editor
        .ingest_trigger(decode(json!({
            "source": capture("event", "unused").source, "episode_key": "delayed-reply",
            "title": "Checkout timeout", "body": "Checkout timed out.",
            "source_version": "event-7", "capture_selector": "summary", "request_id": "ingest"
        })))
        .unwrap();
    let evidence = editor
        .add_observation(capture("regression", "capture"))
        .unwrap()
        .item;
    let archived = editor
        .set_observation_state(SetObservationState {
            item_id: evidence.id.clone(),
            expected_revision: evidence.revision,
            state: ObservationState::Archived,
            request_id: "archive".into(),
        })
        .unwrap()
        .item;
    let support = assess(
        &editor,
        "support",
        vec![basis(&evidence.id, evidence.revision)],
    );
    let Record::Assessment(intermediate) = edit(
        &editor,
        &support.id,
        support.revision,
        json!({"body": "An unreferenced intermediate interpretation."}),
        "intermediate-support",
    ) else {
        panic!("expected Assessment")
    };
    let Record::Assessment(current_support) = edit(
        &editor,
        &support.id,
        intermediate.revision,
        json!({"body": "The current support uses the event summary.",
               "basis": [basis(&incoming.observation.id, incoming.observation.revision)]}),
        "current-support",
    ) else {
        panic!("expected Assessment")
    };
    let decision = assess(
        &editor,
        "decision",
        vec![basis(&support.id, support.revision)],
    );
    let Record::Assessment(current_decision) = edit(
        &editor,
        &decision.id,
        decision.revision,
        json!({"body": "Current decision has a different basis.",
               "basis": [basis(&current_support.id, current_support.revision)]}),
        "current-decision",
    ) else {
        panic!("expected Assessment")
    };
    let concern = policy(&editor, PolicyKind::Concern, "checkout-reliability");
    let guardrail = policy(&editor, PolicyKind::Guardrail, "retain-traces");
    let active_goal = editor
        .ensure_goal(EnsureGoal {
            observation_ids: Some(vec![incoming.observation.id.clone()]),
            assessment_refs: Some(vec![basis(&decision.id, decision.revision)]),
            ..goal_args("follow-up", "active-goal")
        })
        .unwrap()
        .item;
    let goal = editor
        .ensure_goal(EnsureGoal {
            trigger_ids: Some(vec![incoming.trigger.id.clone()]),
            concern_ids: Some(vec![concern.id.clone()]),
            assessment_refs: Some(vec![basis(&decision.id, decision.revision)]),
            ..goal_args("completed", "complete-goal")
        })
        .unwrap()
        .item;
    let task = editor
        .ensure_task(task_args(&goal, "regression", 20))
        .unwrap()
        .item;
    let acquired = claim(&worker, "regression-private-receipt");
    assert_eq!(acquired.task.id, task.id);
    let result = worker
        .complete_task_with_clock(
            decode(json!({
                "task_id": task.id, "claim_token": acquired.claim.token,
                "result": {"summary": RESULT, "cases": ["first try", "retry"]},
                "assessment_refs":[basis(&decision.id, decision.revision)],
                "external_refs":[{"uri":"https://example.test/regression/7"}],
                "request_id":"complete-task-private-receipt"
            })),
            &|| at(1),
        )
        .unwrap();
    let completed_goal = editor
        .finish_goal(FinishGoal {
            goal_id: goal.id,
            expected_revision: goal.revision,
            state: GoalDecision::Achieved,
            evaluation: EVALUATION.into(),
            observation_ids: vec![],
            assessment_refs: None,
            external_refs: Some(vec![decode(json!({"case":7}))]),
            request_id: "finish-goal".into(),
        })
        .unwrap()
        .item;
    let held_task = editor
        .ensure_task(task_args(&active_goal, "reconcile", 10))
        .unwrap()
        .item;
    let held = claim(&worker, "active-private-receipt");
    assert_eq!(held.task.id, held_task.id);
    let ready = editor
        .ensure_task(EnsureTask {
            depends_on: Some(vec![held_task.id]),
            ..task_args(&active_goal, "verify-reconciled-work", 1)
        })
        .unwrap()
        .item;

    let prior = editor
        .save_procedure(procedure(PROCEDURE, 0, Mode::Work, "'old'\n", "save"))
        .unwrap();
    // Import can store source that would raise if invoked.
    let procedure = editor
        .save_procedure(procedure(
            PROCEDURE,
            prior.summary.revision,
            Mode::Read,
            "raise RuntimeError('invoked')\n",
            "revise",
        ))
        .unwrap();
    editor
        .register_materialization(
            "private-telemetry-invocation",
            Materialization {
                item_id: decision.id.clone(),
                revision: decision.revision,
                operation: "read_record".into(),
                bytes: decision.body.len(),
                line_range: None,
            },
        )
        .unwrap();
    WorkHistory {
        incoming,
        evidence,
        archived,
        support,
        unused_support_revision: intermediate.revision,
        current_support,
        decision,
        current_decision,
        completed_goal,
        done: result.task,
        held,
        ready,
        active_goal,
        concern,
        guardrail,
        procedure,
    }
}
