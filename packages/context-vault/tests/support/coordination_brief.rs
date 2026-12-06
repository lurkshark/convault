use super::*;
use goal_coordination_context::coordination_task_fields;

fn initialized() -> VaultCase {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    case
}

async fn brief(case: &VaultCase, args: &Value, allow: &str, worker_path: &Path) -> Value {
    let sequence = case.next_file.fetch_add(1, Ordering::Relaxed);
    let file = case.root.join(format!("brief-{sequence}.json"));
    fs::write(&file, serde_json::to_vec(args).unwrap()).unwrap();
    let output = timeout(
        PROCESS_BUDGET,
        Command::new(env!("CARGO_BIN_EXE_cv"))
            .args(["run", "coordinator.brief", "--vault"])
            .arg(&case.vault)
            .args(["--actor", EDITOR, "--allow", allow, "--worker"])
            .arg(worker_path)
            .arg("--args")
            .arg(file)
            .env("CV_TEST_NOW", "2030-01-01T00:00:00Z")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    let report = execution_report(output);
    assert_eq!(report["receipts"], json!([]));
    assert_eq!(report["unresolved_request_ids"], json!([]));
    report
}

#[tokio::test]
async fn test_cv_045_cli_pages_exact_coordination_facts_and_evaluates_profiles_individually() {
    let case = initialized();
    let concern = case
        .create(
            Policy,
            "concern",
            json!({"source_ids": [], "scope": {}}),
            json!({}),
        )
        .await;
    for _ in 0..2 {
        case.create(
            Policy,
            "concern",
            json!({"source_ids": [], "scope": {}}),
            json!({}),
        )
        .await;
    }
    let goal = case
        .create(
            Work,
            "goal",
            json!({"concern_refs": [concern["ref"]], "basis": []}),
            json!({"work_key": "brief-multi-capability"}),
        )
        .await;
    for i in 0..2 {
        case.create(
            Work,
            "goal",
            json!({"concern_refs": [], "basis": []}),
            json!({"work_key": format!("brief-empty-{i}")}),
        )
        .await;
    }
    let task = case
        .create(
            Work,
            "task",
            coordination_task_fields(
                &goal,
                json!({"required_capabilities": ["inspect", "publish"]}),
            ),
            json!({"work_key": "brief-split"}),
        )
        .await;
    let blocked = case
        .create(
            Work,
            "task",
            coordination_task_fields(&goal, json!({})),
            json!({"work_key": "brief-blocked", "state": "blocked"}),
        )
        .await;
    let waiting = case
        .create(
            Work,
            "task",
            coordination_task_fields(
                &goal,
                json!({"dependencies": [id(&blocked)], "not_before": "2030-01-02T00:00:00Z"}),
            ),
            json!({"work_key": "brief-waiting"}),
        )
        .await;
    let source = case
        .create(Policy, "source", source_fields(), json!({}))
        .await;
    let scan = success(&direct(&case, ACTOR, &[Work], "record_scan", &json!({
        "request_id": "brief-scan", "report": {"source_ref": source["ref"], "stream": "alerts",
            "purpose": "routine", "parameters": {}, "outcome": "unavailable", "coverage": "Provider unavailable",
            "observation_refs": []},
    }))).clone();
    let defer = |key: &str, date: &str, supersedes: Value| {
        success(&direct(
            &case,
            ACTOR,
            &[Work],
            "record_review",
            &json!({
                "request_id": key, "review": {"concern_ref": concern["ref"], "input_refs": [],
                    "decision": "defer", "goal_refs": [], "rationale": "Check for an update.",
                    "review_after": date, "supersedes_review_ids": supersedes},
            }),
        ))
        .clone()
    };
    let old = defer("old-deferral", "2029-12-30T00:00:00Z", json!([]));
    let due = defer(
        "due-deferral",
        "2030-01-01T00:00:00Z",
        json!([old["review_id"]]),
    );
    let same_cutoff = defer("second-due-deferral", "2030-01-01T00:00:00Z", json!([]));
    defer("future-deferral", "2030-01-01T00:00:01Z", json!([]));
    let events = case.events().await;
    let guidance = success(&direct(&case, ACTOR, &[Read], "read_guidance", &json!({}))).clone();

    let args = json!({"due_before": "2030-01-01T00:00:00Z", "goal_limit": 2, "due_limit": 1,
        "streams": [{"source_id": id(&source), "stream": "alerts", "parameters": {}},
                    {"source_id": id(&source), "stream": "followups", "parameters": {"page_size": 8}}],
        "profiles": [{"name": "inspect-only", "capabilities": ["inspect"]},
                     {"name": "publish-only", "capabilities": ["publish"]},
                     {"name": "both", "capabilities": ["inspect", "publish"]},
                     {"name": "overlap", "capabilities": ["publish", "inspect"]}],
    });
    let initial_report = brief(&case, &args, "read,work,policy", &worker()).await;
    assert_eq!(initial_report["status"], "completed", "{initial_report}");
    assert_eq!(initial_report["alias"], "coordinator.brief");
    assert_eq!(initial_report["revision"], 1);
    let initial = &initial_report["value"];
    assert_eq!(initial["ok"], true);
    assert_eq!(initial["consistency"], "independent_reads");
    assert_eq!(initial["guidance"]["body"], guidance["body"]);
    assert_eq!(initial["guidance"]["revision"], guidance["revision"]);
    assert_eq!(initial["guidance"]["checked_at"], "2030-01-01T00:00:00Z");
    assert_eq!(
        initial["sources"]["items"][0]["latest_scan"]["scan_id"],
        scan["scan_id"]
    );
    assert_eq!(
        initial["sources"]["items"][0]["latest_scan"]["outcome"],
        "unavailable"
    );
    assert_eq!(
        initial["sources"]["items"][0]["latest_complete"],
        Value::Null
    );
    assert_eq!(initial["sources"]["items"][1]["latest_scan"], Value::Null);
    assert_eq!(initial["concerns"]["unexamined"], true);
    assert_eq!(initial["concerns"]["checked_at"], "2030-01-01T00:00:00Z");
    let next_concerns = brief(
        &case,
        &json!({"sections": ["concerns"],
        "concern_cursor": initial["concerns"]["next_cursor"]}),
        "read",
        &worker(),
    )
    .await;
    let next_concerns = &next_concerns["value"]["concerns"];
    assert_eq!(next_concerns["items"].as_array().unwrap().len(), 1);
    assert_eq!(next_concerns["next_cursor"], Value::Null);
    for stream in initial["sources"]["items"].as_array().unwrap() {
        assert_eq!(stream["checked_at"], "2030-01-01T00:00:00Z");
    }
    let selected_concern = initial["concerns"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .chain(next_concerns["items"].as_array().unwrap())
        .find(|item| item["ref"] == concern["ref"])
        .unwrap();
    assert_eq!(selected_concern["linked_goals"][0]["ref"], goal["ref"]);
    assert_eq!(initial["due_reviews"]["items"], json!([due]));
    assert_eq!(initial["due_reviews"]["checked_at"], "2030-01-01T00:00:00Z");
    assert_eq!(initial["due_reviews"]["unexamined"], true);
    let due_page_args = json!({"sections": ["due_reviews"], "due_before": args["due_before"],
        "due_cursor": initial["due_reviews"]["next_cursor"], "due_limit": 1});
    let due_page = brief(&case, &due_page_args, "read", &worker()).await;
    assert_eq!(
        due_page["value"]["due_reviews"]["items"],
        json!([same_cutoff])
    );
    assert_eq!(due_page["value"]["due_reviews"]["next_cursor"], Value::Null);
    assert_eq!(initial["goals"]["checked_at"], "2030-01-01T00:00:00Z");
    assert_eq!(initial["goals"]["truncated"], true);
    assert_eq!(initial["work"]["next_profile_offset"], 3);

    let mut next_args = args.clone();
    next_args["sections"] = json!(["goals"]);
    next_args["goal_cursor"] = initial["goals"]["next_cursor"].clone();
    assert!(next_args["goal_cursor"].is_string());
    let next_report = brief(&case, &next_args, "read", &worker()).await;
    let next = &next_report["value"];
    assert_eq!(next["goals"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(next["goals"]["next_cursor"], Value::Null);
    assert_eq!(
        next["omitted_sections"],
        json!(["sources", "concerns", "due_reviews"])
    );
    let mut examined = std::collections::BTreeSet::new();
    let mut matching = None;
    for (page, cursor) in [
        (initial, Value::Null),
        (next, next_args["goal_cursor"].clone()),
    ] {
        for item in page["goals"]["items"].as_array().unwrap() {
            assert!(examined.insert(item["ref"]["id"].as_str().unwrap()));
            assert_eq!(item["checked_at"], "2030-01-01T00:00:00Z");
            if item["ref"] == goal["ref"] {
                let work = page["work"]["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|entry| entry["goal_ref"] == goal["ref"])
                    .unwrap();
                matching = Some((work, cursor.clone()));
            } else {
                assert_eq!(item["planning_signals"], json!(["no_unfinished_tasks"]));
            }
        }
    }
    assert_eq!(examined.len(), 3);
    let (work, cursor) = matching.unwrap();
    assert_eq!(work["peeks"][0]["profile"], "inspect-only");
    assert_eq!(work["peeks"][0]["candidate"], Value::Null);
    assert_eq!(work["peeks"][1]["profile"], "publish-only");
    assert_eq!(work["peeks"][1]["candidate"], Value::Null);
    for index in [0, 1] {
        assert_eq!(work["peeks"][index]["checked_at"], "2030-01-01T00:00:00Z");
        assert_eq!(work["peeks"][index]["goal_ref"], goal["ref"]);
    }
    assert_eq!(work["peeks"][2]["candidate"]["task_ref"], task["ref"]);
    assert_eq!(work["peeks"][2]["checked_at"], "2030-01-01T00:00:00Z");
    assert_eq!(work["waiting"], json!([blocked["ref"], waiting["ref"]]));
    assert!(
        work["capability_gaps"]
            .as_array()
            .unwrap()
            .contains(&json!({
                "task_ref": task["ref"], "profile": "inspect-only", "missing": ["publish"],
            }))
    );
    assert!(!work.to_string().contains("\"token\""));
    next_args["goal_cursor"] = cursor;
    next_args["profile_offset"] = initial["work"]["next_profile_offset"].clone();
    let overlap = brief(&case, &next_args, "read", &worker()).await;
    let repeated = overlap["value"]["work"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["goal_ref"] == goal["ref"])
        .unwrap();
    assert_eq!(repeated["peeks"][0]["profile"], "overlap");
    assert_eq!(repeated["peeks"][0]["candidate"]["task_ref"], task["ref"]);
    assert_eq!(case.events().await, events);
}

#[tokio::test]
async fn test_cv_045_cli_reports_capacity_and_continues_with_a_smaller_section_page() {
    let case = initialized();
    let source = case
        .create(Policy, "source", source_fields(), json!({}))
        .await;
    let description = "x".repeat(330_000);
    for stream in ["first", "second"] {
        success(&direct(
            &case,
            ACTOR,
            &[Work],
            "record_scan",
            &json!({
                "request_id": stream, "report": {"source_ref": source["ref"], "stream": stream,
                    "purpose": "routine", "parameters": {}, "outcome": "complete", "coverage": description,
                    "observation_refs": []},
            }),
        ));
    }
    let mut args = json!({"sections": ["sources"], "streams": [
        {"source_id": id(&source), "stream": "first", "parameters": {}},
        {"source_id": id(&source), "stream": "second", "parameters": {}},
    ]});
    let oversized = brief(&case, &args, "read", &worker()).await;
    assert_eq!(oversized["error"]["code"], "BUDGET_EXCEEDED", "{oversized}");
    args["source_limit"] = json!(1);
    let first = brief(&case, &args, "read", &worker()).await;
    assert_eq!(first["status"], "completed", "{first}");
    assert!(first["value"]["guidance"]["body"].is_string());
    assert_eq!(first["value"]["sources"]["next_offset"], 1);
    assert_eq!(first["value"]["sources"]["unexamined"], true);
    args["source_offset"] = first["value"]["sources"]["next_offset"].clone();
    let second = brief(&case, &args, "read", &worker()).await;
    assert_eq!(second["value"]["sources"]["items"][0]["stream"], "second");
    assert_eq!(second["value"]["sources"]["next_offset"], Value::Null);
    assert_eq!(second["value"]["sources"]["unexamined"], false);

    let oversized_goal = success(&direct(
        &case,
        ACTOR,
        &[Work],
        "create_item",
        &creation(
            "goal",
            "brief-oversized-goal",
            json!({"concern_refs": [], "basis": []}),
            json!({"work_key": "brief-oversized-goal", "body": "g".repeat(90_000)}),
        ),
    ))
    .clone();
    let goal_report = brief(&case, &json!({"sections": ["goals"]}), "read", &worker()).await;
    assert_eq!(goal_report["status"], "completed");
    assert!(goal_report["value"]["guidance"]["body"].is_string());
    assert_eq!(goal_report["value"]["goals"]["detail_omitted"], true);
    let omitted = &goal_report["value"]["goals"]["items"][0];
    assert_eq!(omitted["listed_ref"], oversized_goal["ref"]);
    assert_eq!(omitted["task_totals"], Value::Null);
    assert_eq!(omitted["error"]["code"], "BUDGET_EXCEEDED");
}

#[cfg(unix)]
#[tokio::test]
async fn test_cv_045_builtin_catalog_and_host_ceiling_deny_claim_mutation_and_acknowledgement() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let case = initialized();
    let alias = json!({"alias": "coordinator.brief"});
    let definition = direct(&case, ACTOR, &[Read], "read_script", &alias);
    assert_eq!(success(&definition)["max_capabilities"], json!(["read"]));
    assert_eq!(success(&definition)["revision"], 1);
    let save = json!({"alias": "coordinator.brief", "expected_revision": 0, "description": "",
        "code": "None", "max_capabilities": ["read"], "request_id": "replace-brief"});
    assert_error(
        &direct(&case, ACTOR, &[Read, Work], "save_script", &save),
        "VALIDATION_ERROR",
    );
    let goal = case
        .create(
            Work,
            "goal",
            json!({"concern_refs": [], "basis": []}),
            json!({"work_key": "ceiling-goal"}),
        )
        .await;
    let task = case
        .create(
            Work,
            "task",
            coordination_task_fields(&goal, json!({})),
            json!({"work_key": "ceiling-task"}),
        )
        .await;
    let worker_path = case.root.join("write-probe");
    symlink(worker(), worker_path.with_extension("real")).unwrap();
    fs::write(&worker_path, include_str!("planner_inbox_write_probe.py")).unwrap();
    fs::set_permissions(&worker_path, fs::Permissions::from_mode(0o700)).unwrap();
    let events = case.events().await;
    let denied = brief(
        &case,
        &json!({"sections": []}),
        "read,work,policy",
        &worker_path,
    )
    .await;
    assert_eq!(denied["status"], "completed", "{denied}");
    for key in ["work", "policy", "claim"] {
        assert_error(&denied["value"][key], "CAPABILITY_DENIED");
    }
    let checkpoint = json!({"consumer": "brief-ceiling", "filters": {}, "processor_version": "m5"});
    assert_eq!(
        success(&direct(
            &case,
            EDITOR,
            &[Read],
            "get_checkpoint",
            &checkpoint
        ))["version"],
        0
    );
    assert_eq!(case.get(id(&task), None).await["item"]["state"], "ready");
    assert_eq!(case.events().await, events);

    let no_read = brief(&case, &json!({"sections": []}), "work,policy", &worker()).await;
    assert_error(&no_read["value"], "CAPABILITY_DENIED");
    let bad = brief(
        &case,
        &json!({"sections": ["goals"], "goal_limit": 3}),
        "read",
        &worker(),
    )
    .await;
    assert_eq!(bad["error"]["code"], "VALIDATION_ERROR");
}

#[tokio::test]
async fn test_cv_046_cli_keeps_exact_concern_links_for_large_records() {
    let case = initialized();
    let concern = success(&direct(
        &case,
        ACTOR,
        &[Policy],
        "create_item",
        &creation(
            "concern",
            "large-concern",
            json!({"source_ids": [], "scope": {}}),
            json!({"body": "c".repeat(90_000), "summary": "Review the pending decision"}),
        ),
    ))
    .clone();
    let goal = success(&direct(
        &case,
        ACTOR,
        &[Work],
        "create_item",
        &creation(
            "goal",
            "large-goal",
            json!({"concern_refs": [concern["ref"]], "basis": []}),
            json!({"body": "g".repeat(90_000), "work_key": "large-linked-goal"}),
        ),
    ))
    .clone();
    let goal = success(&direct(
        &case,
        EDITOR,
        &[Work],
        "revise_item",
        &edit(
            &goal,
            "large-goal-current",
            json!({"title": "Current linked Goal"}),
        ),
    ))
    .clone();

    let events = case.events().await;
    let report = brief(&case, &json!({"sections": ["concerns"]}), "read", &worker()).await;
    assert_eq!(report["status"], "completed", "{report}");
    let section = &report["value"]["concerns"];
    assert_eq!(section["detail_omitted"], false, "{section}");
    let item = &section["items"][0];
    assert_eq!(item["ref"], concern["ref"]);
    assert_eq!(item["summary"], concern["item"]["summary"]);
    assert_eq!(item["checked_at"], "2030-01-01T00:00:00Z");
    assert_eq!(
        item["linked_goals"],
        json!([{"ref": goal["ref"], "state": goal["item"]["state"]}])
    );

    let script = "ctx.get_context(args['id'], max_bytes=args['max_bytes'], summary=True)";
    let summary = case
        .ok(
            ACTOR,
            &[Read],
            script,
            &json!({"id": id(&concern), "max_bytes": 500}),
        )
        .await;
    assert_eq!(summary["subject_ref"], concern["ref"]);
    assert!(serde_json::to_vec(&summary).unwrap().len() <= 500);
    assert_eq!(summary["linked_goals"], item["linked_goals"]);
    let less = case
        .ok(
            ACTOR,
            &[Read],
            script,
            &json!({"id": id(&concern), "max_bytes": 365}),
        )
        .await;
    assert_eq!(less["linked_goals"], json!([]));
    assert_eq!(
        less["omissions"],
        json!([{"section": "linked_goals", "count": 1}])
    );
    let tiny = case
        .call(
            &[Read],
            script,
            &json!({"id": id(&concern), "max_bytes": 1}),
        )
        .await;
    assert_error(&tiny, "BUDGET_EXCEEDED");
    assert_eq!(case.events().await, events);
}

#[tokio::test]
async fn test_cv_046_cli_does_not_stamp_unexamined_source_scope_as_checked() {
    let case = initialized();
    let report = brief(
        &case,
        &json!({"sections": ["sources"], "streams": [{
            "source_id": "src_missing", "stream": "fixture", "parameters": {},
        }]}),
        "read",
        &worker(),
    )
    .await;
    assert_eq!(report["status"], "completed", "{report}");
    let section = &report["value"]["sources"];
    assert_eq!(section["checked_at"], Value::Null);
    assert_eq!(section["items"][0]["checked_at"], Value::Null);
    assert_eq!(section["items"][0]["error"]["code"], "NOT_FOUND");
    assert_eq!(section["unexamined"], true);
}
