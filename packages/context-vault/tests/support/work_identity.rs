use super::*;

#[tokio::test]
async fn test_cv_013_compares_original_goal_and_task_intent_after_editing() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let first = case.create(Work, "observation", json!({}), json!({})).await;
    let second = case.create(Work, "observation", json!({}), json!({})).await;
    let concern = case
        .create(
            Policy,
            "concern",
            json!({"source_ids": [], "scope": {}}),
            json!({}),
        )
        .await;
    let goal_args = creation(
        "goal",
        "plan-goal",
        json!({"concern_refs": [concern["ref"]], "basis": [first["ref"], second["ref"]]}),
        json!({"work_key": "review", "tags": ["triage", "review"],
               "related_to": [id(&first), id(&second)]}),
    );
    let created_goal = case.call(&[Work], CREATE, &goal_args).await;
    let goal = success(&created_goal);
    let task_args = creation(
        "task",
        "plan-task",
        task_fields(id(goal), json!([]), json!([first["ref"], second["ref"]])),
        json!({"work_key": "review", "summary": "Initial task preview"}),
    );
    let created_task = case.call(&[Work], CREATE, &task_args).await;
    let task = success(&created_task);

    let revised_goal = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(
                goal,
                "edit-goal",
                json!({"body": EDIT, "tags": ["refined"]}),
            ),
        )
        .await;
    let revised_task = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(
                task,
                "edit-task",
                json!({"body": EDIT, "summary": "New task preview"}),
            ),
        )
        .await;
    assert_eq!(revised_goal["ref"], exact(goal, 2));
    assert_eq!(revised_task["ref"], exact(task, 2));
    let events = case.events().await;

    let mut equivalent_goal = goal_args.clone();
    equivalent_goal["state"] = json!("active");
    equivalent_goal["summary"] = Value::Null;
    equivalent_goal["fields"]["basis"] = json!([second["ref"], first["ref"], second["ref"]]);
    equivalent_goal["fields"]["concern_refs"] = json!([concern["ref"], concern["ref"]]);
    equivalent_goal["tags"] = json!(["review", "triage", "review"]);
    equivalent_goal["related_to"] = json!([id(&second), id(&first), id(&first)]);
    let mut equivalent_task = task_args.clone();
    equivalent_task["state"] = json!("ready");
    equivalent_task["tags"] = json!([]);
    equivalent_task["related_to"] = json!([]);
    equivalent_task["fields"]["basis"] = json!([second["ref"], first["ref"], second["ref"]]);
    equivalent_task["fields"]["required_capabilities"] = json!(["issue-reader", "issue-reader"]);
    for (original_args, equivalent, original, revised) in [
        (&goal_args, &equivalent_goal, &created_goal, &revised_goal),
        (&task_args, &equivalent_task, &created_task, &revised_task),
    ] {
        let reused = case.cli(EDITOR, &[Work], CREATE, equivalent).await;
        assert_match(&reused["value"], revised, "work_key");
        let receipt = &reused["value"]["receipt"];
        assert_eq!(receipt["request_id"], equivalent["request_id"]);
        assert_eq!(receipt["changed"], false);
        assert_eq!(receipt.get("commit_seq"), Some(&Value::Null));
        let stored = case.cli(EDITOR, &[Read, Work], RECEIPT, equivalent).await;
        assert_eq!(
            success(&stored["value"]),
            &json!({"value": reused["value"]["value"], "receipt": receipt})
        );
        assert_replay(&case.call(&[Work], CREATE, original_args).await, original);
        assert_eq!(case.get(id(revised), None).await, *revised);
        assert_eq!(
            case.get(id(revised), Some(1)).await,
            item_value(success(original)),
        );
    }

    let mut explicit_goal = goal_args;
    explicit_goal["state"] = json!("active");
    for (original, revised, changes) in [
        (
            &explicit_goal,
            &revised_goal,
            vec![
                ("/title", json!("Other goal title")),
                ("/body", json!(EDIT)), // Matching today's body does not match the original intent.
                ("/state", json!("paused")),
                ("/tags", json!(["triage"])),
                ("/fields/basis", json!([first["ref"]])),
                ("/fields/concern_refs", json!([])),
                ("/related_to", json!([id(&first)])),
            ],
        ),
        (
            &task_args,
            &revised_task,
            vec![
                ("/summary", json!("New task preview")),
                ("/fields/priority", json!(18)),
                ("/fields/required_capabilities", json!(["other-capability"])),
                ("/fields/not_before", json!("2026-12-02T00:00:00Z")),
            ],
        ),
    ] {
        for (index, (pointer, value)) in changes.into_iter().enumerate() {
            let mut different = original.clone();
            different["request_id"] = json!(format!("different-{index}"));
            *different.pointer_mut(pointer).unwrap() = value;
            let conflict = direct(&case, EDITOR, &[Work], "create_item", &different);
            assert_conflict(&conflict, "WORK_KEY_CONFLICT", &revised["ref"]);
        }
    }
    assert_eq!(case.events().await, events);
}

#[tokio::test]
async fn test_cv_013_lookup_resolves_current_work_by_kind_vault_and_goal_scope() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let goal = make_goal(&case, "shared").await;
    let second = make_goal(&case, "other-owner").await;
    let mut expected = Vec::new();
    for owner in [&goal, &second] {
        let task = case
            .create(
                Work,
                "task",
                task_fields(id(owner), json!([]), json!([])),
                json!({"work_key": "shared"}),
            )
            .await;
        assert_eq!(task["created"], true);
        expected.push((
            json!({"kind": "task", "work_key": "shared", "goal_id": id(owner)}),
            task,
        ));
    }
    assert_ne!(id(&expected[0].1), id(&expected[1].1));
    let current_goal = case.transition(Work, &goal, "paused", "pause-goal").await;
    expected.push((json!({"kind": "goal", "work_key": "shared"}), current_goal));

    let other_vault = VaultCase::new();
    VaultStore::initialize(&other_vault.vault).unwrap();
    let other_goal = make_goal(&other_vault, "shared").await;
    assert_ne!(other_goal["ref"]["vault_id"], goal["ref"]["vault_id"]);
    expected.push((json!({"kind": "goal", "work_key": "shared"}), other_goal));

    for (index, (args, item)) in expected.iter().enumerate() {
        let vault = if index == 3 { &other_vault } else { &case };
        let direct_read = direct(vault, EDITOR, &[Read], "lookup_work", args);
        assert_eq!(direct_read.get("receipt"), Some(&Value::Null));
        assert_eq!(item_value(success(&direct_read)), item_value(item));
        let cli_read = vault.cli(EDITOR, &[Read], LOOKUP, args).await;
        assert_eq!(cli_read["value"], direct_read);
        assert_eq!(cli_read["receipts"], json!([]));
        assert_error(
            &direct(vault, EDITOR, &[Work, Policy], "lookup_work", args),
            "CAPABILITY_DENIED",
        );
        assert_error(
            &vault.call(&[Work, Policy], LOOKUP, args).await,
            "CAPABILITY_DENIED",
        );
    }
    let absent = json!({"kind": "task", "work_key": "other-owner", "goal_id": id(&goal)});
    assert_error(&case.call(&[Read], LOOKUP, &absent).await, "NOT_FOUND");
    for invalid in [
        json!({"kind": "observation", "work_key": "shared"}),
        json!({"kind": "task", "work_key": "shared"}),
        json!({"kind": "goal", "work_key": "shared", "goal_id": id(&goal)}),
    ] {
        assert_error(
            &case.call(&[Read], LOOKUP, &invalid).await,
            "VALIDATION_ERROR",
        );
    }
    let bad_type = case
        .execution(ACTOR, &[Read], "ctx.lookup_work('goal', 17)", &Value::Null)
        .await;
    assert_eq!(bad_type["status"], "failed");
    assert_eq!(bad_type["error"]["code"], "TYPING_ERROR");
}

#[tokio::test]
async fn test_cv_013_terminal_work_keeps_its_key_and_rejects_reopening_and_new_tasks() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let goal_args = goal_creation("create-goal", "keep-goal");
    let created_goal = case.call(&[Work], CREATE, &goal_args).await;
    let goal = success(&created_goal);
    let task_args = creation(
        "task",
        "create-task",
        task_fields(id(goal), json!([]), json!([])),
        json!({"work_key": "keep-task"}),
    );
    let created_task = case.call(&[Work], CREATE, &task_args).await;
    let task = success(&created_task);
    let task_terminal = case
        .transition(Work, task, "cancelled", "cancel-task")
        .await;
    let goal_terminal = case
        .transition(Work, goal, "cancelled", "cancel-goal")
        .await;
    let events = case.events().await;

    for (args, created, terminal, reopen) in [
        (&goal_args, &created_goal, &goal_terminal, "active"),
        (&task_args, &created_task, &task_terminal, "ready"),
    ] {
        reject(
            &case
                .call(&[Work], STATE, &transition(terminal, reopen, "reopen"))
                .await,
        );
        reject(
            &case
                .call(
                    &[Work],
                    REVISE,
                    &edit(terminal, "redefine", json!({"body": EDIT})),
                )
                .await,
        );
        assert_eq!(case.get(id(terminal), None).await, *terminal);
        assert_eq!(terminal["item"]["work_key"], args["work_key"]);
        assert_eq!(terminal["item"]["state"], "cancelled");

        let mut different = args.clone();
        different["request_id"] = json!("unauthorized-conflict");
        different["body"] = json!(EDIT);
        assert_error(
            &case.cli(EDITOR, &[Read, Policy], CREATE, &different).await["value"],
            "CAPABILITY_DENIED",
        );
        assert_conflict(
            &case.cli(EDITOR, &[Work], CREATE, &different).await["value"],
            "WORK_KEY_CONFLICT",
            &terminal["ref"],
        );
        let reused = case.cli(EDITOR, &[Work], CREATE, args).await;
        assert_match(&reused["value"], terminal, "work_key");
        assert_replay(&case.call(&[Work], CREATE, args).await, created);
        let lookup = json!({
            "kind": args["kind"], "work_key": args["work_key"], "goal_id": args["fields"]["goal_id"],
        });
        assert_eq!(item_value(&case.read(LOOKUP, &lookup).await), *terminal);
    }

    let mut new_child = task_args;
    new_child["work_key"] = json!("late-child");
    new_child["request_id"] = json!("late-child");
    reject(&case.call(&[Work], CREATE, &new_child).await);
    assert_ids(
        &case
            .list(json!({"kind": "task", "goal_id": id(goal)}))
            .await,
        &[id(task)],
    );
    assert_error(
        &case.call(&[Read, Work], RECEIPT, &new_child).await,
        "NOT_FOUND",
    );
    assert_eq!(case.events().await, events);
}

pub(super) fn goal_creation(request_id: &str, key: &str) -> Value {
    creation(
        "goal",
        request_id,
        json!({"concern_refs": [], "basis": []}),
        json!({"work_key": key}),
    )
}

async fn make_goal(case: &VaultCase, key: &str) -> Value {
    case.ok(ACTOR, &[Work], CREATE, &goal_creation(key, key))
        .await
}
