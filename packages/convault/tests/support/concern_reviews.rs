use super::*;

const RECORD: &str = "ctx.record_review(args['review'], request_id=args['request_id'])";
const LIST_REVIEWS: &str = r#"
ctx.list_reviews(concern_id=args.get("concern_id"), input_id=args.get("input_id"),
                 due_before=args.get("due_before"), limit=args.get("limit", 50),
                 cursor=args.get("cursor"))
"#;
const RECORDED: &str = "2024-07-01T12:00:00.125Z";
const JUST_BEFORE: &str = "2024-07-01T12:00:01.0000000000Z";
const DUE: &str = "2024-07-01T12:00:01.0000000001Z";
const SAME_INSTANT: &str = "2024-07-01T12:00:01.000000000100+00:00";

#[tokio::test]
async fn test_cv_028_recovers_exact_policy_inputs_and_goals_after_edits() {
    let case = initialized();
    let concern = make_concern(&case, "availability");
    let incident = create(&case, Work, "observation", "incident", json!({}), json!({}));
    let trace = create(&case, Work, "observation", "trace", json!({}), json!({}));
    let assessment = create(
        &case,
        Work,
        "assessment",
        "diagnosis",
        json!({"basis": [incident["ref"]]}),
        json!({}),
    );
    let inputs = json!([incident["ref"], assessment["ref"], trace["ref"]]);
    let restore = success(&direct(
        &case,
        ACTOR,
        &[Work],
        "create_item",
        &goal_args("restore", json!([concern["ref"]]), inputs.clone()),
    ))
    .clone();
    let investigate = success(&direct(
        &case,
        ACTOR,
        &[Work],
        "create_item",
        &goal_args(
            "investigate",
            json!([concern["ref"]]),
            json!([assessment["ref"]]),
        ),
    ))
    .clone();
    let paused = case
        .transition(Policy, &concern, "paused", "pause-policy")
        .await;
    let current_incident = revise(
        &case,
        Work,
        &incident,
        "tag-capture",
        json!({"tags": ["seen"]}),
    );
    let current_goal = revise(&case, Work, &restore, "refine-work", json!({"body": EDIT}));
    let feed = case.events().await;

    let mut args = review_args(&concern, "initial-planning", "goals", inputs);
    args["review"]["goal_refs"] = json!([restore["ref"], investigate["ref"]]);
    args["review"]["rationale"] =
        json!("Restore service first.\r\nThe café trace warrants a separate investigation.");
    let report = run_at(&case, EDITOR, &[Work], RECORD, &args, RECORDED).await;
    let written = &report["value"];
    let review_id = recorded_id(written, &args);
    assert_eq!(report["receipts"], json!([written["receipt"]]));
    let stored = case.ok(EDITOR, &[Read, Work], RECEIPT, &args).await;
    assert_eq!(
        stored,
        json!({"value": written["value"], "receipt": written["receipt"]})
    );

    let paused_args = review_args(
        &paused,
        "paused-reasoning",
        "no_action",
        json!([trace["ref"]]),
    );
    let paused_write = record(&case, ACTOR, &paused_args);
    let paused_id = recorded_id(&paused_write, &paused_args);

    let query = json!({"concern_id": id(&concern)});
    let history = case.read(LIST_REVIEWS, &query).await;
    assert_eq!(history, list(&case, &query));
    assert_eq!(items(&history).len(), 2);
    let original = listed(&history, review_id);
    assert_fact(original, &args, EDITOR);
    assert_eq!(
        instant_parts(&original["recorded_at"]),
        instant_parts(&json!(RECORDED))
    );
    assert_fact(listed(&history, paused_id), &paused_args, ACTOR);

    // Filtering by identity finds exact historical inputs, including non-first inputs.
    for (input, count) in [(&incident, 1), (&assessment, 1), (&trace, 2)] {
        let filtered = list(
            &case,
            &json!({"concern_id": id(&concern), "input_id": id(input)}),
        );
        assert_eq!(items(&filtered).len(), count);
        assert_eq!(listed(&filtered, review_id), original);
    }
    assert!(items(&list(&case, &json!({"input_id": id(&restore)}))).is_empty());

    for expected in [
        &concern,
        &paused,
        &incident,
        &trace,
        &assessment,
        &restore,
        &investigate,
    ] {
        let revision = expected["ref"]["revision"].as_u64();
        assert_eq!(case.get(id(expected), revision).await, item_value(expected));
    }
    assert_eq!(case.get(id(&incident), None).await, current_incident);
    assert_eq!(case.get(id(&restore), None).await, current_goal);
    assert_eq!(case.get(id(&concern), None).await, paused);

    assert_replay(&record(&case, EDITOR, &args), written);
    let mut conflicting = args.clone();
    conflicting["review"]["rationale"] = json!("Different reasoning under the same request ID.");
    assert_error(&record(&case, EDITOR, &conflicting), "IDEMPOTENCY_CONFLICT");
    let mut independent = args;
    independent["request_id"] = json!("reconsider-same-evidence");
    recorded_id(&record(&case, ACTOR, &independent), &independent);
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_028_deferrals_become_due_by_time_and_clear_only_when_named() {
    let case = initialized();
    let reliability = make_concern(&case, "reliability");
    let usability = make_concern(&case, "usability");
    let incident = create(&case, Work, "observation", "incident", json!({}), json!({}));
    let inputs = json!([incident["ref"]]);

    let mut deferred = review_args(&reliability, "wait-for-metrics", "defer", inputs.clone());
    deferred["review"]["review_after"] = json!(DUE);
    let first = run_at(&case, ACTOR, &[Work], RECORD, &deferred, RECORDED).await;
    let due_id = recorded_id(&first["value"], &deferred);
    let mut other_deferred = deferred.clone();
    other_deferred["request_id"] = json!("wait-for-report");
    other_deferred["review"]["rationale"] = json!("Wait for the independent report.");
    let second = run_at(&case, ACTOR, &[Work], RECORD, &other_deferred, RECORDED).await;
    let other_due_id = recorded_id(&second["value"], &other_deferred);
    assert_ne!(due_id, other_due_id);

    let due_query = |cutoff: &str| {
        json!({
            "concern_id": id(&reliability), "input_id": id(&incident), "due_before": cutoff
        })
    };
    let before = case.events().await;
    let early = run_at(
        &case,
        EDITOR,
        &[Read],
        LIST_REVIEWS,
        &due_query(JUST_BEFORE),
        JUST_BEFORE,
    )
    .await;
    assert!(items(success(&early["value"])).is_empty());
    let at_due = run_at(
        &case,
        EDITOR,
        &[Read],
        LIST_REVIEWS,
        &due_query(SAME_INSTANT),
        DUE,
    )
    .await;
    let at_due = success(&at_due["value"]);
    assert_eq!(items(at_due).len(), 2);
    let original = listed(at_due, due_id).clone();
    assert_eq!(case.events().await, before);

    let other_args = review_args(&usability, "no-user-impact", "no_action", inputs.clone());
    let other = record(&case, EDITOR, &other_args);
    let other_id = recorded_id(&other, &other_args);
    let mut invalid = other_args;
    invalid["request_id"] = json!("cross-concern");
    invalid["review"]["supersedes_review_ids"] = json!([due_id]);
    assert_error(&record(&case, EDITOR, &invalid), "VALIDATION_ERROR");
    assert_error(
        &case.call(&[Read, Work], RECEIPT, &invalid).await,
        "NOT_FOUND",
    );

    let revised = revise(
        &case,
        Policy,
        &reliability,
        "new-reliability-policy",
        json!({"body": EDIT}),
    );
    let current_feed = case.events().await;
    let unlinked = review_args(&revised, "metrics-arrived", "no_action", inputs.clone());
    let unlinked_write = record(&case, EDITOR, &unlinked);
    let unlinked_id = recorded_id(&unlinked_write, &unlinked);
    let still_due = list(&case, &due_query(DUE));
    assert_eq!(items(&still_due).len(), 2);
    assert_eq!(listed(&still_due, due_id), &original);

    let mut clearing = review_args(&revised, "close-metrics-reminder", "no_action", inputs);
    clearing["review"]["supersedes_review_ids"] = json!([due_id, other_id]);
    assert_error(&record(&case, EDITOR, &clearing), "VALIDATION_ERROR");
    assert_eq!(list(&case, &due_query(DUE)), still_due);
    clearing["review"]["supersedes_review_ids"] = json!([due_id]);
    let cleared = case.cli(EDITOR, &[Work], RECORD, &clearing).await;
    let closing_id = recorded_id(&cleared["value"], &clearing);
    let due = case.read(LIST_REVIEWS, &due_query(DUE)).await;
    assert_eq!(items(&due).len(), 1);
    assert_eq!(listed(&due, other_due_id), listed(at_due, other_due_id));

    let by_input = list(&case, &json!({"input_id": id(&incident)}));
    assert_eq!(items(&by_input).len(), 5);
    assert_eq!(listed(&by_input, due_id), &original);
    assert_fact(listed(&by_input, closing_id), &clearing, EDITOR);
    assert_eq!(listed(&by_input, due_id)["review"]["decision"], "defer");
    assert_eq!(
        listed(&by_input, other_id)["review"]["decision"],
        "no_action"
    );
    let by_both = list(
        &case,
        &json!({"concern_id": id(&usability), "input_id": id(&incident)}),
    );
    assert_eq!(items(&by_both), &[listed(&by_input, other_id).clone()]);
    let by_concern = list(&case, &json!({"concern_id": id(&reliability)}));
    assert_eq!(items(&by_concern).len(), 4);
    for fact in [due_id, other_due_id, unlinked_id, closing_id] {
        assert_eq!(listed(&by_concern, fact), listed(&by_input, fact));
    }
    assert_replay(&record(&case, ACTOR, &deferred), &first["value"]);
    assert_eq!(list(&case, &due_query(DUE)), due);
    assert_eq!(case.events().await, current_feed);
}

#[tokio::test]
async fn test_cv_028_validates_review_references_and_decision_fields_atomically() {
    let case = initialized();
    let concern = make_concern(&case, "scope");
    let observation = create(&case, Work, "observation", "capture", json!({}), json!({}));
    let goal = success(&direct(
        &case,
        ACTOR,
        &[Work],
        "create_item",
        &goal_args(
            "planned",
            json!([concern["ref"]]),
            json!([observation["ref"]]),
        ),
    ))
    .clone();
    let other = initialized();
    let foreign_concern = make_concern(&other, "foreign-policy");
    let foreign_input = create(
        &other,
        Work,
        "observation",
        "foreign-input",
        json!({}),
        json!({}),
    );
    let foreign_goal = success(&direct(
        &other,
        ACTOR,
        &[Work],
        "create_item",
        &goal_args("foreign-goal", json!([]), json!([])),
    ))
    .clone();

    let feed = case.events().await;
    let mut args = review_args(
        &concern,
        "validate-then-retry",
        "goals",
        json!([observation["ref"]]),
    );
    args["review"]["goal_refs"] = json!([goal["ref"]]);
    for (key, invalid, code) in [
        (
            "concern_ref",
            json!({"id": id(&concern)}),
            "VALIDATION_ERROR",
        ),
        (
            "concern_ref",
            observation["ref"].clone(),
            "VALIDATION_ERROR",
        ),
        (
            "concern_ref",
            foreign_concern["ref"].clone(),
            "VALIDATION_ERROR",
        ),
        ("concern_ref", exact(&concern, 99), "NOT_FOUND"),
        (
            "input_refs",
            json!([observation["ref"], {"id": id(&observation)}]),
            "VALIDATION_ERROR",
        ),
        (
            "input_refs",
            json!([observation["ref"], foreign_input["ref"]]),
            "VALIDATION_ERROR",
        ),
        (
            "input_refs",
            json!([observation["ref"], exact(&observation, 99)]),
            "NOT_FOUND",
        ),
        (
            "goal_refs",
            json!([goal["ref"], observation["ref"]]),
            "VALIDATION_ERROR",
        ),
        (
            "goal_refs",
            json!([goal["ref"], foreign_goal["ref"]]),
            "VALIDATION_ERROR",
        ),
        (
            "goal_refs",
            json!([goal["ref"], exact(&goal, 99)]),
            "NOT_FOUND",
        ),
        ("goal_refs", json!([]), "VALIDATION_ERROR"),
        ("decision", json!("unknown"), "VALIDATION_ERROR"),
        ("decision", json!("no_action"), "VALIDATION_ERROR"),
        ("rationale", json!(" \t\n"), "VALIDATION_ERROR"),
        ("rationale", json!(17), "VALIDATION_ERROR"),
        ("review_after", json!(DUE), "VALIDATION_ERROR"),
        ("supersedes_review_ids", json!([17]), "VALIDATION_ERROR"),
        ("supersedes_review_ids", json!([""]), "VALIDATION_ERROR"),
        ("recorded_by", json!(EDITOR), "VALIDATION_ERROR"),
        ("recorded_at", json!(DUE), "VALIDATION_ERROR"),
        ("review_id", json!("caller-id"), "VALIDATION_ERROR"),
    ] {
        let mut attempt = args.clone();
        attempt["review"][key] = invalid;
        let reply = record(&case, ACTOR, &attempt);
        assert_eq!(reply["error"]["code"], code, "{key}: {reply}");
        assert_error(&reply, code);
    }

    let mut scheduled = review_args(
        &concern,
        "scheduled-review",
        "no_action",
        json!([observation["ref"]]),
    );
    scheduled["review"]["review_after"] = json!(DUE);
    assert_error(
        &case.call(&[Work], RECORD, &scheduled).await,
        "VALIDATION_ERROR",
    );
    scheduled["review"]["decision"] = json!("defer");
    for review_after in [
        Value::Null,
        json!("2024-07-01T12:00:01+01:00"),
        json!("2024-02-30T12:00:00Z"),
    ] {
        scheduled["review"]["review_after"] = review_after;
        assert_error(
            &case.call(&[Work], RECORD, &scheduled).await,
            "VALIDATION_ERROR",
        );
    }
    scheduled["review"]["review_after"] = json!(DUE);
    scheduled["review"]["goal_refs"] = json!([goal["ref"]]);
    assert_error(
        &case.call(&[Work], RECORD, &scheduled).await,
        "VALIDATION_ERROR",
    );
    let mut empty_request = args.clone();
    empty_request["request_id"] = json!("");
    assert_error(
        &case.call(&[Work], RECORD, &empty_request).await,
        "VALIDATION_ERROR",
    );

    assert_error(&case.call(&[Read, Work], RECEIPT, &args).await, "NOT_FOUND");
    assert_error(
        &case.call(&[Read, Work], RECEIPT, &scheduled).await,
        "NOT_FOUND",
    );
    assert!(items(&list(&case, &json!({}))).is_empty());
    assert_eq!(case.events().await, feed);

    let accepted = record(&case, ACTOR, &args);
    let accepted_id = recorded_id(&accepted, &args);
    let mut unknown = review_args(
        &concern,
        "unknown-predecessor",
        "no_action",
        json!([observation["ref"]]),
    );
    // IDs may be scoped to a vault. Pick a host-assigned ID that differs
    // from the only ID in this vault.
    let missing = ["foreign-one", "foreign-two"]
        .into_iter()
        .map(|request| {
            let args = review_args(
                &foreign_concern,
                request,
                "no_action",
                json!([foreign_input["ref"]]),
            );
            recorded_id(&record(&other, ACTOR, &args), &args).to_owned()
        })
        .find(|id| id != accepted_id)
        .expect("a review ID that is absent in this vault");
    unknown["review"]["supersedes_review_ids"] = json!([accepted_id, missing]);
    assert_error(&record(&case, ACTOR, &unknown), "NOT_FOUND");
    let history = list(&case, &json!({}));
    assert_eq!(items(&history).len(), 1);
    assert_fact(listed(&history, accepted_id), &args, ACTOR);
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_028_checks_review_grants_signatures_and_list_arguments() {
    let case = initialized();
    let concern = make_concern(&case, "grants");
    let observation = create(&case, Work, "observation", "capture", json!({}), json!({}));
    let args = review_args(
        &concern,
        "checked-request",
        "no_action",
        json!([observation["ref"]]),
    );
    let query = json!({"concern_id": id(&concern)});
    for (operation, script, input, grants) in [
        ("record_review", RECORD, &args, &[Read, Policy][..]),
        ("list_reviews", LIST_REVIEWS, &query, &[Work, Policy][..]),
    ] {
        assert_error(
            &direct(&case, ACTOR, grants, operation, input),
            "CAPABILITY_DENIED",
        );
        let report = case.cli(ACTOR, grants, script, input).await;
        assert_error(&report["value"], "CAPABILITY_DENIED");
        assert_eq!(report["receipts"], json!([]));
    }
    for bad_call in [
        "ctx.record_review('text', request_id='invalid')",
        "ctx.record_review({}, 'positional-request-id')",
        "ctx.list_reviews('con_positional')",
        "ctx.list_reviews(due_before=17)",
    ] {
        let script = format!("{RECORD}\n{bad_call}");
        let report = case.execution(ACTOR, &[Read, Work], &script, &args).await;
        assert_eq!(report["status"], "failed", "{bad_call}: {report}");
        assert_eq!(report["error"]["code"], "TYPING_ERROR");
        assert_eq!(report["receipts"], json!([]));
    }
    assert_error(&case.call(&[Read, Work], RECEIPT, &args).await, "NOT_FOUND");
    assert!(items(&case.read("ctx.list_reviews()", &Value::Null).await).is_empty());

    for invalid in [
        json!({"concern_id": id(&observation)}),
        json!({"input_id": "malformed-id"}),
        json!({"due_before": "tomorrow"}),
        json!({"limit": 0}),
        json!({"limit": 201}),
        json!({"cursor": "invalid-cursor"}),
    ] {
        let reply = direct(&case, ACTOR, &[Read], "list_reviews", &invalid);
        assert_error(&reply, "VALIDATION_ERROR");
        assert_error(
            &case.call(&[Read], LIST_REVIEWS, &invalid).await,
            "VALIDATION_ERROR",
        );
    }

    let accepted = case.cli(ACTOR, &[Work], RECORD, &args).await;
    let accepted_id = recorded_id(&accepted["value"], &args);
    let history = case.cli(EDITOR, &[Read], LIST_REVIEWS, &query).await;
    assert_eq!(history["receipts"], json!([]));
    assert_fact(
        listed(success(&history["value"]), accepted_id),
        &args,
        ACTOR,
    );
}

#[tokio::test]
async fn test_cv_028_pages_review_history_with_record_and_reply_bounds() {
    let case = initialized();
    let concern = make_concern(&case, "many-reviews");
    let observation = create(&case, Work, "observation", "capture", json!({}), json!({}));
    let feed = case.events().await;
    let mut ids = Vec::new();
    let mut bytes = 0;
    for index in 0..100 {
        let mut args = review_args(
            &concern,
            &format!("decision-{index}"),
            "no_action",
            json!([observation["ref"]]),
        );
        // Keep each rationale short while exercising the cost of JSON escaping.
        args["review"]["rationale"] = json!(format!("Evidence {index}{}", "\u{1}".repeat(1800)));
        bytes += args["review"]["rationale"].to_string().len();
        ids.push(recorded_id(&record(&case, ACTOR, &args), &args).to_owned());
    }
    let budget = FixtureLimits::default().max_result_bytes;
    assert!(bytes > budget);

    let default = case.read("ctx.list_reviews()", &Value::Null).await;
    assert_eq!(items(&default).len(), 50);
    assert_eq!(default["truncated"], true);
    for limit in [25, 200] {
        let mut query = json!({"concern_id": id(&concern), "limit": limit});
        let mut seen = std::collections::BTreeSet::new();
        for page_no in 0..ids.len() {
            let reply = case.call(&[Read], LIST_REVIEWS, &query).await;
            assert_eq!(reply.get("receipt"), Some(&Value::Null));
            assert!(reply.to_string().len() <= budget);
            let page = success(&reply);
            assert_eq!(*page, list(&case, &query));
            let entries = items(page);
            assert!(!entries.is_empty() && entries.len() <= limit);
            for entry in entries {
                let id = entry["review_id"].as_str().unwrap();
                assert!(
                    ids.iter().any(|expected| expected == id),
                    "unexpected fact {id}"
                );
                assert!(seen.insert(id.to_owned()), "repeated fact {id}");
                assert_eq!(entry["review"]["input_refs"], json!([observation["ref"]]));
            }
            let next = page.get("next_cursor").expect("page continuation field");
            assert_eq!(page["truncated"], !next.is_null());
            if next.is_null() {
                assert_eq!(seen.len(), ids.len());
                break;
            }
            assert!(next.as_str().is_some_and(|cursor| !cursor.is_empty()));
            assert_ne!(next, &query["cursor"]);
            assert!(seen.len() < ids.len() && page_no + 1 < ids.len());
            query["cursor"] = next.clone();
        }
    }
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_028_requires_current_active_goal_motivation_only_for_new_work() {
    let case = initialized();
    let concern = make_concern(&case, "changing-policy");
    let stable = make_concern(&case, "stable-policy");
    let original = goal_args(
        "original-goal",
        json!([stable["ref"], concern["ref"]]),
        json!([]),
    );
    let created = case.call(&[Work], CREATE, &original).await;
    let goal = success(&created);
    let updated_goal = revise(&case, Work, goal, "refine-existing", json!({"body": EDIT}));
    let active = revise(
        &case,
        Policy,
        &concern,
        "update-policy",
        json!({"body": EDIT}),
    );

    let stale = goal_args(
        "stale-policy",
        json!([stable["ref"], concern["ref"]]),
        json!([]),
    );
    let baseline = case.events().await;
    assert_error(
        &direct(&case, ACTOR, &[Work], "create_item", &stale),
        "VALIDATION_ERROR",
    );
    assert_error(
        &case.call(&[Work], CREATE, &stale).await,
        "VALIDATION_ERROR",
    );
    assert_eq!(case.events().await, baseline);

    let current = goal_args(
        "current-policy",
        json!([active["ref"], stable["ref"]]),
        json!([]),
    );
    assert_eq!(
        case.ok(ACTOR, &[Work], CREATE, &current).await["created"],
        true
    );
    let archived = case
        .transition(Policy, &active, "archived", "archive-policy")
        .await;
    let paused = case
        .transition(Policy, &stable, "paused", "pause-policy")
        .await;
    let feed = case.events().await;
    for (state, policy) in [("paused", &paused), ("archived", &archived)] {
        let args = goal_args(state, json!([policy["ref"]]), json!([]));
        assert_error(&case.call(&[Work], CREATE, &args).await, "VALIDATION_ERROR");
        assert_error(&case.call(&[Read, Work], RECEIPT, &args).await, "NOT_FOUND");
    }
    assert_eq!(case.events().await, feed);
    assert_replay(&case.call(&[Work], CREATE, &original).await, &created);
    let mut retry = original.clone();
    retry["request_id"] = json!("retry-by-work-key");
    let matched = case.cli(EDITOR, &[Work], CREATE, &retry).await;
    assert_match(&matched["value"], &updated_goal, "work_key");
    assert_eq!(case.get(id(goal), None).await, updated_goal);
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_028_competing_assessments_keep_exact_basis_and_leave_work_intact() {
    let case = initialized();
    let observation = create(&case, Work, "observation", "capture", json!({}), json!({}));
    let first = create(
        &case,
        Work,
        "assessment",
        "provider-hypothesis",
        json!({"basis": [observation["ref"]]}),
        json!({"body": "Evidence suggests provider latency."}),
    );
    let second = create(
        &case,
        Work,
        "assessment",
        "client-hypothesis",
        json!({"basis": [observation["ref"]]}),
        json!({"body": "The same evidence suggests client retry saturation."}),
    );
    let filter = json!({"kind": "assessment", "state": "active"});
    assert_ids(&case.list(filter.clone()).await, &[id(&first), id(&second)]);
    let goal = success(&direct(
        &case,
        ACTOR,
        &[Work],
        "create_item",
        &goal_args("measure", json!([]), json!([first["ref"]])),
    ))
    .clone();
    let task = create(
        &case,
        Work,
        "task",
        "measure-client",
        task_fields(id(&goal), json!([]), json!([second["ref"]])),
        json!({"work_key": "measure-client"}),
    );
    let current = revise(
        &case,
        Work,
        &observation,
        "tag-capture",
        json!({"tags": ["checked"]}),
    );
    let feed = case.events().await;
    let mut supersede = transition(&first, "superseded", "replace-hypothesis");
    supersede["replacement_ref"] = second["ref"].clone();
    let replaced = case.ok(ACTOR, &[Work], STATE, &supersede).await;
    assert_eq!(replaced["ref"], exact(&first, 2));
    assert_eq!(replaced["item"]["fields"]["superseded_by"], second["ref"]);
    assert_eq!(
        replaced["item"]["fields"]["basis"],
        json!([observation["ref"]])
    );
    assert_eq!(replaced["item"]["body"], first["item"]["body"]);
    assert_eq!(case.get(id(&second), None).await, item_value(&second));
    assert_ids(&case.list(filter.clone()).await, &[id(&second)]);
    assert_edge(
        &case.links(id(&second), "inbound").await,
        "superseded_by",
        &replaced["ref"],
        &second["ref"],
        None,
    );

    let retracted = case
        .transition(Work, &second, "retracted", "withdraw-hypothesis")
        .await;
    assert_eq!(retracted["ref"], exact(&second, 2));
    assert_eq!(
        retracted["item"]["fields"]["basis"],
        json!([observation["ref"]])
    );
    assert_ids(&case.list(filter).await, &[]);
    for (work, evidence) in [(&goal, &first), (&task, &second)] {
        assert_eq!(case.get(id(work), None).await, item_value(work));
        assert_edge(
            &case.links(id(work), "outbound").await,
            "basis",
            &work["ref"],
            &evidence["ref"],
            None,
        );
        assert_eq!(case.get(id(evidence), Some(1)).await, item_value(evidence));
    }
    assert_eq!(
        case.get(id(&observation), Some(1)).await,
        item_value(&observation)
    );
    assert_eq!(case.get(id(&observation), None).await, current);
    assert_eq!(case.get(id(&first), None).await, replaced);
    let events = case.events().await;
    let events = events.as_array().unwrap();
    let feed = feed.as_array().unwrap();
    assert!(events.starts_with(feed));
    let [supersession, retraction] = &events[feed.len()..] else {
        panic!("expected only the two Assessment transitions, got {events:?}");
    };
    for (event, assessment) in [(supersession, &replaced), (retraction, &retracted)] {
        assert_eq!(event["subject_type"], "item");
        assert_eq!(event["kind"], "assessment");
        assert_eq!(event["id"], id(assessment));
        assert_eq!(event["revision"], assessment["ref"]["revision"]);
        assert_eq!(event["change"], "state_change");
    }
}

fn initialized() -> VaultCase {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    case
}

fn create(
    case: &VaultCase,
    grant: VaultGrant,
    kind: &str,
    request: &str,
    fields: Value,
    options: Value,
) -> Value {
    success(&direct(
        case,
        ACTOR,
        &[grant],
        "create_item",
        &creation(kind, request, fields, options),
    ))
    .clone()
}

fn make_concern(case: &VaultCase, key: &str) -> Value {
    create(
        case,
        Policy,
        "concern",
        key,
        json!({"source_ids": [], "scope": {"policy": key}}),
        json!({"title": key}),
    )
}

fn goal_args(key: &str, concerns: Value, inputs: Value) -> Value {
    creation(
        "goal",
        key,
        json!({"concern_refs": concerns, "basis": inputs}),
        json!({"work_key": key, "title": key}),
    )
}

fn revise(
    case: &VaultCase,
    grant: VaultGrant,
    item: &Value,
    request: &str,
    changes: Value,
) -> Value {
    success(&direct(
        case,
        EDITOR,
        &[grant],
        "revise_item",
        &edit(item, request, changes),
    ))
    .clone()
}

fn review_args(concern: &Value, request_id: &str, decision: &str, inputs: Value) -> Value {
    json!({"request_id": request_id, "review": {
        "concern_ref": concern["ref"], "input_refs": inputs, "decision": decision,
        "goal_refs": [], "rationale": "Reviewed the captured evidence.", "supersedes_review_ids": []
    }})
}

fn record(case: &VaultCase, actor: &str, args: &Value) -> Value {
    direct(case, actor, &[Work], "record_review", args)
}

fn recorded_id<'a>(reply: &'a Value, args: &Value) -> &'a str {
    let value = success(reply);
    assert_eq!(reply["receipt"]["operation"], "record_review");
    assert_eq!(reply["receipt"]["request_id"], args["request_id"]);
    assert_eq!(reply["receipt"]["replayed"], false);
    assert_eq!(reply["receipt"].get("commit_seq"), Some(&Value::Null));
    value["review_id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .expect("host-assigned review ID")
}

fn list(case: &VaultCase, args: &Value) -> Value {
    let reply = direct(case, EDITOR, &[Read], "list_reviews", args);
    let page = success(&reply);
    assert_eq!(reply.get("receipt"), Some(&Value::Null));
    page.clone()
}

fn items(page: &Value) -> &[Value] {
    page["items"].as_array().expect("review page items")
}

fn listed<'a>(page: &'a Value, review_id: &str) -> &'a Value {
    items(page)
        .iter()
        .find(|fact| fact["review_id"] == review_id)
        .unwrap_or_else(|| panic!("missing review {review_id}"))
}

fn assert_fact(fact: &Value, args: &Value, actor: &str) {
    let actual = &fact["review"];
    for key in ["concern_ref", "decision", "rationale"] {
        assert_eq!(actual[key], args["review"][key], "review field {key}");
    }
    for key in ["input_refs", "goal_refs", "supersedes_review_ids"] {
        let actual = actual[key].as_array().expect("review list");
        let expected = args["review"][key].as_array().unwrap();
        assert_eq!(actual.len(), expected.len(), "review field {key}");
        assert!(
            expected.iter().all(|entry| actual.contains(entry)),
            "review field {key}"
        );
    }
    if let Some(due) = args["review"].get("review_after") {
        assert_eq!(instant_parts(&actual["review_after"]), instant_parts(due));
    }
    assert_eq!(fact["recorded_by"], actor);
    assert_utc(&fact["recorded_at"]);
}

fn instant_parts(value: &Value) -> (String, &str) {
    let timestamp = value.as_str().expect("UTC timestamp");
    let utc = timestamp
        .strip_suffix(['Z', 'z'])
        .or_else(|| timestamp.strip_suffix("+00:00"))
        .unwrap();
    let (seconds, fraction) = utc.split_once('.').unwrap_or((utc, ""));
    (seconds.to_ascii_uppercase(), fraction.trim_end_matches('0'))
}

async fn run_at(
    case: &VaultCase,
    actor: &str,
    grants: &[VaultGrant],
    source: &str,
    args: &Value,
    now: &str,
) -> Value {
    let mut command = case.command(actor, grants, source, args, &worker());
    command.env("CV_TEST_NOW", now);
    let report = execution_report(
        timeout(PROCESS_BUDGET, command.output())
            .await
            .unwrap()
            .unwrap(),
    );
    assert_eq!(report["status"], "completed", "{source}\n{report}");
    report
}
