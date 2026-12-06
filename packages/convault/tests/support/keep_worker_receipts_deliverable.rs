use super::*;

#[tokio::test]
async fn test_cv_026_cli_rejects_escaped_goal_completion_before_commit() {
    let case = initialized();
    let create = CREATE.replace(
        "body=args[\"body\"]",
        r#"body=args["body"] + "\x01" * 90000"#,
    );
    let goal = case
        .ok(
            ACTOR,
            &[Work],
            &create,
            &goal_creation("large-goal", "large-goal"),
        )
        .await;
    let guidance = case.read(READ_GUIDANCE, &json!({})).await;
    let baseline = case.events().await;
    let note = "Accepted the café review.";
    let mut args = finish_args(&goal, &guidance, note, json!([]));
    args["padding"] = json!(90_000);
    let finish = FINISH.replace(
        "completion_note=args[\"completion_note\"]",
        r#"completion_note=args["completion_note"] + "\x01" * args["padding"]"#,
    );

    // The body and note fit their authored limits and each fits transport on its own.
    let body = goal["item"]["body"].as_str().unwrap();
    assert_eq!(body, format!("{BODY}{}", "\u{1}".repeat(90_000)));
    let expanded_note = format!("{note}{}", "\u{1}".repeat(90_000));
    assert!(body.len() + expanded_note.len() + 64 < ITEM_BODY_LIMIT);
    let [body_bytes, note_bytes] =
        [body, expanded_note.as_str()].map(|text| compact_bytes(&json!(text)));
    let limit = FixtureLimits::default().max_result_bytes;
    assert!(body_bytes < limit && note_bytes < limit);
    assert!(body_bytes + note_bytes - 4 > limit);

    let report = case.execution(PLANNER, &[Work], &finish, &args).await;
    let current = direct(
        &case,
        ACTOR,
        &[Read],
        "get_item",
        &json!({"item_id": id(&goal)}),
    );
    let lookup = json!({"request_id": args["request_id"]});
    let stored = direct(&case, PLANNER, &[Read, Work], "get_receipt", &lookup);
    assert_eq!(
        report["status"], "completed",
        "CLI diagnostic: {}, current Goal state: {}, receipt exists: {}",
        report["error"], current["value"]["item"]["state"], stored["ok"]
    );
    assert_error(&report["value"], "BUDGET_EXCEEDED");
    assert_eq!(report["receipts"], json!([]));
    assert_eq!(report["unresolved_request_ids"], json!([]));
    assert_error(&stored, "NOT_FOUND");
    assert!(success(&current) == &item_value(&goal));
    let absent_revision = json!({"item_id": id(&goal), "revision": 2});
    assert_error(
        &case.call(&[Read], GET, &absent_revision).await,
        "NOT_FOUND",
    );
    assert_eq!(case.events().await, baseline);

    let oversized_args = args.clone();
    args["padding"] = json!(0);
    let retried = case.cli(PLANNER, &[Work], &finish, &args).await;
    let reply = &retried["value"];
    assert_eq!(retried["receipts"], json!([reply["receipt"]]));
    assert_finished(&case, &goal, &args, &baseline, reply).await;
    let saved = case.cli(PLANNER, &[Read, Work], RECEIPT, &lookup).await;
    assert_eq!(saved["value"], receipt_lookup(reply));
    assert_eq!(saved["receipts"], json!([]));

    let events = case.events().await;
    let replay = case.cli(PLANNER, &[Work], &finish, &args).await;
    assert_replay(&replay["value"], reply);
    assert_eq!(replay["receipts"], json!([replay["value"]["receipt"]]));
    let conflict = case.cli(PLANNER, &[Work], &finish, &oversized_args).await;
    assert_error(&conflict["value"], "IDEMPOTENCY_CONFLICT");
    assert_eq!(conflict["receipts"], json!([]));
    assert_eq!(case.events().await, events);
}

#[tokio::test]
async fn test_cv_026_direct_oversized_claim_leaves_task_ready_for_the_same_request() {
    let case = initialized();
    let goal = make_goal(&case, "claim-goal");
    let body = format!("{BODY}{}", "\u{1}".repeat(150_000));
    let task = make_task(&case, &goal, "claim-task", json!({}), json!({"body": body}));
    let baseline = case.events().await;
    let args = poll(&"q".repeat(160_000));
    let request = json!({"request_id": args["request_id"]});
    let limit = FixtureLimits::default().max_result_bytes;
    assert!(compact_bytes(&args) < limit && compact_bytes(&task) < limit);
    assert!(compact_bytes(&task["item"]["body"]) + compact_bytes(&args["request_id"]) > limit);

    let claim = |args: &Value| direct(&case, ACTOR, &[Work], "claim_next_task", args);
    let oversized = claim(&args);
    assert_budget_error(&oversized);
    assert_error(
        &direct(&case, ACTOR, &[Read, Work], "get_receipt", &request),
        "NOT_FOUND",
    );
    let preview = case.read(PEEK, &json!({"capabilities": []})).await;
    assert_eq!(preview["task_ref"], task["ref"]);
    assert!(
        preview["task"] == task["item"],
        "claim changed the eligible Task"
    );
    assert_error(
        &case
            .call(&[Read], GET, &json!({"item_id": id(&task), "revision": 2}))
            .await,
        "NOT_FOUND",
    );
    assert_eq!(case.events().await, baseline);

    let shortened = case
        .ok(
            ACTOR,
            &[Work],
            REVISE,
            &edit(&task, "shorten-task", json!({"body": BODY})),
        )
        .await;
    let original = claim(&args);
    let value = success(&original);
    assert_eq!(value["task_ref"], exact(&shortened, 3));
    assert_eq!(value["attempt_number"], 1);
    assert_eq!(value["task"]["state"], "claimed");
    assert_eq!(original["receipt"]["request_id"], args["request_id"]);
    assert_eq!(
        direct(&case, ACTOR, &[Read, Work], "get_receipt", &request),
        receipt_lookup(&original)
    );
    assert_replay(&claim(&args), &original);
}

#[tokio::test]
async fn test_cv_026_direct_evidence_counts_receipt_lookup_wrapper_at_the_exact_limit() {
    let case = initialized();
    let goal = make_goal(&case, "evidence-goal");
    let task = make_task(&case, &goal, "evidence-task", json!({}), json!({}));
    let claim = run_at(&case, ACTOR, &[Work], CLAIM, &poll("evidence-poll"), START).await;
    let claim = success(&claim["value"]);
    let evidence = |args: &Value| direct(&case, ACTOR, &[Work], "report_attempt_evidence", args);
    let mut args = json!({
        "task_id": id(&task), "attempt_id": claim["attempt_id"], "evidence_refs": [],
        "note": "Sample café evidence", "request_id": "evidence-a"
    });
    let sample = evidence(&args);
    success(&sample);
    let lookup_bytes = compact_bytes(&receipt_lookup(&sample));
    let limit = FixtureLimits::default().max_result_bytes;
    let padding = limit - lookup_bytes;
    let note = format!("{}{}", args["note"].as_str().unwrap(), "x".repeat(padding));
    args["request_id"] = json!("evidence-b"); // Same serialized size as the sample key.
    args["note"] = json!(note);
    let accepted = evidence(&args);
    assert!(
        success(&accepted)["note"] == args["note"],
        "evidence note changed"
    );
    let lookup = receipt_lookup(&accepted);
    assert_eq!(compact_bytes(&lookup), limit);
    let request = json!({"request_id": args["request_id"]});
    let saved = case.call(&[Read, Work], RECEIPT, &request).await;
    assert!(
        saved == lookup,
        "checked receipt lookup changed the original value"
    );
    assert_replay(&evidence(&args), &accepted);

    args["request_id"] = json!("evidence-c");
    let request = json!({"request_id": args["request_id"]});
    args["note"] = json!(format!("{note}x"));
    assert!(compact_bytes(&accepted) < limit);
    assert!(compact_bytes(&args) < limit);

    let context_args = json!({"item_id": id(&task), "max_bytes": ITEM_BODY_LIMIT});
    let context = || direct(&case, ACTOR, &[Read], "get_context", &context_args);
    let before = context();
    success(&before);
    let feed = case.events().await;
    let oversized = evidence(&args);
    assert_budget_error(&oversized);
    assert_eq!(
        context(),
        before,
        "oversized evidence changed the attempt context"
    );
    assert_error(
        &case.call(&[Read, Work], RECEIPT, &request).await,
        "NOT_FOUND",
    );

    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_026_final_guest_budget_failure_retains_the_deliverable_receipt() {
    let case = initialized();
    let goal = make_goal(&case, "guest-budget-goal");
    let guidance = case.read(READ_GUIDANCE, &json!({})).await;
    let args = finish_args(&goal, &guidance, "Accepted café verification.", json!([]));
    let mut store = VaultStore::open(&case.vault).unwrap();
    let report = store
        .execute(
            &worker(),
            &format!("import ctx\n{FINISH}\nprint('callback returned')\n42"),
            &args,
            ExecutionOptions {
                actor: PLANNER,
                grants: &[Work],
                limits: FixtureLimits {
                    max_result_bytes: 1,
                    ..FixtureLimits::default()
                },
                fault: None,
            },
        )
        .await;
    let failure = report.outcome.unwrap_err();
    assert_eq!(failure.status, ExecutionFailureStatus::Failed);
    assert_eq!(failure.code, "BUDGET_EXCEEDED");
    assert_eq!(report.prints, "callback returned\n");
    assert!(report.unresolved_request_ids.is_empty());
    let [receipt] = report.receipts.as_slice() else {
        panic!("expected the acknowledged Goal completion receipt");
    };
    assert_eq!(receipt.operation, "finish_goal");
    assert_eq!(receipt.request_id, args["request_id"].as_str().unwrap());
    assert!(!receipt.replayed && receipt.changed);
    let stored = case.ok(PLANNER, &[Read, Work], RECEIPT, &args).await;
    assert_eq!(stored["receipt"]["commit_seq"].as_u64(), receipt.commit_seq);
    assert_eq!(stored["value"]["item"]["state"], "done");
    assert_eq!(case.get(id(&goal), None).await, stored["value"]);
    let original = json!({"ok": true, "value": stored["value"], "receipt": stored["receipt"]});
    let replay = case.cli(PLANNER, &[Work], FINISH, &args).await;
    assert_replay(&replay["value"], &original);
}

#[tokio::test]
async fn test_cv_026_direct_replay_preserves_a_historical_oversized_receipt() {
    let case = initialized();
    let padding = "\u{1}".repeat(90_000);
    let mut create = goal_creation("historical-goal", "historical-goal");
    create["body"] = json!(format!("{BODY}{padding}"));
    let created = direct(&case, ACTOR, &[Work], "create_item", &create);
    let goal = success(&created);
    let guidance = case.read(READ_GUIDANCE, &json!({})).await;
    let note = "Historical café evaluation.";
    let mut args = finish_args(goal, &guidance, note, json!([]));
    let finish = |args: &Value| direct(&case, PLANNER, &[Work], "finish_goal", args);
    let mut original = finish(&args);
    let done = success(&original);
    let body = done["item"]["body"].as_str().unwrap();
    original["value"]["item"]["body"] = json!(format!("{body}{padding}"));
    args["completion_note"] = json!(format!("{note}{padding}"));
    assert!(compact_bytes(&original) > FixtureLimits::default().max_result_bytes);

    // Restore the two values an earlier writer could persist for this larger note.
    // The current public API cannot create that historical terminal result.
    let request_id = args["request_id"].as_str().unwrap();
    let mut canonical = args.clone();
    canonical.as_object_mut().unwrap().remove("request_id");
    canonical.sort_all_objects();
    let frame = serde_json::to_vec(&("finish_goal", canonical)).unwrap();
    let fingerprint = <[u8; 32]>::from(Sha256::digest(frame));
    let mut db = Connection::open(case.vault.join("vault.sqlite3")).unwrap();
    let tx = db.transaction().unwrap();
    assert_eq!(
        tx.execute(
            "UPDATE item_history SET item = ?1 WHERE id = ?2 AND revision = ?3",
            rusqlite::params![
                original["value"]["item"].to_string(),
                id(goal),
                original["value"]["ref"]["revision"].as_i64()
            ],
        )
        .unwrap(),
        1
    );
    assert_eq!(tx.execute(
        "UPDATE mutation_receipts SET fingerprint = ?1, value = ?2 WHERE actor = ?3 AND request_id = ?4",
        rusqlite::params![fingerprint, original["value"].to_string(), PLANNER, request_id],
    ).unwrap(), 1);
    tx.commit().unwrap();
    drop(db);

    let request = json!({"request_id": request_id});
    let lookup = || direct(&case, PLANNER, &[Read, Work], "get_receipt", &request);
    let baseline = case.events().await;
    let expected = receipt_lookup(&original);
    assert!(
        lookup() == expected,
        "historical get_receipt changed the stored value"
    );
    assert_replay(&finish(&args), &original);
    args["completion_note"] = json!(note);
    assert_error(&finish(&args), "IDEMPOTENCY_CONFLICT");
    assert!(
        lookup() == expected,
        "replay changed the historical receipt"
    );
    assert_eq!(case.events().await, baseline);
}

fn receipt_lookup(reply: &Value) -> Value {
    json!({"ok": true, "value": {"value": reply["value"], "receipt": reply["receipt"]}, "receipt": null})
}

fn compact_bytes(value: &Value) -> usize {
    serde_json::to_vec(value).unwrap().len()
}

fn assert_budget_error(reply: &Value) {
    assert_eq!(
        reply["error"]["code"].as_str(),
        Some("BUDGET_EXCEEDED"),
        "mutation returned ok={} with a {}-byte envelope",
        reply["ok"],
        compact_bytes(reply)
    );
    assert_error(reply, "BUDGET_EXCEEDED");
}
