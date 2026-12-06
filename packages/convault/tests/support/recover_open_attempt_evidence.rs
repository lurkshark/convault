use super::*;

#[tokio::test]
async fn test_cv_023_worker_next_recovers_its_own_pending_marker_after_lost_reply() {
    let case = initialized();
    let provider = DraftProvider::new(case.root.join("simulated-provider"));
    let goal = make_goal(&case, "resume-draft");
    let task = make_task(&case, &goal, "create-draft", json!({}), json!({}));
    let poll = next_args("draft-poll");
    let first = worker_next(&case, OLD, "read,work", &poll, START).await;
    let claim = executable(&first);
    assert_eq!(claim["task_ref"], exact(&task, 2));

    let marker = format!("draft/{}", id(&task));
    let intent_body = json!({"marker": marker, "target": "example/project", "outcome": "pending"});
    let intent = observation(&case, OLD, "pending-draft", &intent_body, START).await;
    let pending = report_evidence(&case, OLD, claim, &intent["ref"], "pending", START).await;
    assert_eq!(pending["late"], false);
    assert_eq!(
        provider.create_and_lose_reply(&marker),
        Err(ProviderFailure::ReplyLost)
    );
    let revised = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(&intent, "tag-pending-draft", json!({"tags": ["reviewed"]})),
        )
        .await;
    assert_eq!(revised["ref"], exact(&intent, 2));

    let replay = worker_next(&case, OLD, "read,work", &poll, BEFORE_EXPIRY).await;
    assert_ne!(replay["execution_id"], first["execution_id"]);
    assert_eq!(executable(&replay), claim);
    assert_replay(&replay["value"]["claim"], &first["value"]["claim"]);
    assert_status(
        success(&replay["value"]["status"]),
        claim,
        "current",
        true,
        "active",
        BEFORE_EXPIRY,
    );
    let pack = success(&replay["value"]["context"]);
    assert_no_token(pack, claim);
    assert_eq!(pack["prior_attempt_count"].as_u64(), Some(0));
    assert_eq!(pack["prior_attempts"], json!([]));
    let [report] = open_evidence(pack, claim) else {
        panic!("expected one pending report on the current attempt");
    };
    assert_report(report, &pending);
    let record = context_item(pack, &report["evidence_refs"][0]);
    assert_eq!(record, &intent["item"]);
    let recovered: Value = serde_json::from_str(record["body"].as_str().unwrap()).unwrap();
    assert_eq!(recovered, intent_body);
    let draft = provider
        .find(recovered["marker"].as_str().unwrap())
        .expect("find the existing draft using the recovered marker");
    assert_eq!(draft["draft"].as_bool(), Some(true));
    assert_eq!(provider.drafts(), vec![draft]);

    // Completing with no result refs leaves the historical report as the source of evidence.
    let done = complete(&case, OLD, claim, json!([]), BEFORE_EXPIRY).await;
    let done = success(&done["value"]);
    let settled = case
        .read(CONTEXT, &context_args(&task, DEFAULT_BUDGET))
        .await;
    assert_eq!(settled["subject_ref"], done["ref"]);
    assert_eq!(settled.get("open_attempt"), Some(&Value::Null));
    assert_eq!(settled.get("claim_pins"), Some(&Value::Null));
    assert_eq!(settled["prior_attempt_count"].as_u64(), Some(1));
    let [prior] = settled["prior_attempts"].as_array().unwrap().as_slice() else {
        panic!("expected the settled attempt in history");
    };
    assert_eq!(prior["status"], "completed");
    assert_eq!(prior["attempt_id"], claim["attempt_id"]);
    assert_eq!(prior["evidence"], json!([report]));
    assert_eq!(context_item(&settled, &intent["ref"]), &intent["item"]);
    assert_pack(&settled, DEFAULT_BUDGET);
    assert_no_token(&settled, claim);
}

#[tokio::test]
async fn test_cv_023_expired_attempt_stays_open_until_replacement() {
    let case = initialized();
    let goal = make_goal(&case, "replace-worker");
    let task = make_task(&case, &goal, "replace-task", json!({}), json!({}));
    let first = worker_next(&case, OLD, "read,work", &next_args("old-poll"), START).await;
    let claim = executable(&first);
    let expiry = claim_expiry(claim);
    let evidence = observation(&case, OLD, "intent", &json!("original marker"), START).await;
    let reported = report_evidence(&case, OLD, claim, &evidence["ref"], "pending", START).await;
    let late = report_evidence(
        &case,
        OLD,
        claim,
        &evidence["ref"],
        "awaiting replacement",
        expiry,
    )
    .await;
    assert_eq!(late["late"], true);
    let args = context_args(&task, DEFAULT_BUDGET);
    let expired_status = read_at(&case, OLD, STATUS, &status_args(claim), expiry).await;
    assert_status(&expired_status, claim, "expired", true, "active", expiry);
    let expired = read_at(&case, NEXT, CONTEXT, &args, expiry).await;
    assert_no_token(&expired, claim);
    assert_eq!(expired["prior_attempt_count"].as_u64(), Some(0));
    assert_eq!(expired["prior_attempts"], json!([]));
    let reports = open_evidence(&expired, claim);
    let [first_report, late_report] = reports else {
        panic!("expected both reports under the expired attempt");
    };
    assert_report(first_report, &reported);
    assert_report(late_report, &late);
    assert_eq!(context_item(&expired, &evidence["ref"]), &evidence["item"]);
    assert_pack(&expired, DEFAULT_BUDGET);

    let poll = next_args("replacement-poll");
    let replacement = worker_next(&case, NEXT, "read,work", &poll, expiry).await;
    let next = executable(&replacement);
    assert_eq!(next["task_ref"], exact(&task, 3));
    let checked = observation(&case, NEXT, "checked", &json!("marker confirmed"), expiry).await;
    let confirmed = report_evidence(&case, NEXT, next, &checked["ref"], "confirmed", expiry).await;
    let replay = worker_next(&case, NEXT, "read,work", &poll, expiry).await;
    assert_eq!(executable(&replay), next);
    let pack = success(&replay["value"]["context"]);
    assert_no_token(pack, claim);
    assert_no_token(pack, next);
    let [report] = open_evidence(pack, next) else {
        panic!("expected only the successor's own report under the open attempt");
    };
    assert_report(report, &confirmed);
    assert_eq!(pack["prior_attempt_count"].as_u64(), Some(1));
    let [prior] = pack["prior_attempts"].as_array().unwrap().as_slice() else {
        panic!("expected exactly one historical attempt after replacement");
    };
    assert_eq!(prior["attempt_id"], claim["attempt_id"]);
    assert_eq!(prior["status"], "replaced");
    assert_eq!(prior["evidence"], json!(reports));
    for record in [&evidence, &checked] {
        assert_eq!(context_item(pack, &record["ref"]), &record["item"]);
    }
    assert_eq!(pack["omissions"], json!([]));
}

#[tokio::test]
async fn test_cv_023_budget_counts_omitted_reports_and_favors_recovery_records() {
    let case = initialized();
    let goal = make_goal(&case, "recovery-budget");
    let ordinary = case
        .create(
            Work,
            "observation",
            json!({}),
            json!({"body": "é".repeat(2048)}),
        )
        .await;
    let task = make_task(
        &case,
        &goal,
        "budget-task",
        json!({}),
        json!({"related_to": [id(&ordinary)]}),
    );
    let unclaimed = success(&direct(
        &case,
        EDITOR,
        &[Read],
        "get_context",
        &context_args(&task, 8_192),
    ))
    .clone();
    let old = run_at(&case, OLD, &[Work], CLAIM, &poll("old"), START).await;
    let old = success(&old["value"]);
    report_large_note(&case, old, START).await;
    let poll = next_args("next");
    let first = worker_next(&case, NEXT, "read,work", &poll, EXPIRY).await;
    let claim = executable(&first);
    let evidence = observation(
        &case,
        NEXT,
        "recovery",
        &json!({"marker": "draft-budget", "intent": "é".repeat(2048)}),
        EXPIRY,
    )
    .await;
    let pending = report_evidence(&case, NEXT, claim, &evidence["ref"], "pending", EXPIRY).await;
    report_large_note(&case, claim, EXPIRY).await;

    let full = worker_next(&case, NEXT, "read,work", &poll, EXPIRY).await;
    assert_eq!(executable(&full), claim);
    let full_pack = success(&full["value"]["context"]);

    // Either full Observation can fit by itself at 8 KiB. At 4 KiB the
    // report can still fit, with its exact ref available for a separate read.
    for (max_bytes, omitted_items) in [(8_192, 1), (4_096, 2)] {
        let mut bounded_poll = poll.clone();
        bounded_poll["max_bytes"] = json!(max_bytes);
        let replay = worker_next(&case, NEXT, "read,work", &bounded_poll, EXPIRY).await;
        assert_eq!(executable(&replay), claim);
        assert_replay(&replay["value"]["claim"], &first["value"]["claim"]);
        let bounded = success(&replay["value"]["context"]);
        assert_pack(bounded, max_bytes);
        assert_no_token(bounded, old);
        assert_no_token(bounded, claim);
        assert_eq!(bounded["snapshot_seq"], full_pack["snapshot_seq"]);
        assert_eq!(bounded["prior_attempt_count"].as_u64(), Some(1));
        let omissions = bounded["omissions"].as_array().unwrap();
        let evidence_omissions = omissions
            .iter()
            .find(|entry| entry["section"] == "evidence");
        assert_eq!(
            evidence_omissions.and_then(|entry| entry["count"].as_u64()),
            Some(2),
            "count omitted evidence from both the open and prior attempt"
        );
        assert_eq!(omissions.len(), 2);
        assert!(omissions.contains(&json!({"section": "items", "count": omitted_items})));
        let [report] = open_evidence(bounded, claim) else {
            panic!("expected the pending report to fit the small budget");
        };
        assert_report(report, &pending);
        let refs = bounded["included_refs"].as_array().unwrap();
        assert!(!refs.contains(&ordinary["ref"]));
        if omitted_items == 1 {
            assert_eq!(context_item(bounded, &evidence["ref"]), &evidence["item"]);
        } else {
            assert!(!refs.contains(&evidence["ref"]));
        }
    }

    assert_no_token(full_pack, old);
    assert_no_token(full_pack, claim);
    assert_eq!(open_evidence(full_pack, claim).len(), 2);
    assert_eq!(full_pack["prior_attempt_count"].as_u64(), Some(1));
    assert_eq!(
        full_pack["prior_attempts"][0]["evidence"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(full_pack["omissions"], json!([]));
    assert_eq!(context_item(full_pack, &ordinary["ref"]), &ordinary["item"]);
    assert_eq!(context_item(full_pack, &evidence["ref"]), &evidence["item"]);
    assert_eq!(unclaimed.get("open_attempt"), Some(&Value::Null));
    assert_eq!(unclaimed.get("claim_pins"), Some(&Value::Null));
    assert_eq!(unclaimed["prior_attempt_count"].as_u64(), Some(0));
    assert_eq!(
        context_item(&unclaimed, &ordinary["ref"]),
        &ordinary["item"]
    );
}

fn open_evidence<'a>(pack: &'a Value, claim: &Value) -> &'a [Value] {
    let open = &pack["open_attempt"];
    assert!(
        open.is_object(),
        "expected the open attempt in the context pack"
    );
    assert_eq!(open["attempt_id"], claim["attempt_id"]);
    assert_eq!(
        open["attempt_number"].as_i64(),
        Some(
            claim["attempt_number"]
                .as_i64()
                .expect("claim attempt number")
        )
    );
    assert_eq!(open["owner"], claim["owner"]);
    assert_instant(&open["expires_at"], claim_expiry(claim));
    assert_eq!(pack["claim_pins"], claim_pins(claim));
    open["evidence"].as_array().expect("open attempt evidence")
}

fn assert_report(report: &Value, recorded: &Value) {
    for field in [
        "task_id",
        "attempt_id",
        "owner",
        "note",
        "evidence_refs",
        "late",
    ] {
        assert_eq!(report[field], recorded[field], "report field {field}");
    }
}

async fn report_large_note(case: &VaultCase, claim: &Value, now: &str) {
    let args = json!({
        "task_id": claim["task_ref"]["id"], "attempt_id": claim["attempt_id"],
        "refs": [], "note": "é".repeat(8192), "request_id": "large-report",
    });
    let actor = claim["owner"].as_str().unwrap();
    let report = run_at(case, actor, &[Work], EVIDENCE, &args, now).await;
    assert_eq!(success(&report["value"])["note"], args["note"]);
}
