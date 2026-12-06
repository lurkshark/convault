use super::*;

#[tokio::test]
async fn test_cv_010_round_trips_six_kinds_and_historical_relationships() {
    let case = VaultCase::new();
    let mut store = VaultStore::initialize(&case.vault).unwrap();
    let vault_id = store.info().unwrap().vault_id;
    let fixtures = records(&case).await;

    for (record, kind, prefix, state) in [
        (&fixtures.source, "source", "src_", "paused"),
        (&fixtures.observation, "observation", "obs_", "active"),
        (&fixtures.concern, "concern", "con_", "active"),
        (&fixtures.assessment, "assessment", "asm_", "active"),
        (&fixtures.goal, "goal", "gol_", "active"),
        (&fixtures.task, "task", "tsk_", "blocked"),
    ] {
        let item = &record["item"];
        let id = id(record);
        assert!(id.starts_with(prefix) && id.len() > prefix.len(), "{id}");
        assert_eq!(
            record["ref"],
            json!({"id": id, "vault_id": vault_id, "revision": 1})
        );
        assert_eq!(item["schema_version"], "0.4");
        assert_eq!(item["kind"], kind);
        assert_eq!(item["state"], state);
        assert_eq!(item["vault_id"], vault_id);
        assert_eq!(item["id"], id);
        assert_eq!(item["revision"].as_u64(), Some(1));
        assert_eq!(item["title"], format!("{kind} title"));
        assert_eq!(item["body"], BODY);
        assert_eq!(item["created_by"], ACTOR);
        assert_eq!(item["updated_by"], ACTOR);
        assert_utc(&item["created_at"]);
        assert_eq!(item["created_at"], item["updated_at"]);
        assert_eq!(record["created"], true);
        assert_eq!(record["matched_by"], "new");
        assert_eq!(case.get(id, None).await, item_value(record));
    }
    assert_eq!(fixtures.source["item"]["fields"], source_fields());
    assert_eq!(
        fixtures.observation["item"]["fields"],
        json!({
            "source_ref": fixtures.source["ref"],
            "origin": {
                "service": "issues", "namespace": "example/team", "object_type": "ticket",
                "external_id": "TEST-42", "provider_version": "etag-1", "selector": "whole"
            },
            "observed_at": "2026-11-29T21:06:00Z",
            "body_sha256": format!("{:x}", Sha256::digest(BODY))
        })
    );
    assert_eq!(
        fixtures.concern["item"]["fields"],
        json!({
            "source_ids": [id(&fixtures.source)], "scope": {"product": "fixture"}
        })
    );
    assert_eq!(
        fixtures.assessment["item"]["fields"],
        json!({
            "basis": [fixtures.observation["ref"]], "as_of": "2026-11-30T00:00:00Z"
        })
    );
    assert_eq!(fixtures.goal["item"]["work_key"], "goal:fixture");
    assert_eq!(
        fixtures.goal["item"]["fields"],
        json!({
            "concern_refs": [fixtures.concern["ref"]], "basis": [fixtures.assessment["ref"]]
        })
    );
    assert_eq!(fixtures.task["item"]["work_key"], "task:fixture");
    assert_eq!(
        fixtures.task["item"]["fields"],
        task_fields(
            id(&fixtures.goal),
            json!([]),
            json!([fixtures.observation["ref"]])
        )
    );
    assert_eq!(
        fixtures.task["item"]["related_to"],
        json!([id(&fixtures.source)])
    );

    let same_args = json!({"item_id": id(&fixtures.source)});
    let read = store
        .dispatch("get_item", &same_args, ACTOR, &[Read])
        .unwrap();
    assert_eq!(success(&read), &item_value(&fixtures.source));

    assert_eq!(fixtures.source["item"]["summary"], "A retrieval recipe");
    let revised = case.ok(EDITOR, &[Policy], REVISE, &edit(&fixtures.source, "update-source",
        json!({"body": EDIT, "summary": null, "fields": {"scope": {"queue": ["new", "order"]}, "capability_hints": []}}),
    )).await;
    assert_eq!(revised["ref"], exact(&fixtures.source, 2));
    assert_eq!(revised["item"]["body"], EDIT);
    assert!(revised["item"].get("summary").is_none());
    assert_eq!(revised["item"]["updated_by"], EDITOR);
    assert_utc(&revised["item"]["updated_at"]);
    assert_eq!(
        revised["item"]["created_at"],
        fixtures.source["item"]["created_at"]
    );
    assert_eq!(revised["item"]["created_by"], ACTOR);
    assert_eq!(
        revised["item"]["fields"],
        json!({
            "scope": {"queue": ["new", "order"]}, "capability_hints": []
        })
    );
    assert_eq!(
        case.get(id(&fixtures.source), Some(1)).await,
        item_value(&fixtures.source)
    );
    assert_eq!(case.get(id(&fixtures.source), None).await, revised);
    assert_eq!(
        case.get(id(&fixtures.observation), None).await,
        item_value(&fixtures.observation)
    );

    let observations = case
        .list(json!({
            "kind": "observation", "source_id": id(&fixtures.source), "tags_all": ["triage"]
        }))
        .await;
    assert_ids(&observations, &[id(&fixtures.observation)]);
    let tasks = case
        .list(json!({
            "kind": "task", "state": "blocked", "goal_id": id(&fixtures.goal),
            "work_key": "task:fixture", "related_to": id(&fixtures.source)
        }))
        .await;
    assert_ids(&tasks, &[id(&fixtures.task)]);
    let different_state = case
        .list(json!({"kind": "task", "state": "ready", "goal_id": id(&fixtures.goal)}))
        .await;
    assert_ids(&different_state, &[]);

    let from_observation = case.links(id(&fixtures.observation), "outbound").await;
    assert_edge(
        &from_observation,
        "source_ref",
        &fixtures.observation["ref"],
        &fixtures.source["ref"],
        None,
    );
    let to_source = case.links(id(&fixtures.source), "inbound").await;
    assert_edge(
        &to_source,
        "source_ref",
        &fixtures.observation["ref"],
        &fixtures.source["ref"],
        None,
    );
    assert_edge(
        &to_source,
        "source_ids",
        &fixtures.concern["ref"],
        &revised["ref"],
        Some(id(&fixtures.source)),
    );
    assert_edge(
        &to_source,
        "related_to",
        &fixtures.task["ref"],
        &revised["ref"],
        Some(id(&fixtures.source)),
    );
    let from_goal = case.links(id(&fixtures.goal), "outbound").await;
    assert_edge(
        &from_goal,
        "concern_refs",
        &fixtures.goal["ref"],
        &fixtures.concern["ref"],
        None,
    );
    assert_edge(
        &from_goal,
        "basis",
        &fixtures.goal["ref"],
        &fixtures.assessment["ref"],
        None,
    );
    assert!(
        from_goal
            .as_array()
            .unwrap()
            .iter()
            .all(|link| link["source_ref"] == fixtures.goal["ref"])
    );

    let to_goal = case.links(id(&fixtures.goal), "inbound").await;
    assert_edge(
        &to_goal,
        "goal_id",
        &fixtures.task["ref"],
        &fixtures.goal["ref"],
        Some(id(&fixtures.goal)),
    );
    assert!(
        to_goal
            .as_array()
            .unwrap()
            .iter()
            .all(|link| link["target_ref"]["id"] == id(&fixtures.goal))
    );
}

#[tokio::test]
async fn test_cv_010_rejects_invalid_creation_and_exact_relationships() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    // Build targets through public operations, including a real second vault.
    let observation = case.create(Work, "observation", json!({}), json!({})).await;
    let source = case
        .create(Policy, "source", source_fields(), json!({}))
        .await;
    let goal = case
        .create(
            Work,
            "goal",
            json!({"concern_refs": [], "basis": []}),
            json!({"work_key": "valid-owner"}),
        )
        .await;
    let foreign = VaultCase::new();
    VaultStore::initialize(&foreign.vault).unwrap();
    let foreign_source = foreign
        .create(Policy, "source", source_fields(), json!({}))
        .await;

    let baseline = case.events().await;
    for (kind, fields, options) in [
        ("source", source_fields(), json!({"state": "archived"})),
        (
            "source",
            json!({"scope": [], "capability_hints": []}),
            json!({}),
        ),
        ("observation", json!({}), json!({"state": "archived"})),
        ("observation", json!({"capture_key": ""}), json!({})),
        (
            "observation",
            json!({"capture_key": "local", "origin": origin()}),
            json!({}),
        ),
        (
            "observation",
            json!({"body_sha256": "0".repeat(64)}),
            json!({}),
        ),
        (
            "concern",
            json!({"source_ids": [], "scope": {}}),
            json!({"work_key": "unsupported"}),
        ),
        (
            "concern",
            json!({"source_ids": [], "scope": {}}),
            json!({"state": "archived"}),
        ),
        (
            "assessment",
            json!({"basis": []}),
            json!({"state": "retracted"}),
        ),
        (
            "assessment",
            json!({"basis": [], "superseded_by": observation["ref"]}),
            json!({}),
        ),
        ("goal", json!({"concern_refs": [], "basis": []}), json!({})),
        (
            "goal",
            json!({"concern_refs": [], "basis": []}),
            json!({"work_key": ""}),
        ),
        (
            "goal",
            json!({"concern_refs": [], "basis": []}),
            json!({"work_key": "g".repeat(513)}),
        ),
        (
            "goal",
            json!({"concern_refs": [], "basis": []}),
            json!({"work_key": "invalid-state", "state": "done"}),
        ),
        (
            "task",
            task_fields(id(&goal), json!([]), json!([])),
            json!({"work_key": "bad-state", "state": "claimed"}),
        ),
        (
            "task",
            task_fields(id(&goal), json!([]), json!([])),
            json!({}),
        ),
    ] {
        let args = creation(kind, "invalid-shape", fields, options);
        let report = case.cli(ACTOR, &[Work, Policy], CREATE, &args).await;
        assert_error(&report["value"], "VALIDATION_ERROR");
        assert_eq!(report["receipts"], json!([]));
    }

    let mut extra_key = source["ref"].clone();
    extra_key["provider_version"] = json!("not-an-item-revision");
    let mut foreign_identity = source["ref"].clone();
    foreign_identity["vault_id"] = foreign_source["ref"]["vault_id"].clone();
    for (kind, fields, options, code) in [
        (
            "observation",
            json!({"source_ref": extra_key}),
            json!({}),
            "VALIDATION_ERROR",
        ),
        (
            "observation",
            json!({"source_ref": observation["ref"]}),
            json!({}),
            "VALIDATION_ERROR",
        ),
        (
            "observation",
            json!({"source_ref": foreign_source["ref"]}),
            json!({}),
            "VALIDATION_ERROR",
        ),
        (
            "observation",
            json!({"source_ref": foreign_identity}),
            json!({}),
            "VALIDATION_ERROR",
        ),
        (
            "observation",
            json!({"source_ref": exact(&source, 2)}),
            json!({}),
            "NOT_FOUND",
        ),
        (
            "concern",
            json!({"source_ids": [id(&observation)], "scope": {}}),
            json!({}),
            "VALIDATION_ERROR",
        ),
        (
            "goal",
            json!({"concern_refs": [source["ref"]], "basis": []}),
            json!({"work_key": "wrong-concern"}),
            "VALIDATION_ERROR",
        ),
        (
            "assessment",
            json!({"basis": [exact(&observation, 2)]}),
            json!({}),
            "NOT_FOUND",
        ),
        (
            "assessment",
            json!({"basis": []}),
            json!({"related_to": ["obs_absent"]}),
            "NOT_FOUND",
        ),
        (
            "task",
            task_fields("gol_absent", json!([]), json!([])),
            json!({"work_key": "missing-owner"}),
            "NOT_FOUND",
        ),
    ] {
        let args = creation(kind, "invalid-link", fields, options);
        let report = case.cli(ACTOR, &[Work, Policy], CREATE, &args).await;
        assert_error(&report["value"], code);
        assert_eq!(report["receipts"], json!([]));
    }
    assert_eq!(case.events().await, baseline);
    assert_eq!(
        case.get(id(&observation), None).await,
        item_value(&observation)
    );
    for request_id in ["invalid-shape", "invalid-link"] {
        let absent = case
            .call(
                &[Read, Work, Policy],
                RECEIPT,
                &json!({"request_id": request_id}),
            )
            .await;
        assert_error(&absent, "NOT_FOUND");
    }
}

#[tokio::test]
async fn test_cv_010_preserves_immutable_fields_and_checks_dependencies_on_edit() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let fixtures = records(&case).await;
    let second_goal = case
        .create(
            Work,
            "goal",
            json!({"concern_refs": [], "basis": []}),
            json!({"work_key": "second-goal"}),
        )
        .await;
    let dependent = case
        .create(
            Work,
            "task",
            task_fields(id(&fixtures.goal), json!([id(&fixtures.task)]), json!([])),
            json!({"work_key": "dependent"}),
        )
        .await;
    let unrelated = case
        .create(
            Work,
            "task",
            task_fields(id(&second_goal), json!([]), json!([])),
            json!({"work_key": "unrelated"}),
        )
        .await;

    let edges = case.links(id(&dependent), "outbound").await;
    assert_edge(
        &edges,
        "dependencies",
        &dependent["ref"],
        &fixtures.task["ref"],
        Some(id(&fixtures.task)),
    );
    let before = case.events().await;
    for (record, changes) in [
        (&fixtures.observation, json!({"body": EDIT})),
        (
            &fixtures.observation,
            json!({"title": "Rewritten headline"}),
        ),
        (
            &fixtures.observation,
            json!({"fields": {"capture_key": "different"}}),
        ),
        (&fixtures.goal, json!({"work_key": "renamed"})),
        (
            &fixtures.goal,
            json!({"revision": 9, "updated_by": "pretended"}),
        ),
        (
            &fixtures.task,
            json!({"fields": task_fields(id(&second_goal), json!([]), json!([]))}),
        ),
        (
            &fixtures.task,
            json!({"fields": task_fields(id(&fixtures.goal), json!([id(&unrelated)]), json!([]))}),
        ),
        (
            &fixtures.task,
            json!({"fields": task_fields(id(&fixtures.goal), json!([id(&dependent)]), json!([]))}),
        ),
        (
            &fixtures.task,
            json!({"title": "Must roll back", "fields": {"priority": 3}}),
        ),
    ] {
        let invalid = case
            .call(&[Work], REVISE, &edit(record, "invalid-edit", changes))
            .await;
        assert_error(&invalid, "VALIDATION_ERROR");
        assert_eq!(case.get(id(record), None).await, item_value(record));
    }
    assert_eq!(case.events().await, before);

    let revised = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(
                &fixtures.observation,
                "tag",
                json!({"tags": ["reviewed"], "related_to": [id(&fixtures.assessment)]}),
            ),
        )
        .await;
    assert_eq!(revised["ref"], exact(&fixtures.observation, 2));
    for key in ["body", "title", "fields", "created_at", "created_by"] {
        assert_eq!(revised["item"][key], fixtures.observation["item"][key]);
    }
    assert_eq!(revised["item"]["tags"], json!(["reviewed"]));
    assert_eq!(
        revised["item"]["related_to"],
        json!([id(&fixtures.assessment)])
    );
    assert_eq!(
        case.get(id(&fixtures.observation), Some(1)).await,
        item_value(&fixtures.observation)
    );
}

#[tokio::test]
async fn test_cv_010_enforces_initial_lifecycle_and_preserves_supersession() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let fixtures = records(&case).await;
    for (record, grant, next_state) in [
        (&fixtures.source, Policy, "active"),
        (&fixtures.concern, Policy, "paused"),
        (&fixtures.observation, Work, "archived"),
        (&fixtures.task, Work, "ready"),
        (&fixtures.goal, Work, "paused"),
    ] {
        let moved = case
            .transition(grant, record, next_state, &format!("step-{}", id(record)))
            .await;
        assert_eq!(moved["ref"], exact(record, 2));
        assert_eq!(moved["item"]["body"], record["item"]["body"]);
        assert_eq!(moved["item"]["fields"], record["item"]["fields"]);
        assert_eq!(moved["item"]["state"], next_state);
        match record["item"]["kind"].as_str().unwrap() {
            "source" | "concern" => {
                let archived = case
                    .transition(
                        grant,
                        &moved,
                        "archived",
                        &format!("archive-{}", id(record)),
                    )
                    .await;
                reject(
                    &case
                        .call(
                            &[grant],
                            STATE,
                            &transition(&archived, "active", "restore-policy"),
                        )
                        .await,
                );
            }
            "observation" => {
                let restored = case
                    .transition(Work, &moved, "active", "restore-observation")
                    .await;
                assert_eq!(restored["item"]["state"], "active");
                assert_eq!(restored["item"]["fields"], record["item"]["fields"]);
            }
            _ => {}
        }
    }

    let goal = case.get(id(&fixtures.goal), None).await;
    reject(
        &case
            .call(
                &[Work],
                STATE,
                &transition(&goal, "cancelled", "cancel-goal"),
            )
            .await,
    );
    let task = case.get(id(&fixtures.task), None).await;
    let cancelled_task = case
        .transition(Work, &task, "cancelled", "cancel-task")
        .await;
    let cancelled_goal = case
        .transition(Work, &goal, "cancelled", "cancel-goal")
        .await;
    for (item, reopen) in [(&cancelled_task, "ready"), (&cancelled_goal, "active")] {
        assert_eq!(item["item"]["state"], "cancelled");
        reject(
            &case
                .call(&[Work], STATE, &transition(item, reopen, "reopen-terminal"))
                .await,
        );
        reject(
            &case
                .call(
                    &[Work],
                    REVISE,
                    &edit(item, "edit-terminal", json!({"body": EDIT})),
                )
                .await,
        );
        assert_eq!(case.get(id(item), None).await, *item);
    }

    let replacement = case
        .create(
            Work,
            "assessment",
            json!({"basis": []}),
            json!({"body": "# Replacement\n"}),
        )
        .await;
    let current = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(&replacement, "replace-body", json!({"body": EDIT})),
        )
        .await;
    let assessment = &fixtures.assessment;
    let mut supersede = transition(assessment, "superseded", "supersede");
    reject(&case.call(&[Work], STATE, &supersede).await);
    for invalid in [
        &assessment["ref"],
        &fixtures.observation["ref"],
        &replacement["ref"],
    ] {
        supersede["replacement_ref"] = invalid.clone();
        reject(&case.call(&[Work], STATE, &supersede).await);
    }
    supersede["replacement_ref"] = current["ref"].clone();
    let superseded = case.ok(ACTOR, &[Work], STATE, &supersede).await;
    assert_eq!(superseded["ref"], exact(assessment, 2));
    assert_eq!(superseded["item"]["state"], "superseded");
    assert_eq!(
        superseded["item"]["fields"]["superseded_by"],
        current["ref"]
    );
    assert_eq!(
        superseded["item"]["fields"]["basis"],
        assessment["item"]["fields"]["basis"]
    );
    assert_eq!(superseded["item"]["body"], BODY);
    reject(
        &case
            .call(
                &[Work],
                REVISE,
                &edit(&superseded, "edit-superseded", json!({"body": EDIT})),
            )
            .await,
    );
    assert_eq!(
        case.get(id(assessment), Some(1)).await,
        item_value(assessment)
    );
    assert_eq!(case.get(id(&replacement), None).await, current);
    let retracted = case
        .transition(Work, &current, "retracted", "retract-replacement")
        .await;
    assert_eq!(retracted["item"]["state"], "retracted");
    assert_eq!(retracted["item"]["body"], EDIT);
    assert_eq!(case.get(id(&replacement), Some(2)).await, current);
    let inbound = case.links(id(&replacement), "inbound").await;
    assert_edge(
        &inbound,
        "superseded_by",
        &superseded["ref"],
        &current["ref"],
        None,
    );
}

#[tokio::test]
async fn test_cv_010_checks_discovery_signature_before_mutating() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let observation = case.create(Work, "observation", json!({}), json!({})).await;
    assert_eq!(case.links(id(&observation), "outbound").await, json!([]));
    let events = case.events().await;
    let source = format!("{CREATE}\nctx.list_links('obs_unused', direction=17)");
    let report = case
        .execution(
            ACTOR,
            &[Read, Work],
            &source,
            &creation("observation", "before-type-error", json!({}), json!({})),
        )
        .await;
    assert_eq!(report["status"], "failed", "{report}");
    assert_eq!(report["error"]["code"], "TYPING_ERROR");
    assert_eq!(report["receipts"], json!([]));
    assert_eq!(case.events().await, events);
}
