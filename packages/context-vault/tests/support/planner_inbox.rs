use super::*;

const CONSUMER: &str = "planner/intake-café";
const CONTEXT: &str = "ctx.get_context(args['item_id'], max_bytes=args['max_bytes'])";
const INBOX_CONTEXT_BYTES: usize = 65_536;
const AUDIT_FEED: &str = "ctx.changes('inbox-audit', filters={}, limit=200)";

#[tokio::test]
async fn test_cv_031_restarts_from_the_saved_position_with_current_policy_and_prior_work() {
    let case = initialized();
    let concern = concern(&case);
    let other_concern = seed(
        &case,
        Policy,
        "concern",
        "other-concern",
        concern_fields(),
        json!({}),
    );
    let seen = observation(&case, "acknowledged", json!(["intake"]));
    let goal = create_goal(&case, &concern, "linked-goal", BODY);
    let task = seed(
        &case,
        Work,
        "task",
        "linked-task",
        task_fields(id(&goal), json!([]), json!([seen["ref"]])),
        json!({"work_key": "linked-task", "related_to": [id(&concern)]}),
    );
    let other_goal = create_goal(&case, &other_concern, "unrelated-goal", "Independent work");
    review(&case, &other_concern, &seen, &other_goal, "other-decision");
    let decision = review(&case, &concern, &seen, &goal, "prior-decision");
    for index in 0..50 {
        review(
            &case,
            &concern,
            &seen,
            &goal,
            &format!("later-review-{index}"),
        );
    }
    let guidance = revise_guidance(&case, BODY, "original-guidance").await;
    let args = inbox_args(id(&concern));
    let saved = acknowledge_current_window(&case, &args);

    let first_input = observation(&case, "first-unacknowledged", json!(["intake"]));
    let filtered_out = observation(&case, "filtered-out", json!(["unrelated"]));
    for index in 0..50 {
        observation(&case, &format!("unacknowledged-{index}"), json!(["intake"]));
    }

    let first = inbox(&case, "read", &args).await;
    let page = read_value(&first["value"]["changes"]);
    assert_eq!(
        *page,
        read_changes(&case, &args, &saved["value"]["cursor"], 50)["value"]
    );
    assert_eq!(page["items"][0]["id"], id(&first_input));
    assert_eq!(page["items"].as_array().unwrap().len(), 49);
    assert_eq!(page["complete"], false);
    assert!(page["next_cursor"].is_string());
    for item in page["items"].as_array().unwrap() {
        assert_ne!(item["id"], id(&seen));
        assert_ne!(item["id"], id(&filtered_out));
    }
    assert_eq!(first["value"]["checkpoint"], saved);
    let pack = read_value(&first["value"]["context"]);
    assert_context(pack, &concern, &guidance, INBOX_CONTEXT_BYTES);
    assert_work(pack, [&goal, &task], &other_goal);

    let revised = case
        .ok(
            EDITOR,
            &[Policy],
            REVISE,
            &edit(&concern, "revise-concern", json!({"body": EDIT})),
        )
        .await;
    let revised_guidance = revise_guidance(&case, EDIT, "revised-guidance").await;
    let all_events = case.read(AUDIT_FEED, &Value::Null).await;

    // A fresh cv process receives the original args and the same stored checkpoint.
    let restarted = inbox(&case, "read,work,policy", &args).await;
    assert_ne!(first["execution_id"], restarted["execution_id"]);
    let result = &restarted["value"];
    assert_eq!(result["checkpoint"], saved);
    assert_eq!(
        result["changes"],
        read_changes(&case, &args, &saved["value"]["cursor"], 50)
    );
    let fresh_page = read_value(&result["changes"]);
    assert_eq!(fresh_page["items"], page["items"]);
    assert_eq!(fresh_page["scanned_through"], page["scanned_through"]);
    assert!(fresh_page["high_water"].as_u64().unwrap() > page["high_water"].as_u64().unwrap());
    let pack = read_value(&result["context"]);
    assert_context(pack, &revised, &revised_guidance, INBOX_CONTEXT_BYTES);
    assert_work(pack, [&goal, &task], &other_goal);

    let expected_reviews = read(
        &case,
        "list_reviews",
        &json!({"concern_id": id(&concern), "limit": 50}),
    );
    let reviews = read_value(&expected_reviews);
    assert_eq!(reviews["items"].as_array().unwrap().len(), 50);
    assert_eq!(reviews["items"][0], decision);
    assert_eq!(reviews["truncated"], true);
    assert!(reviews["next_cursor"].is_string());
    assert_eq!(first["value"]["prior_reviews"], expected_reviews);
    assert_eq!(result["prior_reviews"], expected_reviews);
    assert_eq!(decision["review"]["concern_ref"], concern["ref"]);
    assert_eq!(read(&case, "get_checkpoint", &scope(&args)), saved);
    assert_eq!(case.read(AUDIT_FEED, &Value::Null).await, all_events);
}

#[tokio::test]
async fn test_cv_031_preserves_read_errors_and_requires_read_authority_and_a_worker() {
    let case = initialized();
    let concern = concern(&case);
    let args = inbox_args(id(&concern));
    let saved = acknowledge_current_window(&case, &args);
    let baseline = case.events().await;

    for allow in ["", "work,policy"] {
        let denied = inbox(&case, allow, &args).await;
        assert_error(&denied["value"]["checkpoint"], "CAPABILITY_DENIED");
        assert!(denied["value"].get("changes").is_none());
        assert!(denied["value"].get("context").is_none());
        assert!(denied["value"].get("prior_reviews").is_none());
    }

    let mut mismatched = args.clone();
    mismatched["processor_version"] = json!("planner-v2");
    let mismatch = inbox(&case, "read", &mismatched).await;
    assert_error(&mismatch["value"]["checkpoint"], "DEFINITION_CHANGED");
    assert_eq!(
        mismatch["value"]["checkpoint"],
        read(&case, "get_checkpoint", &scope(&mismatched))
    );
    assert!(mismatch["value"].get("changes").is_none());

    let missing = inbox_args("con_missing");
    let partial = inbox(&case, "read", &missing).await;
    let result = &partial["value"];
    assert_eq!(result["checkpoint"], saved);
    assert_eq!(
        result["changes"],
        read_changes(&case, &args, &saved["value"]["cursor"], 50)
    );
    assert_error(&result["context"], "NOT_FOUND");
    assert_eq!(read_value(&result["prior_reviews"])["items"], json!([]));

    let unbound_args = json!({"consumer": "first-run", "processor_version": args["processor_version"],
        "filters": {}, "concern_id": id(&concern)});
    let unbound = inbox(&case, "read", &unbound_args).await;
    assert_eq!(read_value(&unbound["value"]["checkpoint"])["version"], 0);
    assert_eq!(
        read_value(&unbound["value"]["checkpoint"])["cursor"],
        Value::Null
    );
    assert_eq!(
        unbound["value"]["changes"],
        read_changes(&case, &unbound_args, &Value::Null, 50)
    );
    assert_eq!(
        unbound["value"]["checkpoint"],
        read(&case, "get_checkpoint", &scope(&unbound_args))
    );

    let missing_worker = case.root.join("missing-monty");
    let rejected = run_inbox(&case, "read", &args, &missing_worker).await;
    assert_eq!(rejected["status"], "failed", "{rejected}");
    assert_eq!(rejected["error"]["code"], "WORKER_ERROR");
    assert_eq!(read(&case, "get_checkpoint", &scope(&args)), saved);
    assert_eq!(case.events().await, baseline);
}

#[cfg(unix)]
#[tokio::test]
async fn test_cv_031_host_denies_work_and_policy_writes_in_the_reserved_invocation() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let case = initialized();
    let args = inbox_args(id(&concern(&case)));
    acknowledge_current_window(&case, &args);
    observation(&case, "control-input", json!(["intake"]));

    // Run the same checked mutation fixture with ordinary cv exec first so a
    // malformed callback cannot account for a denial in the reserved invocation.
    let worker_path = case.root.join("write-probe");
    symlink(worker(), worker_path.with_extension("real")).unwrap();
    fs::write(&worker_path, include_str!("planner_inbox_write_probe.py")).unwrap();
    fs::set_permissions(&worker_path, fs::Permissions::from_mode(0o700)).unwrap();
    let grants = &[Read, Work, Policy];
    let control = execution_report(
        timeout(
            PROCESS_BUDGET,
            case.command(ACTOR, grants, "None", &args, &worker_path)
                .output(),
        )
        .await
        .expect("bounded write control")
        .expect("start write control"),
    );
    assert_eq!(control["status"], "completed", "{control}");
    assert_eq!(success(&control["value"]["work"])["version"], 2);
    assert_eq!(success(&control["value"]["policy"])["revision"], 2);

    observation(&case, "unacknowledged-input", json!(["intake"]));
    let saved = read(&case, "get_checkpoint", &scope(&args));
    let guidance = read(&case, "read_guidance", &json!({}));
    let feed = case.events().await;
    let denied = run_inbox(&case, "read,work,policy", &args, &worker_path).await;
    assert_eq!(denied["status"], "completed", "{denied}");
    assert_eq!(denied["value"]["checkpoint"], saved);
    for (grant, request_id) in [("work", "probe-checkpoint"), ("policy", "probe-guidance")] {
        assert_error(&denied["value"][grant], "CAPABILITY_DENIED");
        assert_error(
            &direct(
                &case,
                EDITOR,
                grants,
                "get_receipt",
                &json!({"request_id": request_id}),
            ),
            "NOT_FOUND",
        );
    }
    assert_eq!(read(&case, "get_checkpoint", &scope(&args)), saved);
    assert_eq!(read(&case, "read_guidance", &json!({})), guidance);
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_031_bounds_concern_context_with_visible_omissions_and_budget_errors() {
    let case = initialized();
    let concern = concern(&case);
    let goal = create_goal(
        &case,
        &concern,
        "large-linked-goal",
        &"é\"\\\r\n".repeat(9_000),
    );
    let guidance = revise_guidance(&case, &"é\"\\\r\n".repeat(1_500), "full-guidance").await;
    let args = inbox_args(id(&concern));
    let mut query = json!({"item_id": id(&concern), "max_bytes": INBOX_CONTEXT_BYTES});
    let reply = read(&case, "get_context", &query);
    let pack = read_value(&reply);
    assert_context(pack, &concern, &guidance, INBOX_CONTEXT_BYTES);
    assert!(
        !pack["included_refs"]
            .as_array()
            .unwrap()
            .contains(&goal["ref"])
    );
    assert!(
        pack["omissions"]
            .as_array()
            .unwrap()
            .contains(&json!({"section": "items", "count": 1}))
    );
    let before = inbox(&case, "read", &args).await;
    assert!(before["value"]["context"] == reply);
    assert!(case.call(&[Read], CONTEXT, &query).await == reply);
    assert_error(
        &case.call(&[Work, Policy], CONTEXT, &query).await,
        "CAPABILITY_DENIED",
    );

    query["max_bytes"] = json!(256 * 1024);
    let expanded = case.read(CONTEXT, &query).await;
    assert_context(&expanded, &concern, &guidance, 256 * 1024);
    assert!(
        expanded["items"]
            .as_array()
            .unwrap()
            .contains(&goal["item"])
    );
    assert_eq!(expanded["omissions"], json!([]));

    for record in [
        &goal,
        &seed(
            &case,
            Policy,
            "source",
            "source",
            source_fields(),
            json!({}),
        ),
    ] {
        let query = json!({"item_id": id(record), "max_bytes": INBOX_CONTEXT_BYTES});
        assert_error(
            &case.call(&[Read], CONTEXT, &query).await,
            "VALIDATION_ERROR",
        );
    }

    // The full current Concern alone now exceeds the builtin's budget.
    let oversized = edit(
        &concern,
        "large-concern",
        json!({"body": "é".repeat(128 * 1024)}),
    );
    let revised = direct(&case, EDITOR, &[Policy], "revise_item", &oversized);
    assert_eq!(success(&revised)["ref"], exact(&concern, 2));
    let feed = case.events().await;
    let partial = inbox(&case, "read,work,policy", &args).await;
    let result = &partial["value"];
    assert_error(&result["context"], "BUDGET_EXCEEDED");
    assert_eq!(result["checkpoint"], before["value"]["checkpoint"]);
    assert_eq!(
        result["changes"],
        read_changes(&case, &args, &Value::Null, 50)
    );
    assert_eq!(result["prior_reviews"], before["value"]["prior_reviews"]);
    query["max_bytes"] = json!(512 * 1024);
    assert_error(
        &case.call(&[Read], CONTEXT, &query).await,
        "BUDGET_EXCEEDED",
    );
    assert_eq!(
        read(&case, "get_checkpoint", &scope(&args)),
        result["checkpoint"]
    );
    assert_eq!(case.events().await, feed);
}

fn initialized() -> VaultCase {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    case
}

fn seed(
    case: &VaultCase,
    grant: VaultGrant,
    kind: &str,
    key: &str,
    fields: Value,
    options: Value,
) -> Value {
    success(&direct(
        case,
        ACTOR,
        &[grant],
        "create_item",
        &creation(kind, key, fields, options),
    ))
    .clone()
}

fn concern_fields() -> Value {
    json!({"source_ids": [], "scope": {"queue": "café support"}})
}

fn concern(case: &VaultCase) -> Value {
    seed(
        case,
        Policy,
        "concern",
        "inbox-concern",
        concern_fields(),
        json!({}),
    )
}

fn observation(case: &VaultCase, key: &str, tags: Value) -> Value {
    seed(
        case,
        Work,
        "observation",
        key,
        json!({}),
        json!({"tags": tags}),
    )
}

fn create_goal(case: &VaultCase, concern: &Value, key: &str, body: &str) -> Value {
    seed(
        case,
        Work,
        "goal",
        key,
        json!({"concern_refs": [concern["ref"]], "basis": []}),
        json!({"work_key": key, "body": body}),
    )
}

fn review(case: &VaultCase, concern: &Value, input: &Value, goal: &Value, key: &str) -> Value {
    success(&direct(case, ACTOR, &[Work], "record_review", &json!({
        "request_id": key,
        "review": {"concern_ref": concern["ref"], "input_refs": [input["ref"]], "decision": "goals",
            "goal_refs": [goal["ref"]], "rationale": "Track the support issue.", "supersedes_review_ids": []}
    }))).clone()
}

async fn revise_guidance(case: &VaultCase, body: &str, request_id: &str) -> Value {
    let current = read(case, "read_guidance", &json!({}));
    case.ok(
        EDITOR,
        &[Policy],
        REVISE_GUIDANCE,
        &json!({"expected_revision": current["value"]["revision"],
        "body": body, "request_id": request_id}),
    )
    .await
}

fn inbox_args(concern_id: &str) -> Value {
    json!({"consumer": CONSUMER, "processor_version": "planner-v1",
        "filters": {"kind": "observation", "tags_all": ["intake"]}, "concern_id": concern_id})
}

fn scope(args: &Value) -> Value {
    json!({"consumer": args["consumer"], "processor_version": args["processor_version"], "filters": args["filters"]})
}

fn read(case: &VaultCase, operation: &str, args: &Value) -> Value {
    direct(case, EDITOR, &[Read], operation, args)
}

fn read_value(reply: &Value) -> &Value {
    assert_eq!(reply.get("receipt"), Some(&Value::Null));
    success(reply)
}

fn read_changes(case: &VaultCase, args: &Value, cursor: &Value, limit: usize) -> Value {
    read(
        case,
        "changes",
        &json!({"subscription": args["consumer"], "filters": args["filters"],
        "cursor": cursor, "limit": limit}),
    )
}

fn acknowledge_current_window(case: &VaultCase, args: &Value) -> Value {
    let page = read_changes(case, args, &Value::Null, 200);
    let page = read_value(&page);
    assert_eq!(page["complete"], true);
    let mut ack = scope(args);
    ack["expected_version"] = json!(0);
    ack["cursor"] = page["checkpoint_cursor"].clone();
    ack["request_id"] = json!("previous-planner-ack");
    let response = direct(case, ACTOR, &[Work], "put_checkpoint", &ack);
    let saved = read(case, "get_checkpoint", &scope(args));
    assert_eq!(read_value(&saved), success(&response));
    assert_eq!(saved["value"]["version"], 1);
    saved
}

fn assert_context(pack: &Value, concern: &Value, guidance: &Value, max_bytes: usize) {
    assert_eq!(pack["subject_ref"], concern["ref"]);
    assert!(
        pack["guidance"] == *guidance,
        "guidance must be returned in full"
    );
    assert!(pack["items"].as_array().unwrap().contains(&concern["item"]));
    assert!(
        pack["included_refs"]
            .as_array()
            .unwrap()
            .contains(&concern["ref"])
    );
    assert!(pack["snapshot_seq"].is_u64());
    let bytes = serde_json::to_vec(pack).unwrap().len();
    assert_eq!(pack["budget_bytes"].as_u64(), Some(bytes as u64));
    assert!(
        bytes <= max_bytes,
        "context used {bytes} bytes with a {max_bytes}-byte budget"
    );
}

fn assert_work(pack: &Value, linked: [&Value; 2], unrelated: &Value) {
    let items = pack["items"].as_array().unwrap();
    let refs = pack["included_refs"].as_array().unwrap();
    for record in linked {
        assert!(
            items.contains(&record["item"]),
            "missing linked work {}",
            id(record)
        );
        assert!(refs.contains(&record["ref"]));
    }
    assert!(!items.iter().any(|item| item["id"] == id(unrelated)));
    assert_eq!(pack["omissions"], json!([]));
}

async fn inbox(case: &VaultCase, allow: &str, args: &Value) -> Value {
    let report = run_inbox(case, allow, args, &worker()).await;
    assert_eq!(report["status"], "completed", "{report}");
    report
}

async fn run_inbox(case: &VaultCase, allow: &str, args: &Value, worker: &Path) -> Value {
    let sequence = case.next_file.fetch_add(1, Ordering::Relaxed);
    let args_file = case.root.join(format!("inbox-{sequence}.json"));
    fs::write(&args_file, serde_json::to_vec(args).unwrap()).unwrap();
    let output = timeout(
        PROCESS_BUDGET,
        Command::new(env!("CARGO_BIN_EXE_cv"))
            .args(["run", "--vault"])
            .arg(&case.vault)
            .args([
                "--actor",
                EDITOR,
                "--allow",
                allow,
                "planner.inbox",
                "--args",
            ])
            .arg(args_file)
            .arg("--worker")
            .arg(worker)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .expect("bounded planner.inbox invocation")
    .expect("start cv run planner.inbox");
    let report = execution_report(output);
    assert_eq!(report["receipts"], json!([]));
    assert_eq!(report["unresolved_request_ids"], json!([]));
    report
}
