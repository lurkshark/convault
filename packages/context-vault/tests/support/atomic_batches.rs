use context_vault::SequenceRange;

use super::*;

const APPLY: &str = "ctx.apply_batch(args['operations'], request_id=args['request_id'])";
const ALL: &[VaultGrant] = &[Read, Work, Policy];
const CONSUMER: &str = "batch-planner";
const FIXTURE: &str = "handoff/examples/complete_with_evidence.json";
const CLAIM_STATUS: &str = "ctx.get_claim_status(args['task_id'], args['attempt_id'])";
const CONTEXT: &str = "ctx.get_context(args['task_id'])";
const CHECKPOINT: &str = r#"
ctx.get_checkpoint(args["consumer"], filters=args["filters"],
                   processor_version=args["processor_version"])
"#;
const REVIEWS: &str = "ctx.list_reviews(concern_id=args['concern_id'])";

#[tokio::test]
async fn test_cv_030_cli_reports_the_committed_range_after_a_guest_exception() {
    let case = initialized();
    let before = case.events().await;
    let request = "batch-before-cli-error";
    let args = observation_pair(request);
    let source = format!("{APPLY}\nraise ValueError('stop after batch')");
    let report = case.execution(ACTOR, &[Work], &source, &args).await;
    assert_eq!(report["status"], "failed", "{report}");
    assert_eq!(report["error"]["code"], "EXECUTION_ERROR");
    assert_eq!(report["unresolved_request_ids"], json!([]));

    let original = recover(&case, ACTOR, &[Read, Work], request).await;
    let after = case.events().await;
    assert_observation_pair_range(&original, request, new_events(&before, &after));
    assert_eq!(report["receipts"], json!([original["receipt"]]));
}

#[tokio::test]
async fn test_cv_030_cli_reports_a_discarded_batch_and_replays_its_original_range() {
    let case = initialized();
    let earlier = creation("observation", "earlier", json!({}), json!({}));
    seed(&case, Work, &earlier);
    let before = case.events().await;
    let request = "discarded-batch";
    let args = observation_pair(request);
    let report = case
        .cli(ACTOR, &[Work], &format!("{APPLY}\n42"), &args)
        .await;
    assert_eq!(report["value"], 42);
    assert_eq!(report["unresolved_request_ids"], json!([]));

    let original = recover(&case, ACTOR, &[Read, Work], request).await;
    let after_batch = case.events().await;
    let events = new_events(&before, &after_batch);
    assert_observation_pair_range(&original, request, events);
    let first = &results(&original)[0];
    case.transition(Work, first, "archived", "intervening-edit")
        .await;
    let after_edit = case.events().await;
    assert_eq!(new_events(&after_batch, &after_edit).len(), 1);

    let replay = case.cli(ACTOR, &[Work], APPLY, &args).await;
    assert_replay(&replay["value"], &original);
    assert_eq!(replay["unresolved_request_ids"], json!([]));
    assert_eq!(
        recover(&case, ACTOR, &[Read, Work], request).await,
        original
    );
    assert_eq!(case.events().await, after_edit);
    assert_eq!(
        report["receipts"],
        json!([original["receipt"]]),
        "discarded callback"
    );
    assert_eq!(
        replay["receipts"],
        json!([replay["value"]["receipt"]]),
        "replayed callback"
    );
}

#[tokio::test]
async fn test_cv_030_rust_reports_the_original_batch_range_after_guest_failure_and_replay() {
    let case = initialized();
    let before = case.events().await;
    let request = "batch-before-rust-error";
    let args = observation_pair(request);
    let source = format!("{APPLY}\nraise ValueError('stop after batch')");
    let failed = case.execute(ACTOR, &[Work], &source, &args, None).await;
    let failure = failed.outcome.as_ref().unwrap_err();
    assert_eq!(failure.status, ExecutionFailureStatus::Failed);
    assert_eq!(failure.code, "EXECUTION_ERROR");

    let original = recover(&case, ACTOR, &[Read, Work], request).await;
    let after_batch = case.events().await;
    let events = new_events(&before, &after_batch);
    assert_observation_pair_range(&original, request, events);
    let range = SequenceRange {
        first: events[0]["seq"].as_u64().unwrap(),
        last: events[1]["seq"].as_u64().unwrap(),
    };
    let later = creation("observation", "later", json!({}), json!({}));
    seed(&case, Work, &later);
    let after_write = case.events().await;
    assert_eq!(new_events(&after_batch, &after_write).len(), 1);

    let replay = case.execute(ACTOR, &[Work], APPLY, &args, None).await;
    assert_replay(replay.outcome.as_ref().unwrap(), &original);
    assert_eq!(case.events().await, after_write);
    for (report, replayed) in [(&failed, false), (&replay, true)] {
        assert!(report.unresolved_request_ids.is_empty());
        let [receipt] = report.receipts.as_slice() else {
            panic!("expected one confirmed Rust receipt: {report:?}");
        };
        assert_eq!(receipt.request_id, request);
        assert_eq!(receipt.operation, "apply_batch");
        assert_eq!(receipt.replayed, replayed);
        assert!(receipt.changed);
        assert_eq!(receipt.commit_seq, Some(range.last));
        assert_eq!(receipt.seq_range(), Some(range), "replayed={replayed}");
    }
}

#[tokio::test]
async fn test_cv_030_no_event_batch_and_standalone_receipts_have_no_range() {
    let case = initialized();
    let standalone_args = creation("observation", "standalone", json!({}), json!({}));
    let standalone = case
        .execute(ACTOR, &[Work], CREATE, &standalone_args, None)
        .await;
    let original = standalone.outcome.unwrap();
    let observation = success(&original);
    let before = case.events().await;
    let request = "keep-observation-active";
    let args = batch(
        request,
        vec![child(
            "set_state",
            None,
            json!({
                "item_id": id(observation), "expected_revision": observation["ref"]["revision"],
                "state": "active",
            }),
        )],
    );
    let report = case.execute(ACTOR, &[Work], APPLY, &args, None).await;
    let reply = report.outcome.unwrap();
    assert_eq!(results(&reply), [item_value(observation)]);
    assert_eq!(reply["receipt"]["changed"], false);
    assert_eq!(reply["receipt"].get("commit_seq"), Some(&Value::Null));
    assert_eq!(report.receipts.len(), 1);
    assert_eq!(report.receipts[0].commit_seq, None);
    assert_eq!(report.receipts[0].seq_range(), None);

    assert_eq!(standalone.receipts.len(), 1);
    assert_eq!(
        standalone.receipts[0].commit_seq,
        original["receipt"]["commit_seq"].as_u64()
    );
    assert_eq!(standalone.receipts[0].seq_range(), None);
    for (request, script, args, original) in [
        (request, APPLY, &args, &reply),
        ("standalone", CREATE, &standalone_args, &original),
    ] {
        assert!(original["receipt"].get("seq_range").is_none());
        assert_eq!(
            recover(&case, ACTOR, &[Read, Work], request).await,
            *original
        );
        let replay = case.cli(ACTOR, &[Work], script, args).await;
        assert_replay(&replay["value"], original);
        assert_eq!(replay["receipts"], json!([replay["value"]["receipt"]]));
        assert_eq!(replay["unresolved_request_ids"], json!([]));
    }
    assert_eq!(case.events().await, before);
}

fn observation_pair(request: &str) -> Value {
    batch(
        request,
        ["First receipt observation", "Second receipt observation"]
            .into_iter()
            .map(|title| make("observation", None, json!({}), json!({"title": title})))
            .collect(),
    )
}

fn assert_observation_pair_range(reply: &Value, request: &str, events: &[Value]) {
    let [first, second] = results(reply) else {
        panic!("expected two committed Observations");
    };
    let [created_first, created_second] = events else {
        panic!("expected two new creation events");
    };
    assert_item_event(created_first, first, "create");
    assert_item_event(created_second, second, "create");
    assert_range(reply, request, events);
}

#[tokio::test]
async fn test_cv_030_completion_fixture_rolls_back_evidence_and_recovers_a_lost_reply() {
    let case = initialized();
    let claim = claim_task(&case);
    let task = json!({"item": claim["task"], "ref": claim["task_ref"]});
    let revision = task["ref"]["revision"].as_u64().unwrap();
    let query = json!({"task_id": id(&task), "attempt_id": claim["attempt_id"]});
    let before = case.events().await;
    let original_context = case.read(CONTEXT, &query).await;

    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(FIXTURE);
    let mut args: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let commands = args["operations"].as_array_mut().unwrap();
    let completion = &mut commands.last_mut().unwrap()["args"];
    completion["task_id"] = json!(id(&task));
    completion["attempt_id"] = claim["attempt_id"].clone();
    completion["token"] = claim["token"].clone();
    completion["expected_revision"] = json!(revision);
    commands.insert(
        1,
        child("report_attempt_evidence", None, json!({
            "task_id": id(&task), "attempt_id": claim["attempt_id"], "note": "Captured reproduction.",
            "evidence_refs": [marker("result", json!(["ref"]))]
        })),
    );
    let request = args["request_id"].as_str().unwrap();

    let mut stale = args.clone();
    stale["operations"][2]["args"]["expected_revision"] = json!(revision - 1);
    let rejected = case.cli(ACTOR, &[Work], APPLY, &stale).await;
    assert_rejected_report(&rejected, "REVISION_CONFLICT");
    assert_eq!(
        rejected["value"]["error"]["details"]["current_ref"],
        task["ref"]
    );

    let mut wrong_token = args.clone();
    wrong_token["operations"][2]["args"]["token"] = json!("not-the-claim-token");
    assert_error(
        &apply(&case, ACTOR, &[Work], &wrong_token),
        "CLAIM_NOT_CURRENT",
    );
    let mut other_owner = args.clone();
    other_owner["operations"].as_array_mut().unwrap().remove(1);
    assert_rejected_report(
        &case.cli(EDITOR, &[Work], APPLY, &other_owner).await,
        "CLAIM_NOT_CURRENT",
    );
    assert_worker_rollback(&case, &task, &query, &before, &original_context, request).await;
    assert_missing_receipt(&case, EDITOR, request).await;

    let rolled_back = case
        .execute(
            ACTOR,
            &[Work],
            APPLY,
            &args,
            Some(ExecutionFault::BeforeCommit {
                request_id: request,
            }),
        )
        .await;
    assert_eq!(
        rolled_back.outcome.unwrap_err().status,
        ExecutionFailureStatus::NotCommitted
    );
    assert!(rolled_back.receipts.is_empty());
    assert!(rolled_back.unresolved_request_ids.is_empty());
    assert_worker_rollback(&case, &task, &query, &before, &original_context, request).await;

    let lost = case
        .execute(
            ACTOR,
            &[Work],
            APPLY,
            &args,
            Some(ExecutionFault::AfterCommitBeforeReply {
                request_id: request,
            }),
        )
        .await;
    assert_eq!(
        lost.outcome.unwrap_err().status,
        ExecutionFailureStatus::Unknown
    );
    assert!(lost.receipts.is_empty());
    assert_eq!(lost.unresolved_request_ids, [request]);

    let original = recover(&case, ACTOR, &[Read, Work], request).await;
    let [observation, evidence, completion] = results(&original) else {
        panic!("expected capture, evidence report, and completion");
    };
    assert_eq!(observation["created"], true);
    assert_eq!(
        observation["item"]["body"],
        args["operations"][0]["args"]["body"]
    );
    assert_eq!(evidence["evidence_refs"], json!([observation["ref"]]));
    assert_eq!(evidence["owner"], ACTOR);
    assert_eq!(evidence["late"], false);
    assert_eq!(completion["ref"], exact(&task, revision + 1));
    assert_eq!(completion["item"]["state"], "done");
    assert_eq!(
        completion["item"]["fields"]["result_refs"],
        json!([observation["ref"]])
    );
    assert_eq!(case.get(id(&task), None).await, item_value(completion));
    assert_eq!(case.get(id(&task), Some(revision)).await, task);
    assert_eq!(
        case.get(id(observation), Some(1)).await,
        item_value(observation)
    );
    let status = case.ok(ACTOR, &[Read], CLAIM_STATUS, &query).await;
    assert_eq!(status["status"], "completed");
    let context = case.ok(EDITOR, &[Read], CONTEXT, &query).await;
    assert_eq!(context["prior_attempt_count"], 1);
    let [report] = context["prior_attempts"][0]["evidence"]
        .as_array()
        .unwrap()
        .as_slice()
    else {
        panic!("expected exactly one durable attempt evidence report");
    };
    assert_eq!(report["note"], evidence["note"]);
    assert_eq!(report["evidence_refs"], evidence["evidence_refs"]);

    let after = case.events().await;
    let events = new_events(&before, &after);
    let [created, done] = events else {
        panic!("expected only Observation creation and Task completion events");
    };
    assert_item_event(created, observation, "create");
    assert_item_event(done, completion, "state_change");
    assert_range(&original, request, events);

    // Completion would now fail its ownership and revision checks if rerun.
    let replay = case.cli(ACTOR, &[Work], APPLY, &args).await;
    assert_replay(&replay["value"], &original);
    assert_execution_receipt(&replay);
    assert_replay(&apply(&case, ACTOR, &[Work], &args), &original);
    assert_error(
        &apply(&case, ACTOR, &[Work], &stale),
        "IDEMPOTENCY_CONFLICT",
    );
    assert_missing_receipt(&case, ACTOR, "result").await;
    assert_missing_receipt(&case, EDITOR, request).await;
    assert_eq!(case.events().await, after);
    assert_eq!(case.ok(EDITOR, &[Read], CONTEXT, &query).await, context);
}

#[tokio::test]
async fn test_cv_030_planner_commits_work_review_and_checkpoint_together() {
    let case = initialized();
    let plan = Planner::new(&case);
    let before = case.events().await;
    let checkpoint_before = case.read(CHECKPOINT, &plan.scope).await;
    let mut args = batch("plan-and-acknowledge", plan.commands.clone());

    // The final child fails its CAS after the preceding work and review.
    args["operations"][3]["args"]["expected_version"] = json!(1);
    let rejected = case.cli(ACTOR, &[Work], APPLY, &args).await;
    assert_rejected_report(&rejected, "CHECKPOINT_CONFLICT");
    assert_eq!(case.events().await, before);
    assert_eq!(case.read(CHECKPOINT, &plan.scope).await, checkpoint_before);
    assert_eq!(
        case.read(REVIEWS, &plan.review_query).await["items"],
        json!([])
    );
    assert_eq!(case.list(json!({"kind": "goal"})).await, json!([]));
    assert_eq!(case.list(json!({"kind": "task"})).await, json!([]));
    assert_missing_receipt(&case, ACTOR, "plan-and-acknowledge").await;

    args["operations"][3]["args"]["expected_version"] = json!(0);
    let report = case.cli(ACTOR, &[Work], APPLY, &args).await;
    let original = &report["value"];
    let [goal, task, review, checkpoint] = results(original) else {
        panic!("expected Goal, Task, review, and checkpoint in command order");
    };
    assert_execution_receipt(&report);
    assert_eq!(
        goal["item"]["fields"]["concern_refs"],
        json!([plan.concern["ref"]])
    );
    assert_eq!(goal["item"]["fields"]["basis"], json!([plan.input["ref"]]));
    assert_eq!(task["item"]["fields"]["goal_id"], id(goal));
    assert_eq!(review["review"]["goal_refs"], json!([goal["ref"]]));
    assert_eq!(review["review"]["input_refs"], json!([plan.input["ref"]]));
    assert_eq!(review["review"]["concern_ref"], plan.concern["ref"]);
    assert_eq!(review["recorded_by"], ACTOR);
    assert_eq!(
        case.read(REVIEWS, &plan.review_query).await["items"],
        json!([review])
    );
    assert_eq!(case.get(id(goal), Some(1)).await, item_value(goal));
    assert_eq!(case.get(id(task), Some(1)).await, item_value(task));
    assert_eq!(*checkpoint, case.read(CHECKPOINT, &plan.scope).await);
    assert_eq!(checkpoint["version"], 1);
    assert_eq!(
        checkpoint["cursor"],
        args["operations"][3]["args"]["cursor"]
    );

    let after = case.events().await;
    let events = new_events(&before, &after);
    let [goal_event, task_event] = events else {
        panic!("expected only Goal and Task creation events");
    };
    assert_item_event(goal_event, goal, "create");
    assert_item_event(task_event, task, "create");
    assert_range(original, "plan-and-acknowledge", events);
    assert_eq!(
        recover(&case, ACTOR, &[Read, Work], "plan-and-acknowledge").await,
        *original
    );
    assert_replay(&apply(&case, ACTOR, &[Work], &args), original);
    assert_eq!(
        case.read(REVIEWS, &plan.review_query).await["items"],
        json!([review])
    );
    assert_eq!(case.read(CHECKPOINT, &plan.scope).await, *checkpoint);
    assert_eq!(case.events().await, after);
}

#[tokio::test]
async fn test_cv_030_standalone_calls_keep_confirmed_work_when_checkpoint_fails() {
    let case = initialized();
    let plan = Planner::new(&case);
    let baseline = case.events().await;
    let source = r#"
goal = ctx.create_item(
    kind="goal", title=args[0]["args"]["title"], body=args[0]["args"]["body"],
    fields=args[0]["args"]["fields"], work_key=args[0]["args"]["work_key"],
    request_id="standalone-goal",
)
task_fields = args[1]["args"]["fields"]
task_fields["goal_id"] = goal["value"]["ref"]["id"]
task = ctx.create_item(
    kind="task", title=args[1]["args"]["title"], body=args[1]["args"]["body"],
    fields=task_fields, work_key=args[1]["args"]["work_key"], request_id="standalone-task",
)
review_args = args[2]["args"]["review"]
review_args["goal_refs"] = [goal["value"]["ref"]]
review = ctx.record_review(review_args, request_id="standalone-review")
ack_args = args[3]["args"]
ack = ctx.put_checkpoint(
    ack_args["consumer"], expected_version=1, filters=ack_args["filters"],
    processor_version=ack_args["processor_version"], cursor=ack_args["cursor"],
    request_id="standalone-checkpoint",
)
[goal, task, review, ack]
"#;
    let report = case
        .cli(ACTOR, &[Work], source, &json!(plan.commands))
        .await;
    let [goal, task, review, ack] = report["value"].as_array().unwrap().as_slice() else {
        panic!("expected four standalone outcomes");
    };
    assert_error(ack, "CHECKPOINT_CONFLICT");
    assert_eq!(
        report["receipts"],
        json!([goal["receipt"], task["receipt"], review["receipt"]])
    );
    for (operation, key, envelope) in [
        ("create_item", "standalone-goal", goal),
        ("create_item", "standalone-task", task),
        ("record_review", "standalone-review", review),
    ] {
        success(envelope);
        assert_eq!(envelope["receipt"]["operation"], operation);
        assert_eq!(recover(&case, ACTOR, &[Read, Work], key).await, *envelope);
    }
    assert_eq!(
        case.get(id(success(goal)), Some(1)).await,
        item_value(success(goal))
    );
    assert_eq!(
        case.get(id(success(task)), Some(1)).await,
        item_value(success(task))
    );
    assert_eq!(
        case.read(REVIEWS, &plan.review_query).await["items"],
        json!([success(review)])
    );
    assert_eq!(case.read(CHECKPOINT, &plan.scope).await["version"], 0);
    assert_missing_receipt(&case, ACTOR, "standalone-checkpoint").await;
    let after = case.events().await;
    assert_eq!(new_events(&baseline, &after).len(), 2);
}

#[tokio::test]
async fn test_cv_030_mixed_batch_requires_both_grants_for_commit_replay_and_lookup() {
    let case = initialized();
    let scope = json!({
        "goal_id": marker("initial", json!(["item", "id"])),
        "nested": {"source_ref": {"$result": "unregistered", "path": ["ref"], "extra": true}},
        "ordering": ["b", "a", "b"]
    });
    let body = "## Café evidence\r\n{\"$result\":\"initial\",\"path\":[\"item\",\"id\"]}\n";
    let args = batch(
        "mixed",
        vec![
            make(
                "observation",
                Some("initial"),
                json!({}),
                json!({"body": body}),
            ),
            make(
                "source",
                Some("source"),
                json!({"scope": scope, "capability_hints": []}),
                json!({}),
            ),
            child(
                "revise_item",
                Some("updated"),
                json!({
                    "item_id": marker("source", json!(["item", "id"])),
                    "expected_revision": marker("source", json!(["ref", "revision"])),
                    "changes": {"body": EDIT}
                }),
            ),
            make(
                "observation",
                Some("acquired"),
                json!({"source_ref": marker("updated", json!(["ref"]))}),
                json!({}),
            ),
            child(
                "set_state",
                None,
                json!({
                    "item_id": marker("acquired", json!(["ref", "id"])),
                    "expected_revision": marker("acquired", json!(["item", "revision"])),
                    "state": "archived"
                }),
            ),
        ],
    );
    let before = case.events().await;
    for grants in [&[Work][..], &[Policy], &[Read]] {
        assert_error(&apply(&case, ACTOR, grants, &args), "CAPABILITY_DENIED");
    }
    assert_rejected_report(
        &case.cli(ACTOR, &[Work], APPLY, &args).await,
        "CAPABILITY_DENIED",
    );
    assert_eq!(case.list(json!({})).await, json!([]));
    assert_eq!(case.events().await, before);
    assert_missing_receipt(&case, ACTOR, "mixed").await;

    let original = apply(&case, ACTOR, &[Work, Policy], &args);
    let [initial, source, updated, acquired, archived] = results(&original) else {
        panic!("expected five ordered child results");
    };
    assert_eq!(initial["item"]["body"], body);
    assert_eq!(source["item"]["fields"]["scope"], scope);
    assert_eq!(updated["item"]["fields"]["scope"], scope);
    assert_eq!(updated["item"]["body"], EDIT);
    assert_eq!(updated["ref"], exact(source, 2));
    assert_eq!(acquired["item"]["fields"]["source_ref"], updated["ref"]);
    assert_eq!(archived["ref"], exact(acquired, 2));
    assert_eq!(archived["item"]["state"], "archived");

    let after = case.events().await;
    let events = new_events(&before, &after);
    let [first, source_event, update, capture, association, archive] = events else {
        panic!("expected five item events and one acquisition event");
    };
    for (event, item, change) in [
        (first, initial, "create"),
        (source_event, source, "create"),
        (update, updated, "update"),
        (capture, acquired, "create"),
        (archive, archived, "state_change"),
    ] {
        assert_item_event(event, item, change);
    }
    assert_eq!(association["subject_type"], "source_observation");
    assert_eq!(association["source_ref"], updated["ref"]);
    assert_eq!(association["observation_ref"], acquired["ref"]);
    assert_range(&original, "mixed", events);
    assert_eq!(case.get(id(source), Some(1)).await, item_value(source));
    assert_eq!(case.get(id(source), None).await, item_value(updated));
    assert_eq!(case.get(id(acquired), Some(1)).await, item_value(acquired));

    for grants in [&[Work][..], &[Policy], &[Read, Work], &[Read, Policy]] {
        assert_error(&apply(&case, ACTOR, grants, &args), "CAPABILITY_DENIED");
    }
    let key = json!({"request_id": "mixed"});
    for grants in [&[Read, Work][..], &[Read, Policy], &[Work, Policy], &[Read]] {
        assert_error(
            &direct(&case, ACTOR, grants, "get_receipt", &key),
            "CAPABILITY_DENIED",
        );
        assert_rejected_report(
            &case.cli(ACTOR, grants, RECEIPT, &key).await,
            "CAPABILITY_DENIED",
        );
    }
    assert_eq!(recover(&case, ACTOR, ALL, "mixed").await, original);
    let replay = case.cli(ACTOR, &[Work, Policy], APPLY, &args).await;
    assert_replay(&replay["value"], &original);
    assert_execution_receipt(&replay);
    assert_eq!(case.events().await, after);

    // Resolve a Source identity and its revision with policy as the sole grant.
    let policy_only = batch(
        "policy-batch",
        vec![
            make("source", Some("source"), source_fields(), json!({})),
            child(
                "set_state",
                None,
                json!({
                    "item_id": marker("source", json!(["ref", "id"])),
                    "expected_revision": marker("source", json!(["ref", "revision"])),
                    "state": "paused",
                }),
            ),
        ],
    );
    let reply = apply(&case, ACTOR, &[Policy], &policy_only);
    let [source, paused] = results(&reply) else {
        panic!("expected Source creation and state change");
    };
    assert_eq!(paused["ref"], exact(source, 2));
    assert_eq!(paused["item"]["state"], "paused");
    assert_eq!(
        recover(&case, ACTOR, &[Read, Policy], "policy-batch").await,
        reply
    );
    for (args, grant, unrelated) in [
        (
            creation("source", "standalone-policy", source_fields(), json!({})),
            Policy,
            Work,
        ),
        (
            creation("observation", "standalone-work", json!({}), json!({})),
            Work,
            Policy,
        ),
    ] {
        let standalone = direct(&case, ACTOR, &[grant], "create_item", &args);
        let request = args["request_id"].as_str().unwrap();
        assert_eq!(
            recover(&case, ACTOR, &[Read, grant], request).await,
            standalone
        );
        assert_error(
            &case.call(&[Read, unrelated], RECEIPT, &args).await,
            "CAPABILITY_DENIED",
        );
        assert!(standalone["receipt"].get("seq_range").is_none());
        assert_replay(
            &direct(&case, ACTOR, &[grant], "create_item", &args),
            &standalone,
        );
    }
}

#[tokio::test]
async fn test_cv_030_finish_goal_sees_staged_task_state_and_scan_progress_rolls_back() {
    let case = initialized();
    let goal = seed(
        &case,
        Work,
        &work_identity::goal_creation("scan-goal", "scan-goal"),
    );
    let task = seed(&case, Work, &task_creation(&goal, "scan-task"));
    let source = seed(
        &case,
        Policy,
        &creation("source", "scan-source", source_fields(), json!({})),
    );
    let parameters = json!({"query": {"source_ref": marker("capture", json!(["ref"]))}});
    let scope = json!({
        "source_id": id(&source), "stream": "fixture", "purpose": "routine", "parameters": parameters,
    });
    let progress = || {
        success(&direct(
            &case,
            EDITOR,
            &[Read],
            "get_source_progress",
            &scope,
        ))
        .clone()
    };
    let before = case.events().await;
    let previous = progress();
    let mut args = batch(
        "scan-and-finish",
        vec![
            make(
                "observation",
                Some("capture"),
                json!({"source_ref": source["ref"]}),
                json!({}),
            ),
            child(
                "record_scan",
                None,
                json!({"report": {
                    "source_ref": source["ref"], "stream": "fixture", "purpose": "routine",
                    "parameters": parameters, "outcome": "complete", "coverage": "Fixture stream fully read",
                    "observation_refs": [marker("capture", json!(["ref"]))],
                    "progress": {
                        "expected_progress_revision": 0, "cursor_after": "provider/café",
                        "progress_mode": "boundary", "progress_note": "Begin fixture scan"
                    }
                }}),
            ),
            child(
                "finish_goal",
                None,
                json!({
                    "goal_id": id(&goal), "expected_revision": goal["ref"]["revision"],
                    "expected_guidance_revision": case.read(READ_GUIDANCE, &json!({})).await["revision"],
                    "completion_note": "Confirmed the fixture scan.",
                    "result_refs": [marker("capture", json!(["ref"]))]
                }),
            ),
        ],
    );
    assert_error(&apply(&case, ACTOR, &[Work], &args), "VALIDATION_ERROR");
    assert_eq!(case.events().await, before);
    assert_eq!(progress(), previous);
    assert_eq!(case.get(id(&goal), None).await, item_value(&goal));
    assert_eq!(case.get(id(&task), None).await, item_value(&task));
    assert_eq!(case.list(json!({"kind": "observation"})).await, json!([]));
    assert_missing_receipt(&case, ACTOR, "scan-and-finish").await;

    args["operations"].as_array_mut().unwrap().insert(2, child("set_state", None, json!({
        "item_id": id(&task), "expected_revision": task["ref"]["revision"], "state": "cancelled"
    })));
    let reply = apply(&case, ACTOR, &[Work], &args);
    let [capture, scan, cancelled, done] = results(&reply) else {
        panic!("expected capture, scan, cancellation, and Goal completion");
    };
    assert_eq!(scan["report"]["observation_refs"], json!([capture["ref"]]));
    assert_eq!(scan["report"]["parameters"], parameters);
    assert_eq!(scan["progress"], progress());
    assert_eq!(progress()["progress_revision"], 1);
    assert_eq!(progress()["cursor"], "provider/café");
    assert_eq!(cancelled["item"]["state"], "cancelled");
    assert_eq!(done["item"]["state"], "done");
    assert_eq!(
        done["item"]["fields"]["result_refs"],
        json!([capture["ref"]])
    );
    let after = case.events().await;
    let events = new_events(&before, &after);
    assert_eq!(events.len(), 4);
    assert_eq!(events[1]["subject_type"], "source_observation");
    assert_item_event(&events[0], capture, "create");
    assert_item_event(&events[2], cancelled, "state_change");
    assert_item_event(&events[3], done, "state_change");
    assert_range(&reply, "scan-and-finish", events);

    let mut next_scan = args["operations"][1].clone();
    next_scan["args"]["report"]["observation_refs"] = json!([capture["ref"]]);
    next_scan["args"]["report"]["progress"] = json!({
        "expected_progress_revision": 1, "cursor_after": "provider/next",
        "progress_mode": "continue", "progress_note": ""
    });
    let args = batch("scan-only", vec![next_scan]);
    let reply = apply(&case, ACTOR, &[Work], &args);
    assert_eq!(results(&reply)[0]["progress"], progress());
    assert_eq!(progress()["progress_revision"], 2);
    assert_eq!(reply["receipt"]["commit_seq"], Value::Null);
    assert!(reply["receipt"]["seq_range"].is_null());
    assert_eq!(
        recover(&case, ACTOR, &[Read, Work], "scan-only").await,
        reply
    );
    assert_replay(&apply(&case, ACTOR, &[Work], &args), &reply);
    assert_eq!(case.events().await, after);
}

#[tokio::test]
async fn test_cv_030_validates_batch_shape_and_rejects_excluded_operations() {
    let case = initialized();
    let claim = claim_task(&case);
    let before = case.events().await;
    let first = make("observation", Some("capture"), json!({}), json!({}));
    for operations in [
        json!([]),
        json!(vec![make("observation", None, json!({}), json!({})); 51]),
        json!([first, {"op": "create_item", "args": [], "as": "second"}]),
        json!([first, {"op": "create_item", "args": first["args"], "as": "capture"}]),
        json!([first, {"op": "create_item", "args": first["args"], "as": "A"}]),
        json!([first, {"op": "create_item", "args": first["args"], "as": "a".repeat(65)}]),
        json!([first, {"op": "create_item", "args": first["args"], "extra": true}]),
        json!([first, {"op": "create_item"}]),
        json!([first, {"args": first["args"]}]),
        json!([
            first,
            child(
                "create_item",
                None,
                creation("observation", "child-request", json!({}), json!({}))
            )
        ]),
    ] {
        let args = json!({"request_id": "invalid-shape", "operations": operations});
        assert_error(&apply(&case, ACTOR, ALL, &args), "VALIDATION_ERROR");
    }
    for key in [String::new(), "a".repeat(257)] {
        assert_error(
            &apply(&case, ACTOR, ALL, &batch(&key, vec![first.clone()])),
            "VALIDATION_ERROR",
        );
    }
    let extra = json!({"request_id": "invalid-shape", "operations": [first], "extra": true});
    assert_error(&apply(&case, ACTOR, ALL, &extra), "VALIDATION_ERROR");

    let authority = json!({
        "task_id": claim["task_ref"]["id"], "attempt_id": claim["attempt_id"], "token": claim["token"]
    });
    let mut release = authority.clone();
    release["disposition"] = json!("ready");
    release["note"] = json!("Would release the current claim");
    for (operation, args) in [
        ("apply_batch", json!({"operations": [first]})),
        ("claim_next_task", json!({"capabilities": []})),
        ("renew_claim", authority),
        ("release_claim", release),
        (
            "revise_guidance",
            json!({"expected_revision": 1, "body": "Would revise guidance"}),
        ),
        ("get_item", json!({"item_id": claim["task_ref"]["id"]})),
        ("changes", json!({"subscription": CONSUMER, "filters": {}})),
        ("save_script", json!({})),
        ("run_script", json!({})),
    ] {
        let args = batch(
            "excluded-child",
            vec![first.clone(), child(operation, None, args)],
        );
        let rejected = apply(&case, ACTOR, ALL, &args);
        assert_error(&rejected, "VALIDATION_ERROR");
    }
    for call in [
        "ctx.apply_batch({}, request_id='invalid-shape')",
        "ctx.apply_batch([], 'invalid-shape')",
        "ctx.apply_batch([], request_id=17)",
    ] {
        let script = format!("{CREATE}\n{call}");
        let args = creation("observation", "before-bad-call", json!({}), json!({}));
        let report = case.execution(ACTOR, ALL, &script, &args).await;
        assert_eq!(report["status"], "failed", "{call}: {report}");
        assert_eq!(report["error"]["code"], "TYPING_ERROR", "{call}: {report}");
        assert_eq!(report["receipts"], json!([]));
    }
    assert_eq!(case.events().await, before);
    assert_eq!(case.list(json!({"kind": "observation"})).await, json!([]));
    for key in [
        "invalid-shape",
        "child-request",
        "excluded-child",
        "before-bad-call",
    ] {
        assert_missing_receipt(&case, ACTOR, key).await;
    }

    let operations = (0..50)
        .map(|index| {
            make(
                "observation",
                Some(&format!("o{index:063}")),
                json!({}),
                json!({"title": format!("Capture {index}")}),
            )
        })
        .collect();
    let request = "a".repeat(256);
    let report = case
        .cli(ACTOR, &[Work], APPLY, &batch(&request, operations))
        .await;
    assert_execution_receipt(&report);
    let rows = results(&report["value"]);
    assert_eq!(rows.len(), 50);
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(row["item"]["title"], format!("Capture {index}"));
    }
    let page = case
        .read(
            "ctx.changes('batch-count', filters={}, limit=100)",
            &Value::Null,
        )
        .await;
    let events = new_events(&before, &page["items"]);
    assert_eq!(events.len(), 50);
    assert_range(&report["value"], &request, events);
}

#[tokio::test]
async fn test_cv_030_resolves_only_typed_backward_markers() {
    let case = initialized();
    let existing = seed(
        &case,
        Work,
        &creation("observation", "existing", json!({}), json!({})),
    );
    let prior = make(
        "assessment",
        Some("prior"),
        json!({"basis": [existing["ref"]]}),
        json!({}),
    );
    let after = |reference: Value| {
        make(
            "assessment",
            Some("later"),
            json!({"basis": [reference]}),
            json!({}),
        )
    };
    let before = case.events().await;
    for reference in [
        marker("later", json!(["ref"])),
        marker("missing", json!(["ref"])),
        marker("prior", json!(["ref", "id"])),
        marker("prior", json!(["ref", "missing"])),
        marker("prior", json!(["item", "fields", "basis", 1])),
        marker("prior", json!(["item", "fields", "basis", -1])),
        marker("prior", json!(["item", "fields", "basis", "0"])),
        marker("prior", json!(["item", "fields", "basis", true])),
        marker(
            "prior",
            json!(["item", "fields", "basis", 0, "id", "x", "x", "x", "x"]),
        ),
        json!({"$result": "prior", "path": ["ref"], "extra": true}),
        json!({"$result": "prior"}),
        // Even a marker that would reconstruct a real exact ref must stand for the whole ref.
        json!({
            "vault_id": existing["ref"]["vault_id"], "revision": 1,
            "id": marker("prior", json!(["item", "fields", "basis", 0, "id"])),
        }),
    ] {
        let args = batch("invalid-marker", vec![prior.clone(), after(reference)]);
        assert_error(&apply(&case, ACTOR, &[Work], &args), "VALIDATION_ERROR");
    }
    for args in [
        batch(
            "invalid-marker",
            vec![after(marker("prior", json!(["ref"]))), prior.clone()],
        ),
        batch(
            "invalid-marker",
            vec![
                prior.clone(),
                make(
                    "assessment",
                    None,
                    json!({"basis": []}),
                    json!({"body": marker("prior", json!(["item", "body"]))}),
                ),
            ],
        ),
        batch(
            "invalid-marker",
            vec![
                prior.clone(),
                child(
                    "revise_item",
                    None,
                    json!({
                        "item_id": marker("prior", json!(["ref", "id"])),
                        "expected_revision": marker("prior", json!(["item", "id"])),
                        "changes": {"body": "Revised assessment"}
                    }),
                ),
            ],
        ),
        batch(
            "invalid-marker",
            vec![
                prior.clone(),
                make(
                    "task",
                    None,
                    json!({
                        "goal_id": marker("prior", json!(["ref", "id"])), "dependencies": [],
                        "basis": [], "required_capabilities": [], "priority": 0
                    }),
                    json!({"work_key": "bad-owner"}),
                ),
            ],
        ),
    ] {
        assert_error(&apply(&case, ACTOR, &[Work], &args), "VALIDATION_ERROR");
    }
    assert_eq!(case.events().await, before);
    assert_eq!(case.list(json!({"kind": "assessment"})).await, json!([]));
    assert_missing_receipt(&case, ACTOR, "invalid-marker").await;

    let args = batch(
        "list-path",
        vec![
            prior,
            after(marker("prior", json!(["item", "fields", "basis", 0]))),
        ],
    );
    let report = case.cli(ACTOR, &[Work], APPLY, &args).await;
    let [first, second] = results(&report["value"]) else {
        panic!("expected two assessments");
    };
    assert_eq!(first["item"]["fields"]["basis"], json!([existing["ref"]]));
    assert_eq!(second["item"]["fields"]["basis"], json!([existing["ref"]]));
    assert_ne!(first["ref"], second["ref"]);
}

#[tokio::test]
async fn test_cv_030_enforces_the_inclusive_compact_utf8_batch_budget() {
    const MAX_BYTES: usize = 512 * 1024;
    // Construct the payload inside Monty to use the batch limit with default CLI bindings.
    let script = format!(
        r#"
base = 'é' * args['characters']
args['operations'][0]['args']['body'] = base + 'x' * args['first']
args['operations'][1]['args']['body'] = base + 'x' * args['second']
{APPLY}
"#
    );
    let case = initialized();
    let base = "é".repeat(127 * 1024);
    let mut args = batch(
        "byte-limit",
        vec![
            make("observation", None, json!({}), json!({"body": base})),
            make("observation", None, json!({}), json!({"body": base})),
        ],
    );
    let padding = MAX_BYTES - args.to_string().len();
    for (index, count) in [padding / 2, padding - padding / 2].into_iter().enumerate() {
        args["operations"][index]["args"]["body"] = json!(format!("{base}{}", "x".repeat(count)));
        assert!(base.len() + count < 256 * 1024);
    }
    assert_eq!(args.to_string().len(), MAX_BYTES);
    let mut too_large = args.clone();
    let body = too_large["operations"][1]["args"]["body"].as_str().unwrap();
    too_large["operations"][1]["args"]["body"] = json!(format!("{body}x"));
    assert_eq!(too_large.to_string().len(), MAX_BYTES + 1);

    let report = apply(&case, ACTOR, &[Work], &too_large);
    assert_eq!(
        report["error"]["code"], "BUDGET_EXCEEDED",
        "oversized batch returned ok={}",
        report["ok"]
    );
    assert_rejected_report(
        &case
            .cli(
                ACTOR,
                &[Work],
                &script,
                &budget_guest_args(&args, padding, true),
            )
            .await,
        "BUDGET_EXCEEDED",
    );
    assert_missing_receipt(&case, ACTOR, "byte-limit").await;
    assert_eq!(case.events().await, json!([]));
    assert_eq!(case.list(json!({})).await, json!([]));

    let accepted = apply(&case, ACTOR, &[Work], &args);
    for (index, value) in results(&accepted).iter().enumerate() {
        assert!(value["item"]["body"] == args["operations"][index]["args"]["body"]);
    }
    assert_eq!(results(&accepted).len(), 2);
    let feed = case.events().await;
    assert_eq!(feed.as_array().unwrap().len(), 2);
    assert!(recover(&case, ACTOR, &[Read, Work], "byte-limit").await == accepted);
    let replay = case
        .cli(
            ACTOR,
            &[Work],
            &script,
            &budget_guest_args(&args, padding, false),
        )
        .await;
    assert_replay(&replay["value"], &accepted);
    assert_execution_receipt(&replay);
    assert_eq!(case.events().await, feed);
}

fn budget_guest_args(args: &Value, padding: usize, exceed: bool) -> Value {
    let mut small = args.clone();
    for child in small["operations"].as_array_mut().unwrap() {
        child["args"]["body"] = Value::Null;
    }
    small["characters"] = json!(127 * 1024);
    small["first"] = json!(padding / 2);
    small["second"] = json!(padding - padding / 2 + usize::from(exceed));
    small
}

struct Planner {
    concern: Value,
    input: Value,
    scope: Value,
    review_query: Value,
    commands: Vec<Value>,
}

impl Planner {
    fn new(case: &VaultCase) -> Self {
        let concern = seed(
            case,
            Policy,
            &creation(
                "concern",
                "planner-policy",
                json!({"source_ids": [], "scope": {}}),
                json!({}),
            ),
        );
        let input = seed(
            case,
            Work,
            &creation("observation", "planner-input", json!({}), json!({})),
        );
        let filters = json!({"kind": "observation"});
        let scope =
            json!({"consumer": CONSUMER, "filters": filters, "processor_version": "triage-v1"});
        let page = direct(
            case,
            EDITOR,
            &[Read],
            "changes",
            &json!({
                "subscription": CONSUMER, "filters": filters,
            }),
        );
        let goal = make(
            "goal",
            Some("goal"),
            json!({"concern_refs": [concern["ref"]], "basis": [input["ref"]]}),
            json!({"work_key": "planner-goal"}),
        );
        let task = make(
            "task",
            None,
            json!({
                "goal_id": marker("goal", json!(["item", "id"])), "dependencies": [],
                "basis": [input["ref"]], "required_capabilities": [], "priority": 10
            }),
            json!({"work_key": "planner-task"}),
        );
        let review = child(
            "record_review",
            None,
            json!({"review": {
                "concern_ref": concern["ref"], "input_refs": [input["ref"]], "decision": "goals",
                "goal_refs": [marker("goal", json!(["ref"]))],
                "rationale": "The observed issue warrants follow-up.",
                "supersedes_review_ids": [],
            }}),
        );
        let mut checkpoint = scope.clone();
        checkpoint["expected_version"] = json!(0);
        checkpoint["cursor"] = success(&page)["checkpoint_cursor"].clone();
        let review_query = json!({"concern_id": id(&concern)});
        Self {
            concern,
            input,
            scope,
            review_query,
            commands: vec![
                goal,
                task,
                review,
                child("put_checkpoint", None, checkpoint),
            ],
        }
    }
}

fn initialized() -> VaultCase {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    case
}

fn seed(case: &VaultCase, grant: VaultGrant, args: &Value) -> Value {
    success(&direct(case, ACTOR, &[grant], "create_item", args)).clone()
}

fn task_creation(goal: &Value, key: &str) -> Value {
    creation(
        "task",
        key,
        json!({
            "goal_id": id(goal), "dependencies": [], "basis": [],
            "required_capabilities": [], "priority": 0,
        }),
        json!({"work_key": key}),
    )
}

fn claim_task(case: &VaultCase) -> Value {
    let goal = seed(
        case,
        Work,
        &work_identity::goal_creation("worker-goal", "worker-goal"),
    );
    let task = seed(case, Work, &task_creation(&goal, "worker-task"));
    let reply = direct(
        case,
        ACTOR,
        &[Work],
        "claim_next_task",
        &json!({
            "capabilities": [], "lease_seconds": 3600, "request_id": "worker-claim",
        }),
    );
    let claim = success(&reply);
    assert_eq!(claim["task_ref"]["id"], id(&task));
    claim.clone()
}

fn make(kind: &str, alias: Option<&str>, fields: Value, options: Value) -> Value {
    let mut args = creation(kind, "", fields, options);
    args.as_object_mut().unwrap().remove("request_id");
    child("create_item", alias, args)
}

fn child(op: &str, alias: Option<&str>, args: Value) -> Value {
    let mut command = json!({"op": op, "args": args});
    if let Some(alias) = alias {
        command["as"] = json!(alias);
    }
    command
}

fn marker(alias: &str, path: Value) -> Value {
    json!({"$result": alias, "path": path})
}

fn batch(request: &str, operations: Vec<Value>) -> Value {
    json!({"request_id": request, "operations": operations})
}

fn apply(case: &VaultCase, actor: &str, grants: &[VaultGrant], args: &Value) -> Value {
    direct(case, actor, grants, "apply_batch", args)
}

fn results(reply: &Value) -> &[Value] {
    success(reply)["results"]
        .as_array()
        .expect("ordered child values")
}

fn new_events<'a>(before: &Value, after: &'a Value) -> &'a [Value] {
    let before = before.as_array().unwrap();
    let after = after.as_array().unwrap();
    assert!(after.starts_with(before), "batch changed previous events");
    let added = &after[before.len()..];
    let previous = before
        .last()
        .map_or(0, |event| event["seq"].as_u64().unwrap());
    for (index, event) in added.iter().enumerate() {
        assert_eq!(event["seq"].as_u64(), Some(previous + index as u64 + 1));
    }
    added
}

fn assert_item_event(event: &Value, result: &Value, change: &str) {
    assert_eq!(event["subject_type"], "item");
    assert_eq!(event["id"], id(result));
    assert_eq!(event["kind"], result["item"]["kind"]);
    assert_eq!(event["revision"], result["ref"]["revision"]);
    assert_eq!(event["change"], change);
}

fn assert_range(reply: &Value, request: &str, events: &[Value]) {
    let receipt = &reply["receipt"];
    let first = &events.first().unwrap()["seq"];
    let last = &events.last().unwrap()["seq"];
    assert_eq!(receipt["request_id"], request);
    assert_eq!(receipt["operation"], "apply_batch");
    assert_eq!(receipt["changed"], true);
    assert_eq!(receipt["replayed"], false);
    assert_eq!(receipt["commit_seq"], *last);
    assert_eq!(receipt["seq_range"], json!({"first": first, "last": last}));
}

fn assert_execution_receipt(report: &Value) {
    let [confirmed] = report["receipts"].as_array().unwrap().as_slice() else {
        panic!("expected one outer execution receipt");
    };
    for key in [
        "request_id",
        "operation",
        "replayed",
        "changed",
        "commit_seq",
    ] {
        assert_eq!(confirmed[key], report["value"]["receipt"][key]);
    }
    assert_eq!(report["unresolved_request_ids"], json!([]));
}

fn assert_rejected_report(report: &Value, code: &str) {
    assert_error(&report["value"], code);
    assert_eq!(report["receipts"], json!([]));
    assert_eq!(report["unresolved_request_ids"], json!([]));
}

async fn assert_missing_receipt(case: &VaultCase, actor: &str, request: &str) {
    let args = json!({"request_id": request});
    let report = case.cli(actor, ALL, RECEIPT, &args).await;
    assert_rejected_report(&report, "NOT_FOUND");
}

async fn recover(case: &VaultCase, actor: &str, grants: &[VaultGrant], request: &str) -> Value {
    let args = json!({"request_id": request});
    let report = case.cli(actor, grants, RECEIPT, &args).await;
    assert_eq!(report["receipts"], json!([]));
    assert_eq!(report["value"].get("receipt"), Some(&Value::Null));
    let stored = success(&report["value"]);
    json!({"ok": true, "value": stored["value"], "receipt": stored["receipt"]})
}

async fn assert_worker_rollback(
    case: &VaultCase,
    task: &Value,
    claim_query: &Value,
    feed: &Value,
    context: &Value,
    request: &str,
) {
    let item_args = json!({"item_id": id(task)});
    let current = case.ok(EDITOR, &[Read], GET, &item_args).await;
    assert_eq!(current, *task);
    let revision = task["ref"]["revision"].as_u64().unwrap();
    assert_eq!(case.get(id(task), Some(revision)).await, *task);
    assert_error(
        &case
            .call(
                &[Read],
                GET,
                &json!({"item_id": id(task), "revision": revision + 1}),
            )
            .await,
        "NOT_FOUND",
    );
    let status = case.ok(ACTOR, &[Read], CLAIM_STATUS, claim_query).await;
    assert_eq!(status["status"], "current");
    assert_eq!(status["owned_by_caller"], true);
    assert_eq!(
        case.ok(EDITOR, &[Read], CONTEXT, claim_query).await,
        *context
    );
    assert_eq!(case.list(json!({"kind": "observation"})).await, json!([]));
    assert_eq!(case.events().await, *feed);
    assert_missing_receipt(case, ACTOR, request).await;
    assert_missing_receipt(case, ACTOR, "result").await;
}
