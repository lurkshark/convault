use super::*;

pub(super) fn coordination_task_fields(goal: &Value, extra: Value) -> Value {
    let mut fields = json!({"goal_id": id(goal), "dependencies": [], "basis": [],
        "required_capabilities": [], "priority": 0});
    fields
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    fields
}

#[tokio::test]
async fn test_cv_044_goal_totals_survive_detail_omissions_and_blocking_intervals() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let goal = case
        .create(
            Work,
            "goal",
            json!({"concern_refs": [], "basis": []}),
            json!({"work_key": "m5-goal"}),
        )
        .await;
    let state = |task: &Value, state: &str, key: &str, note: &str| {
        success(&direct(
            &case,
            EDITOR,
            &[Work],
            "set_state",
            &json!({
                "item_id": id(task), "expected_revision": task["ref"]["revision"],
                "state": state, "request_id": key, "note": note,
            }),
        ))
        .clone()
    };
    let candidate = case
        .create(
            Work,
            "task",
            coordination_task_fields(&goal, json!({})),
            json!({"work_key": "m5-blocker"}),
        )
        .await;
    let first = state(&candidate, "blocked", "m5-first-block", "Old blocker");
    let ready = state(&first, "ready", "m5-unblock", "Access was restored");
    let blocked = state(
        &ready,
        "blocked",
        "m5-block-again",
        "Reason: approval pending\nUnblock when: review is approved.",
    );
    let legacy = case
        .create(
            Work,
            "task",
            coordination_task_fields(&goal, json!({})),
            json!({"work_key": "m5-legacy", "state": "blocked"}),
        )
        .await;
    for i in 0..22 {
        let task = creation(
            "task",
            &format!("m5-ready-{i}"),
            coordination_task_fields(&goal, json!({"not_before": "2090-01-01T00:00:00Z"})),
            json!({"work_key": format!("m5-ready-{i}")}),
        );
        success(&direct(&case, ACTOR, &[Work], "create_item", &task));
    }
    let discard = case
        .create(
            Work,
            "task",
            coordination_task_fields(&goal, json!({})),
            json!({"work_key": "m5-cancelled"}),
        )
        .await;
    state(&discard, "cancelled", "m5-cancel", "");
    let feed = success(&direct(
        &case,
        ACTOR,
        &[Read],
        "changes",
        &json!({
            "subscription": "m5-context-snapshot", "filters": {}, "limit": 50,
        }),
    ))
    .clone();
    let get_context = "ctx.get_context(args['item_id'], max_bytes=args['max_bytes'])";
    let full = case
        .ok(
            ACTOR,
            &[Read],
            get_context,
            &json!({
                "item_id": id(&goal), "max_bytes": 65536,
            }),
        )
        .await;
    assert_eq!(full["subject_ref"], goal["ref"]);
    assert_eq!(full["snapshot_seq"], feed["high_water"]);
    assert_eq!(
        full["items"][0]["revision"],
        full["subject_ref"]["revision"]
    );
    assert_eq!(full["task_totals"]["total"], 25);
    assert_eq!(full["task_totals"]["cancelled"], 1);
    let bytes = serde_json::to_vec(&full).unwrap().len();
    assert!(bytes <= 65536);
    assert_eq!(full["budget_bytes"], bytes);
    assert_eq!(full["task_totals"]["unfinished"], 24);
    assert_eq!(full["task_totals"]["blocked"], 2);
    assert_eq!(full["task_totals"]["ready"], 22);
    assert!(full["checked_at"].as_str().unwrap().ends_with('Z'));
    let entries = full["tasks"].as_array().unwrap();
    assert!(entries.len() < 25);
    assert!(
        full["omissions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|omission| omission["section"] == "tasks"
                && omission["count"] == 25 - entries.len())
    );
    let owned = case
        .list(json!({"kind": "task", "goal_id": id(&goal)}))
        .await;
    let owned = owned.as_array().unwrap();
    assert_eq!(owned.len(), 25);
    for entry in entries {
        assert!(
            owned
                .iter()
                .any(|task| task["id"] == entry["task_ref"]["id"]
                    && task["revision"] == entry["task_ref"]["revision"])
        );
    }
    let omitted = owned
        .iter()
        .find(|task| {
            !entries
                .iter()
                .any(|entry| entry["task_ref"]["id"] == task["id"])
        })
        .unwrap();
    let detailed = case
        .ok(
            ACTOR,
            &[Read],
            get_context,
            &json!({
                "item_id": omitted["id"], "max_bytes": 65536,
            }),
        )
        .await;
    assert_eq!(detailed["subject_ref"]["revision"], omitted["revision"]);

    let note = &entries
        .iter()
        .find(|row| row["task_ref"] == blocked["ref"])
        .unwrap()["blocker"];
    assert_eq!(note["source"], "state_transition");
    assert_eq!(note["task_ref"], blocked["ref"]);
    assert_eq!(note["author"], EDITOR);
    assert_eq!(
        note["text"],
        "Reason: approval pending\nUnblock when: review is approved."
    );
    assert_eq!(note["explanation_unknown"], false);
    let excerpt = &entries
        .iter()
        .find(|row| row["task_ref"] == legacy["ref"])
        .unwrap()["blocker"];
    assert_eq!(excerpt["source"], "task_body");
    assert_eq!(excerpt["task_ref"], legacy["ref"]);
    assert_eq!(excerpt["explanation_unknown"], true);

    let individual = case
        .ok(
            ACTOR,
            &[Read],
            get_context,
            &json!({
                "item_id": id(&blocked), "max_bytes": 65536,
            }),
        )
        .await;
    assert_eq!(&individual["blocker"], note);

    let cleared = state(&blocked, "ready", "m5-clear", "");
    let unknown = state(&cleared, "blocked", "m5-empty", "");
    let task_context = case
        .ok(
            ACTOR,
            &[Read],
            get_context,
            &json!({
                "item_id": id(&unknown), "max_bytes": 65536,
            }),
        )
        .await;
    assert_eq!(task_context["blocker"]["source"], "task_body");
    assert_eq!(task_context["blocker"]["explanation_unknown"], true);
    assert!(
        !task_context["blocker"]
            .to_string()
            .contains("approval pending")
    );

    let tiny = case
        .call(
            &[Read],
            get_context,
            &json!({
                "item_id": id(&goal), "max_bytes": 1,
            }),
        )
        .await;
    assert_error(&tiny, "BUDGET_EXCEEDED");
}

#[tokio::test]
async fn test_cv_044_goal_projects_live_and_expired_claims_and_result_provenance() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let goal = case
        .create(
            Work,
            "goal",
            json!({"concern_refs": [], "basis": []}),
            json!({"work_key": "lease-goal"}),
        )
        .await;
    let task = case
        .create(
            Work,
            "task",
            coordination_task_fields(&goal, json!({})),
            json!({"work_key": "lease-task"}),
        )
        .await;
    let item_args = json!({"goal_id": id(&goal)});
    let claim_script = "ctx.claim_next_task(goal_id=args['goal_id'], capabilities=[], request_id='m5-lease', lease_seconds=60)";
    let claim_output = case
        .command(ACTOR, &[Work], claim_script, &item_args, &worker())
        .env("CV_TEST_NOW", "2030-01-01T00:00:00Z")
        .output()
        .await
        .unwrap();
    let claim_report = execution_report(claim_output);
    let claim = success(&claim_report["value"]);
    assert_eq!(claim["task_ref"]["id"], id(&task));
    let read_at = |instant: &str| {
        let mut command = case.command(
            EDITOR,
            &[Read],
            "ctx.get_context(args['goal_id'])",
            &item_args,
            &worker(),
        );
        command.env("CV_TEST_NOW", instant);
        command
    };
    let live_report = execution_report(read_at("2030-01-01T00:00:59Z").output().await.unwrap());
    let live = success(&live_report["value"]);
    assert_eq!(live["task_totals"]["claimed"], 1);
    assert_eq!(live["task_totals"]["live_claims"], 1);
    assert_eq!(live["task_totals"]["expired_claims"], 0);
    assert_eq!(live["tasks"][0]["claim"]["attempt_id"], claim["attempt_id"]);
    assert_eq!(live["tasks"][0]["claim"]["status"], "current");
    assert_eq!(
        live["tasks"][0]["claim"]["claim_pins"]["goal_ref"],
        goal["ref"]
    );
    assert!(!live.to_string().contains(claim["token"].as_str().unwrap()));
    let expired_report = execution_report(read_at("2030-01-01T00:01:00Z").output().await.unwrap());
    let expired = success(&expired_report["value"]);
    assert_eq!(expired["checked_at"], "2030-01-01T00:01:00Z");
    assert_eq!(expired["task_totals"]["live_claims"], 0);
    assert_eq!(expired["task_totals"]["expired_claims"], 1);
    assert_eq!(expired["tasks"][0]["claim"]["status"], "expired");

    let second = case
        .create(
            Work,
            "task",
            coordination_task_fields(&goal, json!({"priority": 10})),
            json!({"work_key": "result-task"}),
        )
        .await;
    let observation = case.create(Work, "observation", json!({}), json!({})).await;
    let claim_output = case.command(ACTOR, &[Work],
        "ctx.claim_next_task(goal_id=args['goal_id'], capabilities=[], request_id='m5-result-claim')",
        &item_args, &worker()).env("CV_TEST_NOW", "2030-01-01T00:01:00Z").output().await.unwrap();
    let second_report = execution_report(claim_output);
    let second_claim = success(&second_report["value"]);
    assert_eq!(second_claim["task_ref"]["id"], id(&second));
    let done_args = json!({"task_id": id(&second), "attempt_id": second_claim["attempt_id"],
        "token": second_claim["token"], "expected_revision": second_claim["task_ref"]["revision"],
        "result_note": "Recorded the provider result.", "result_refs": [observation["ref"]],
        "request_id": "m5-result-done"});
    let done = case.command(ACTOR, &[Work],
        "ctx.complete_task(args['task_id'], attempt_id=args['attempt_id'], token=args['token'], expected_revision=args['expected_revision'], result_note=args['result_note'], result_refs=args['result_refs'], request_id=args['request_id'])",
        &done_args, &worker()).env("CV_TEST_NOW", "2030-01-01T00:01:01Z").output().await.unwrap();
    let done = execution_report(done);
    let final_report = execution_report(read_at("2030-01-01T00:01:01Z").output().await.unwrap());
    let context = success(&final_report["value"]);
    assert_eq!(context["task_totals"]["done"], 1);
    let result = context["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["task_ref"] == success(&done["value"])["ref"])
        .unwrap();
    assert_eq!(result["result_refs"], json!([observation["ref"]]));
    assert!(
        result["result_excerpt"]["text"]
            .as_str()
            .unwrap()
            .contains("Recorded the provider result.")
    );
    assert_eq!(result["attempt_count"], 1);
    assert_eq!(result["latest_attempt"]["status"], "completed");
    assert_eq!(
        result["latest_attempt"]["attempt_id"],
        second_claim["attempt_id"]
    );
    assert_eq!(result["blocker"], Value::Null);
    assert!(
        !context
            .to_string()
            .contains(second_claim["token"].as_str().unwrap())
    );

    // The expired first Task is now the only candidate. A release note comes
    // from the settling attempt, with the Task revision produced by release.
    let reclaimed = case.command(ACTOR, &[Work],
        "ctx.claim_next_task(goal_id=args['goal_id'], capabilities=[], request_id='m5-reclaim')",
        &item_args, &worker()).env("CV_TEST_NOW", "2030-01-01T00:01:02Z").output().await.unwrap();
    let reclaimed = execution_report(reclaimed);
    let owned = success(&reclaimed["value"]);
    let release_args = json!({"task_id": id(&task), "attempt_id": owned["attempt_id"],
        "token": owned["token"]});
    let released = case.command(ACTOR, &[Work],
        "ctx.release_claim(args['task_id'], attempt_id=args['attempt_id'], token=args['token'], disposition='blocked', note='Reason: required input unavailable', request_id='m5-release-blocked')",
        &release_args, &worker()).env("CV_TEST_NOW", "2030-01-01T00:01:03Z").output().await.unwrap();
    let released = execution_report(released);
    let released_ref = &success(&released["value"])["ref"];
    let pack = case
        .ok(
            ACTOR,
            &[Read],
            "ctx.get_context(args['id'])",
            &json!({"id": id(&task)}),
        )
        .await;
    let blocker = &pack["blocker"];
    assert_eq!(blocker["source"], "attempt_close");
    assert_eq!(&blocker["task_ref"], released_ref);
    assert_eq!(blocker["attempt_id"], owned["attempt_id"]);
    assert_eq!(blocker["author"], ACTOR);
    assert_eq!(blocker["text"], "Reason: required input unavailable");
}
