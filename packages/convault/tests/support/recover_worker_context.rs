use super::*;

#[path = "cap_task_context.rs"]
mod cap_task_context;
#[path = "recover_open_attempt_evidence.rs"]
mod recover_open_attempt_evidence;

const CONTEXT: &str = "ctx.get_context(args['item_id'], max_bytes=args['max_bytes'])";
const COMPLETE: &str = r#"
ctx.complete_task(args["task_id"], attempt_id=args["attempt_id"], token=args["token"],
                  expected_revision=args["revision"], result_note=args["note"],
                  result_refs=args["refs"], request_id=args["request_id"])
"#;
const EVIDENCE: &str = r#"
ctx.report_attempt_evidence(args["task_id"], attempt_id=args["attempt_id"],
                            evidence_refs=args["refs"], note=args["note"],
                            request_id=args["request_id"])
"#;
const RELEASE_BLOCKED: &str = r#"
ctx.release_claim(args["task_id"], attempt_id=args["attempt_id"], token=args["token"],
                  disposition="blocked", note=args["note"], request_id=args["request_id"])
"#;
const OLD: &str = "first-worker";
const NEXT: &str = "replacement-worker";
const DEFAULT_BUDGET: u64 = 65_536;

#[tokio::test]
async fn test_cv_020_context_returns_current_records_and_exact_snapshot_links() {
    let case = initialized();
    let linked = case.create(Work, "observation", json!({}), json!({})).await;
    let assessment = case
        .create(
            Work,
            "assessment",
            json!({"basis": [linked["ref"]]}),
            json!({}),
        )
        .await;
    let goal = make_goal(&case, "context-goal");
    let dependency = make_task(&case, &goal, "dependency", json!({}), json!({}));
    let dependency_claim = success(
        &run_at(&case, OLD, &[Work], CLAIM, &poll("dependency-poll"), START).await["value"],
    )
    .clone();
    assert_eq!(dependency_claim["task_ref"]["id"], id(&dependency));
    let done = complete(&case, OLD, &dependency_claim, json!([linked["ref"]]), START).await;
    let done = success(&done["value"]);
    let task = make_task(
        &case,
        &goal,
        "context-task",
        json!({"dependencies": [id(&dependency)], "basis": [assessment["ref"]]}),
        json!({}),
    );
    let pinned_guidance = write_guidance(&case, BODY, "claim-time-guidance").await;
    let claim = direct(
        &case,
        OLD,
        &[Work],
        "claim_next_task",
        &poll("context-claim"),
    );
    let claim = success(&claim);
    assert_eq!(claim["task_ref"]["id"], id(&task));
    let current_task = revise(
        &case,
        &json!({"item": claim["task"], "ref": claim["task_ref"]}),
        "tag-claimed-task",
        json!({"tags": ["reviewed"]}),
    );
    let current_goal = revise(&case, &goal, "update-goal", json!({"body": EDIT}));
    let current_guidance = write_guidance(&case, EDIT, "context-time-guidance").await;
    revise(
        &case,
        &assessment,
        "update-linked-body",
        json!({"body": EDIT}),
    );
    revise(&case, &linked, "tag-result", json!({"tags": ["reviewed"]}));

    let args = context_args(&task, DEFAULT_BUDGET);
    let before = case.events().await;
    let reply = direct(&case, EDITOR, &[Read], "get_context", &args);
    let context = success(&reply);
    assert_eq!(reply["receipt"], Value::Null);
    assert_eq!(
        context["snapshot_seq"],
        before.as_array().unwrap().last().unwrap()["seq"]
    );
    assert_eq!(context["subject_ref"], current_task["ref"]);
    assert_eq!(context["guidance"], current_guidance);
    assert_eq!(
        context["claim_pins"],
        json!({"task_ref": claim["task_ref"], "goal_ref": claim["goal_ref"],
               "guidance_revision": pinned_guidance["revision"]})
    );
    assert_eq!(context["prior_attempt_count"], 0);
    assert_eq!(context["prior_attempts"], json!([]));
    let [result] = context["dependency_results"].as_array().unwrap().as_slice() else {
        panic!("expected one dependency result: {context}");
    };
    assert_eq!(result["task_ref"], done["ref"]);
    assert_eq!(result["state"], "done");
    assert_eq!(result["result_refs"], json!([linked["ref"]]));
    for record in [&current_task, &current_goal, &assessment, &linked] {
        assert_eq!(context_item(context, &record["ref"]), &record["item"]);
    }
    assert_eq!(context["omissions"], json!([]));
    assert_pack(context, DEFAULT_BUDGET);
    assert_no_token(context, claim);
    assert_eq!(case.call(&[Read], CONTEXT, &args).await, reply);
    assert_eq!(case.events().await, before);

    assert_error(
        &direct(&case, EDITOR, &[Work, Policy], "get_context", &args),
        "CAPABILITY_DENIED",
    );
    assert_error(
        &case.call(&[Work, Policy], CONTEXT, &args).await,
        "CAPABILITY_DENIED",
    );
    let absent = json!({"item_id": "tsk_missing", "max_bytes": DEFAULT_BUDGET});
    assert_error(&case.call(&[Read], CONTEXT, &absent).await, "NOT_FOUND");
    let mistyped = case
        .execution(
            EDITOR,
            &[Read],
            "ctx.get_context('tsk_example', max_bytes='65536')",
            &Value::Null,
        )
        .await;
    assert_eq!(mistyped["status"], "failed", "{mistyped}");
    assert_eq!(mistyped["error"]["code"], "TYPING_ERROR");
}

#[tokio::test]
async fn test_cv_020_snapshot_watermark_matches_independent_concurrent_writes() {
    let case = initialized();
    let goal = make_goal(&case, "snapshot-goal");
    let task = make_task(&case, &goal, "snapshot-task", json!({}), json!({}));
    let args = context_args(&task, DEFAULT_BUDGET);
    let first = case.read(CONTEXT, &args).await;
    let reader = r#"
packs = []
for _ in range(12):
    packs.append(ctx.get_context(args["item_id"], max_bytes=args["max_bytes"]))
packs
"#;
    let writer = r#"
receipts = []
for revision in range(1, 5):
    edited = ctx.revise_item(args["goal_id"], expected_revision=revision,
                             changes={"body": "goal " + str(revision + 1)},
                             request_id="goal-" + str(revision))
    guidance = ctx.revise_guidance(expected_revision=revision, body="guidance " + str(revision + 1),
                                    request_id="guidance-" + str(revision))
    receipts.append([edited, guidance])
receipts
"#;
    let writer_args = json!({"goal_id": id(&goal)});
    let (read, written) = tokio::join!(
        case.cli(OLD, &[Read], reader, &args),
        case.cli(EDITOR, &[Work, Policy], writer, &writer_args),
    );
    let last = case.read(CONTEXT, &args).await;
    let baseline = first["snapshot_seq"].as_u64().unwrap();
    let mut goal_versions = vec![(baseline, goal["item"].clone())];
    let mut guidance_versions = vec![(baseline, first["guidance"].clone())];
    for pair in written["value"].as_array().unwrap() {
        goal_versions.push((
            pair[0]["receipt"]["commit_seq"].as_u64().unwrap(),
            success(&pair[0])["item"].clone(),
        ));
        guidance_versions.push((
            pair[1]["receipt"]["commit_seq"].as_u64().unwrap(),
            success(&pair[1]).clone(),
        ));
    }
    let high_water = guidance_versions.last().unwrap().0;
    assert_eq!(last["snapshot_seq"], high_water);
    let reads = read["value"].as_array().unwrap();
    assert_eq!(reads.len(), 12);
    for context in reads.iter().map(success).chain([&first, &last]) {
        let seq = context["snapshot_seq"].as_u64().unwrap();
        assert!((baseline..=high_water).contains(&seq));
        let goal = record_at(&goal_versions, seq);
        assert_eq!(context_item(context, &item_ref(goal)), goal);
        assert_eq!(&context["guidance"], record_at(&guidance_versions, seq));
        assert_eq!(context_item(context, &task["ref"]), &task["item"]);
    }
}

fn record_at(versions: &[(u64, Value)], snapshot_seq: u64) -> &Value {
    &versions
        .iter()
        .rfind(|(seq, _)| *seq <= snapshot_seq)
        .unwrap()
        .1
}

#[tokio::test]
async fn test_cv_020_context_bounds_optional_material_and_keeps_all_mandatory_bytes() {
    let case = initialized();
    let goal = make_goal(&case, "budget-goal");
    let marker = "\"é\\\r\n";
    let mut refs = Vec::new();
    for index in 0..2 {
        let linked = case
            .create(
                Work,
                "observation",
                json!({}),
                json!({
                    "title": format!("Large optional record {index}"), "body": marker.repeat(1800)
                }),
            )
            .await;
        refs.push(linked["ref"].clone());
    }
    let task = make_task(
        &case,
        &goal,
        "budget-task",
        json!({"basis": refs}),
        json!({}),
    );
    let rules = marker.repeat(250);
    let guidance = write_guidance(&case, &rules, "escaped-guidance").await;
    let full = case
        .read(CONTEXT, &context_args(&task, DEFAULT_BUDGET))
        .await;
    assert_pack(&full, DEFAULT_BUDGET);
    for reference in &refs {
        assert_eq!(context_item(&full, reference)["body"], marker.repeat(1800));
    }
    assert_eq!(full["omissions"], json!([]));

    let bounded_budget = 8_192;
    let bounded = case
        .read(CONTEXT, &context_args(&task, bounded_budget))
        .await;
    assert_pack(&bounded, bounded_budget);
    assert_eq!(bounded["snapshot_seq"], full["snapshot_seq"]);
    assert_eq!(bounded["subject_ref"], task["ref"]);
    assert_eq!(bounded["guidance"], guidance);
    for record in [&task, &goal] {
        assert_eq!(context_item(&bounded, &record["ref"]), &record["item"]);
    }
    for reference in &refs {
        assert!(
            !bounded["included_refs"]
                .as_array()
                .unwrap()
                .contains(reference)
        );
    }
    let omissions = bounded["omissions"].as_array().unwrap();
    assert!(
        omissions
            .iter()
            .any(|entry| entry["section"] == "items" && entry["count"] == 2)
    );
    assert_error(
        &case
            .call(&[Read], CONTEXT, &context_args(&task, 1024))
            .await,
        "BUDGET_EXCEEDED",
    );
}

#[tokio::test]
async fn test_cv_020_worker_next_distinguishes_failed_empty_and_recoverable_polls() {
    let case = initialized();
    let goal = make_goal(&case, "worker-next-goal");
    let task = make_task(&case, &goal, "worker-next-task", json!({}), json!({}));

    let bad_worker = case.root.join("missing-monty");
    let baseline = case.events().await;
    let report = run_builtin(
        &case,
        OLD,
        "read,work",
        &next_args("bad-worker"),
        START,
        &bad_worker,
    )
    .await;
    assert_eq!(report["status"], "failed", "{report}");
    assert_eq!(report["error"]["code"], "WORKER_ERROR");
    assert_eq!(report["receipts"], json!([]));

    let denied = worker_next(&case, OLD, "read,policy", &next_args("no-work"), START).await;
    let failure = &denied["value"];
    assert_eq!(failure["executable"], false);
    assert_error(&failure["claim"], "CAPABILITY_DENIED");
    assert_eq!(denied["receipts"], json!([]));
    assert_eq!(case.events().await, baseline);

    let mut conflict = next_args("bound-claim");
    // A work-only invocation may claim. Policy does not supply the missing read grant.
    let report = worker_next(&case, OLD, "work,policy", &conflict, START).await;
    let result = &report["value"];
    let claim = success(&result["claim"]);
    assert_eq!(claim["task_ref"], exact(&task, 2));
    assert_recovery(result);
    assert_error(&result["status"], "CAPABILITY_DENIED");
    assert!(result.get("context").is_none());
    assert_eq!(report["receipts"], json!([result["claim"]["receipt"]]));

    conflict["capabilities"] = json!(["different-capability"]);
    let failed = worker_next(&case, OLD, "read,work", &conflict, START).await;
    assert_eq!(failed["value"]["executable"], false);
    assert_error(&failed["value"]["claim"], "IDEMPOTENCY_CONFLICT");
    assert_eq!(failed["receipts"], json!([]));

    let empty_args = next_args("empty-while-claimed");
    let empty = worker_next(&case, NEXT, "read,work", &empty_args, START).await;
    assert_empty_poll(&empty);

    let mut small = next_args("recover-claim");
    small["max_bytes"] = json!(64);
    let budget_failure = worker_next(&case, NEXT, "read,work", &small, claim_expiry(claim)).await;
    let result = &budget_failure["value"];
    assert_recovery(result);
    let replacement = success(&result["claim"]);
    assert_eq!(replacement["task_ref"], exact(&task, 3));
    assert_status(
        success(&result["status"]),
        replacement,
        "current",
        true,
        "active",
        claim_expiry(claim),
    );
    assert_error(&result["context"], "BUDGET_EXCEEDED");
    assert_eq!(
        budget_failure["receipts"],
        json!([result["claim"]["receipt"]])
    );
    let saved = case.cli(NEXT, &[Read, Work], RECEIPT, &small).await;
    assert_eq!(
        success(&saved["value"]),
        &json!({
            "value": replacement, "receipt": result["claim"]["receipt"]
        })
    );

    // A different read budget repairs the same acquisition without a second claim.
    let recovered = worker_next(
        &case,
        NEXT,
        "read,work",
        &next_args("recover-claim"),
        claim_expiry(claim),
    )
    .await;
    assert_replay(&recovered["value"]["claim"], &result["claim"]);
    assert_eq!(recovered["value"]["executable"], true, "{recovered}");
    assert_eq!(
        success(&recovered["value"]["context"])["subject_ref"],
        replacement["task_ref"]
    );
    assert_eq!(
        recovered["receipts"],
        json!([recovered["value"]["claim"]["receipt"]])
    );

    let replaced = worker_next(
        &case,
        OLD,
        "read,work",
        &next_args("bound-claim"),
        claim_expiry(claim),
    )
    .await;
    assert_recovery(&replaced["value"]);
    assert_replay(&replaced["value"]["claim"], &report["value"]["claim"]);
    assert_status(
        success(&replaced["value"]["status"]),
        claim,
        "replaced",
        true,
        "active",
        claim_expiry(claim),
    );
    assert!(replaced["value"].get("context").is_none());
    let expired = worker_next(
        &case,
        NEXT,
        "read,work",
        &next_args("recover-claim"),
        claim_expiry(replacement),
    )
    .await;
    assert_recovery(&expired["value"]);
    assert_eq!(success(&expired["value"]["status"])["status"], "expired");
    assert!(expired["value"].get("context").is_none());
    let replay_empty = worker_next(
        &case,
        NEXT,
        "read,work",
        &empty_args,
        claim_expiry(replacement),
    )
    .await;
    assert_empty_poll(&replay_empty);
    assert_replay(&replay_empty["value"]["claim"], &empty["value"]["claim"]);
}

#[tokio::test]
async fn test_cv_020_replacement_recovers_one_local_draft_after_lost_acknowledgement() {
    let case = initialized();
    recover_draft(&case).await;
}

#[tokio::test]
async fn test_cv_022_successor_reads_predecessor_claim_time_bytes_from_pack_pins() {
    let case = initialized();
    let goal = make_goal(&case, "historical-draft-goal");
    let task_body = "## Draft café\r\nUse the original acceptance criteria.\n";
    let task = make_task(
        &case,
        &goal,
        "historical-draft-task",
        json!({}),
        json!({"body": task_body}),
    );
    let guidance_body = "## Draft policy\r\nKeep the marker verbatim: e\u{301}.\n";
    let guidance = write_guidance(&case, guidance_body, "original-draft-policy").await;
    let first = worker_next(&case, OLD, "read,work", &next_args("original"), START).await;
    let first = executable(&first);
    assert_eq!(first["task_ref"], exact(&task, 2));
    let first_task = json!({"ref": first["task_ref"], "item": first["task"]});
    let annotated = revise(
        &case,
        &first_task,
        "tag-draft-task",
        json!({"tags": ["recover-draft"]}),
    );
    let revised_goal = revise(&case, &goal, "edit-draft-goal", json!({"body": EDIT}));
    let revised_guidance = write_guidance(&case, EDIT, "edit-draft-policy").await;

    let expiry = claim_expiry(first);
    let replacement =
        worker_next(&case, NEXT, "read,work", &next_args("replacement"), expiry).await;
    let next = executable(&replacement);
    assert_eq!(next["task_ref"], exact(&annotated, 4));
    assert_eq!(next["task"]["tags"], annotated["item"]["tags"]);
    assert_eq!(next["goal_ref"], revised_goal["ref"]);
    assert_eq!(next["guidance_revision"], revised_guidance["revision"]);
    for key in ["task_ref", "goal_ref", "guidance_revision"] {
        assert_ne!(first[key], next[key], "distinct {key} at each claim");
    }

    let pack = success(&replacement["value"]["context"]);
    assert_eq!(pack["claim_pins"], claim_pins(next));
    assert_eq!(pack["prior_attempt_count"], 1);
    let [prior] = pack["prior_attempts"].as_array().unwrap().as_slice() else {
        panic!("expected one prior attempt");
    };
    assert_eq!(prior["attempt_id"], first["attempt_id"]);
    assert_eq!(prior["owner"], OLD);
    assert_eq!(prior["status"], "replaced");
    assert_no_token(pack, first);
    assert_no_token(pack, next);
    let pins = &prior["claim_pins"];
    assert_eq!(pins, &claim_pins(first), "predecessor claim pins");

    // Only the pins returned by get_context are passed to the fresh reader.
    let source = r#"
task = ctx.get_item(args["task_ref"]["id"], revision=args["task_ref"]["revision"])
goal = ctx.get_item(args["goal_ref"]["id"], revision=args["goal_ref"]["revision"])
guidance = ctx.read_guidance(revision=args["guidance_revision"])
{"task": task, "goal": goal, "guidance": guidance}
"#;
    let report = case.cli(NEXT, &[Read], source, pins).await;
    assert_eq!(report["receipts"], json!([]));
    let recovered = &report["value"];
    let task = success(&recovered["task"]);
    let old_goal = success(&recovered["goal"]);
    let old_guidance = success(&recovered["guidance"]);
    assert_eq!(task, &first_task);
    assert_eq!(old_goal, &item_value(&goal));
    assert_eq!(old_guidance, &guidance);
    for (body, original) in [
        (&task["item"]["body"], task_body),
        (&old_goal["item"]["body"], BODY),
        (&old_guidance["body"], guidance_body),
    ] {
        assert_eq!(body.as_str().unwrap().as_bytes(), original.as_bytes());
    }
    assert_no_token(recovered, first);
    assert_no_token(recovered, next);
}

#[tokio::test]
async fn test_cv_022_context_charges_pins_to_budget_for_each_prior_attempt() {
    let case = initialized();
    let goal = make_goal(&case, "prior-attempt-budget-goal");
    let task = make_task(
        &case,
        &goal,
        "prior-attempt-budget-task",
        json!({}),
        json!({}),
    );
    let mut claims = Vec::new();
    let mut now = START;
    for (actor, request) in [(OLD, "first"), (EDITOR, "second"), (NEXT, "third")] {
        let report = run_at(&case, actor, &[Work], CLAIM, &poll(request), now).await;
        claims.push(success(&report["value"]).clone());
        now = claim_expiry(claims.last().unwrap());
    }
    let read_at_budget = |max_bytes| {
        let args = context_args(&task, max_bytes);
        success(&direct(&case, NEXT, &[Read], "get_context", &args)).clone()
    };
    let full = read_at_budget(DEFAULT_BUDGET);
    assert_pack(&full, DEFAULT_BUDGET);
    assert_eq!(full["prior_attempt_count"], 2);
    assert_eq!(full["prior_attempts"].as_array().unwrap().len(), 2);
    assert_eq!(full["omissions"], json!([]));

    let exact_budget = full["budget_bytes"].as_u64().unwrap();
    assert_eq!(read_at_budget(exact_budget), full);
    let bounded = read_at_budget(exact_budget - 1);
    assert_pack(&bounded, exact_budget - 1);
    assert_eq!(bounded["snapshot_seq"], full["snapshot_seq"]);
    assert_eq!(bounded["prior_attempt_count"], 2);
    let retained = bounded["prior_attempts"].as_array().unwrap();
    assert_eq!(retained.len(), 1);
    assert_eq!(
        bounded["omissions"],
        json!([{"section": "prior_attempts", "count": 1}])
    );

    for pack in [&full, &bounded] {
        assert_eq!(pack["claim_pins"], claim_pins(&claims[2]));
        for (prior, claim) in pack["prior_attempts"]
            .as_array()
            .unwrap()
            .iter()
            .zip(claims[..2].iter().rev())
        {
            assert_eq!(prior["attempt_id"], claim["attempt_id"]);
            assert_eq!(
                prior["claim_pins"],
                claim_pins(claim),
                "pins for attempt {}",
                claim["attempt_number"]
            );
        }
        for claim in &claims {
            assert_no_token(pack, claim);
        }
    }
}

fn claim_pins(claim: &Value) -> Value {
    json!({"task_ref": claim["task_ref"], "goal_ref": claim["goal_ref"],
           "guidance_revision": claim["guidance_revision"]})
}

pub(super) struct RecoveredDraft {
    pub(super) goal: Value,
    pub(super) task: Value,
    pub(super) draft: Value,
    pub(super) late_observation: Value,
}

pub(super) async fn recover_draft(case: &VaultCase) -> RecoveredDraft {
    let provider = DraftProvider::new(case.root.join("simulated-provider"));
    let goal = make_goal(case, "draft-goal");
    let task = make_task(case, &goal, "draft-task", json!({}), json!({}));
    let first_report = worker_next(
        case,
        OLD,
        "read,work",
        &next_args("first-draft-poll"),
        START,
    )
    .await;
    let first = executable(&first_report);
    let marker = format!(
        "cv/{}/{}",
        task["ref"]["vault_id"].as_str().unwrap(),
        id(&task)
    );
    let intent = observation(case, OLD, "draft-intent", &json!({
        "marker": marker, "target": "example/project", "action": "create draft PR", "outcome": "pending"
    }), START).await;
    let pending = report_evidence(case, OLD, first, &intent["ref"], "pending", START).await;
    assert_eq!(pending["late"], false);
    assert!(provider.find(&marker).is_none());
    assert_eq!(
        provider.create_and_lose_reply(&marker),
        Err(ProviderFailure::ReplyLost)
    );
    assert_eq!(provider.drafts().len(), 1);

    let expiry = claim_expiry(first);
    let before_expiry = worker_next(
        case,
        NEXT,
        "read,work",
        &next_args("before-expiry"),
        "2024-07-01T12:09:59.999Z",
    )
    .await;
    assert_empty_poll(&before_expiry);
    let next_args = next_args("replacement-draft-poll");
    let next_report = worker_next(case, NEXT, "read,work", &next_args, expiry).await;
    let next = executable(&next_report);
    assert_eq!(next["task_ref"], exact(&task, 3));
    assert_eq!(next["attempt_number"], 2);
    assert_instant(
        &next_report["value"]["status"]["value"]["checked_at"],
        expiry,
    );
    assert_ne!(first["attempt_id"], next["attempt_id"]);

    let url = provider.find(&marker).unwrap()["url"].clone();
    let late = observation(
        case,
        OLD,
        "late-draft-url",
        &json!({
            "marker": marker, "url": url, "outcome": "confirmed"
        }),
        expiry,
    )
    .await;
    let late_report = report_evidence(case, OLD, first, &late["ref"], "confirmed", expiry).await;
    assert_eq!(late_report["late"], true);
    assert_eq!(late_report["owner"], OLD);
    let stale = complete(case, OLD, first, json!([late["ref"]]), expiry).await;
    assert_error(&stale["value"], "CLAIM_NOT_CURRENT");
    assert_eq!(stale["receipts"], json!([]));

    let current_goal = revise(case, &goal, "revised-recovery-goal", json!({"body": EDIT}));
    let rules = write_guidance(
        case,
        "Look up the marker and verify the draft URL before acting.",
        "recovery-guidance",
    )
    .await;
    revise(
        case,
        &intent,
        "tag-intent",
        json!({"tags": ["post-report"]}),
    );
    revise(case, &late, "tag-url", json!({"tags": ["post-report"]}));
    let resumed = worker_next(case, NEXT, "read,work", &next_args, expiry).await;
    assert_eq!(executable(&resumed), next);
    assert_replay(&resumed["value"]["claim"], &next_report["value"]["claim"]);
    let context = success(&resumed["value"]["context"]);
    assert_eq!(context["guidance"], rules);
    assert_eq!(
        context_item(context, &current_goal["ref"]),
        &current_goal["item"]
    );
    assert_no_token(context, first);
    assert_no_token(context, next);
    assert_eq!(context["prior_attempt_count"], 1);
    let [prior] = context["prior_attempts"].as_array().unwrap().as_slice() else {
        panic!("expected the first attempt in context: {context}");
    };
    assert_eq!(prior["attempt_id"], first["attempt_id"]);
    assert_eq!(prior["attempt_number"], 1);
    assert_eq!(prior["owner"], OLD);
    assert_eq!(prior["status"], "replaced");
    let reports = prior["evidence"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    for (expected, record) in [(&pending, &intent), (&late_report, &late)] {
        let evidence = reports
            .iter()
            .find(|item| item["note"] == expected["note"])
            .unwrap();
        for key in ["owner", "late", "evidence_refs"] {
            assert_eq!(evidence[key], expected[key]);
        }
        assert_eq!(
            context_item(context, &evidence["evidence_refs"][0]),
            &record["item"]
        );
    }

    // The successor only gets its search marker and observed URL from the pack.
    let evidence_body = |note: &str| -> Value {
        let report = reports
            .iter()
            .find(|report| report["note"] == note)
            .unwrap();
        let body = context_item(context, &report["evidence_refs"][0])["body"]
            .as_str()
            .unwrap();
        serde_json::from_str(body).unwrap()
    };
    let intent_body = evidence_body("pending");
    let late_body = evidence_body("confirmed");
    let recovered_marker = intent_body["marker"].as_str().unwrap();
    let draft = provider
        .find(recovered_marker)
        .expect("reuse the draft found by marker");
    assert_eq!(draft["url"], late_body["url"]);
    assert_eq!(draft["draft"], true);
    let report = complete(case, NEXT, next, json!([late["ref"]]), expiry).await;
    let done = success(&report["value"]);
    assert_eq!(done["item"]["state"], "done");
    assert_eq!(done["item"]["fields"]["result_refs"], json!([late["ref"]]));
    assert_eq!(provider.drafts(), vec![draft.clone()]);
    RecoveredDraft {
        goal: current_goal,
        task: item_value(done),
        draft,
        late_observation: late,
    }
}

#[tokio::test]
async fn test_cv_020_runner_backs_off_and_blocks_after_three_attempts() {
    let case = initialized();
    let goal = make_goal(&case, "retry-goal");
    let task = make_task(&case, &goal, "retry-task", json!({}), json!({}));
    let provider = DraftProvider::new(case.root.join("simulated-provider"));
    let max_attempts = 3;
    let mut calls = 0;
    let windows = [
        (START, "2024-07-01T12:00:29.999Z", "2024-07-01T12:00:30Z"),
        (
            "2024-07-01T12:00:30Z",
            "2024-07-01T12:01:29.999Z",
            "2024-07-01T12:01:30Z",
        ),
        ("2024-07-01T12:01:30Z", "", ""),
    ];
    for (index, (now, just_before_retry, retry_at)) in windows.into_iter().enumerate() {
        let report = worker_next(
            &case,
            NEXT,
            "read,work",
            &next_args(&format!("retry-{index}")),
            now,
        )
        .await;
        let claim = executable(&report);
        let context = success(&report["value"]["context"]);
        let prior = context["prior_attempt_count"].as_u64().unwrap();
        assert_eq!(prior, index as u64);
        assert_eq!(claim["attempt_number"], prior + 1);
        assert!(prior < max_attempts);
        calls += 1;
        assert_eq!(provider.unavailable(), Err(ProviderFailure::Unavailable));

        let exhausted = prior + 1 == max_attempts;
        let mut args = owned_args(claim, &format!("release-{index}"));
        args["note"] = json!(if exhausted {
            "Retry budget exhausted"
        } else {
            "Provider unavailable; schedule retry"
        });
        // Hold the task blocked until the new not_before is durable and the runner requeues it.
        let release = run_at(&case, NEXT, &[Work], RELEASE_BLOCKED, &args, now).await;
        let blocked = success(&release["value"]);
        assert_eq!(blocked["item"]["state"], "blocked");
        if exhausted {
            assert_eq!(blocked["note"], "Retry budget exhausted");
            break;
        }
        let mut fields = blocked["item"]["fields"].clone();
        fields["not_before"] = json!(retry_at);
        let scheduled = case
            .ok(
                NEXT,
                &[Work],
                REVISE,
                &edit(
                    blocked,
                    &format!("backoff-{index}"),
                    json!({"fields": fields}),
                ),
            )
            .await;
        case.ok(
            NEXT,
            &[Work],
            STATE,
            &transition(&scheduled, "ready", &format!("requeue-{index}")),
        )
        .await;
        let retry_early = worker_next(
            &case,
            NEXT,
            "read,work",
            &next_args(&format!("early-{index}")),
            just_before_retry,
        )
        .await;
        assert_empty_poll(&retry_early);
        assert_eq!(
            case.get(id(&task), None).await["item"]["fields"]["not_before"],
            retry_at
        );
    }
    assert_eq!(calls, max_attempts);
    assert!(provider.drafts().is_empty());
    let later = worker_next(
        &case,
        NEXT,
        "read,work",
        &next_args("after-exhaustion"),
        "2024-07-02T00:00:00Z",
    )
    .await;
    assert_empty_poll(&later);
    assert_eq!(case.get(id(&task), None).await["item"]["state"], "blocked");
}

fn revise(case: &VaultCase, record: &Value, request_id: &str, changes: Value) -> Value {
    success(&direct(
        case,
        EDITOR,
        &[Work],
        "revise_item",
        &edit(record, request_id, changes),
    ))
    .clone()
}

fn context_args(task: &Value, max_bytes: u64) -> Value {
    json!({"item_id": id(task), "max_bytes": max_bytes})
}

fn context_item<'a>(pack: &'a Value, reference: &Value) -> &'a Value {
    pack["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item_ref(item) == *reference)
        .unwrap_or_else(|| panic!("missing exact context record {reference}"))
}

fn item_ref(item: &Value) -> Value {
    json!({"vault_id": item["vault_id"], "id": item["id"], "revision": item["revision"]})
}

fn assert_pack(pack: &Value, limit: u64) {
    let bytes = serde_json::to_vec(pack).unwrap().len() as u64;
    assert_eq!(pack["budget_bytes"].as_u64(), Some(bytes));
    assert!(bytes <= limit, "{bytes} exceeds {limit}");
    let refs = pack["included_refs"].as_array().unwrap();
    let items = pack["items"].as_array().unwrap();
    assert_eq!(refs.len(), items.len());
    for item in items {
        let reference = item_ref(item);
        assert_eq!(
            refs.iter()
                .filter(|candidate| **candidate == reference)
                .count(),
            1
        );
    }
    assert!(pack.get("next_due").is_some());
}

fn next_args(request: &str) -> Value {
    json!({"capabilities": [], "request_id": request})
}

async fn run_builtin(
    case: &VaultCase,
    actor: &str,
    allow: &str,
    args: &Value,
    now: &str,
    worker: &Path,
) -> Value {
    let sequence = case.next_file.fetch_add(1, Ordering::Relaxed);
    let args_file = case.root.join(format!("builtin-{sequence}.json"));
    fs::write(&args_file, serde_json::to_vec(args).unwrap()).unwrap();
    execution_report(
        timeout(
            PROCESS_BUDGET,
            Command::new(env!("CARGO_BIN_EXE_cv"))
                .env("MONTY_BINARY", worker)
                .env(CLOCK, now)
                .arg("run")
                .arg("--vault")
                .arg(&case.vault)
                .arg("--actor")
                .arg(actor)
                .arg("--allow")
                .arg(allow)
                .arg("worker.next")
                .arg("--args")
                .arg(args_file)
                .kill_on_drop(true)
                .output(),
        )
        .await
        .expect("bounded cv run")
        .expect("start cv run"),
    )
}

async fn worker_next(case: &VaultCase, actor: &str, allow: &str, args: &Value, now: &str) -> Value {
    let report = run_builtin(case, actor, allow, args, now, &worker()).await;
    assert_eq!(report["status"], "completed", "{report}");
    report
}

fn assert_recovery(result: &Value) {
    assert_eq!(result["executable"].as_bool(), Some(false), "{result}");
    assert_eq!(
        result["recovery_required"].as_bool(),
        Some(true),
        "{result}"
    );
}

fn assert_empty_poll(report: &Value) {
    let result = &report["value"];
    assert_eq!(result["executable"].as_bool(), Some(false), "{result}");
    assert_eq!(success(&result["claim"]), &Value::Null);
    assert_eq!(result["claim"]["receipt"]["changed"], false);
    assert_eq!(report["receipts"], json!([result["claim"]["receipt"]]));
    assert!(result.get("context").is_none());
}

fn executable(report: &Value) -> &Value {
    let result = &report["value"];
    assert_eq!(result["executable"].as_bool(), Some(true), "{result}");
    let status = success(&result["status"]);
    assert_eq!(status["owned_by_caller"], true);
    assert_eq!(status["status"], "current");
    assert_pack(success(&result["context"]), DEFAULT_BUDGET);
    assert_eq!(report["receipts"], json!([result["claim"]["receipt"]]));
    success(&result["claim"])
}

fn claim_expiry(claim: &Value) -> &str {
    claim["expires_at"].as_str().unwrap()
}

fn owned_args(claim: &Value, request_id: &str) -> Value {
    json!({"task_id": claim["task_ref"]["id"], "attempt_id": claim["attempt_id"],
           "token": claim["token"], "request_id": request_id})
}

async fn complete(case: &VaultCase, actor: &str, claim: &Value, refs: Value, now: &str) -> Value {
    let mut args = owned_args(claim, "complete");
    args["revision"] = claim["task_ref"]["revision"].clone();
    args["note"] = json!("Verified result");
    args["refs"] = refs;
    run_at(case, actor, &[Work], COMPLETE, &args, now).await
}

async fn observation(
    case: &VaultCase,
    actor: &str,
    request: &str,
    body: &Value,
    now: &str,
) -> Value {
    let args = creation(
        "observation",
        request,
        json!({}),
        json!({"body": body.to_string()}),
    );
    success(&run_at(case, actor, &[Work], CREATE, &args, now).await["value"]).clone()
}

async fn report_evidence(
    case: &VaultCase,
    actor: &str,
    claim: &Value,
    reference: &Value,
    note: &str,
    now: &str,
) -> Value {
    let args = json!({
        "task_id": claim["task_ref"]["id"], "attempt_id": claim["attempt_id"],
        "refs": [reference], "note": note, "request_id": format!("evidence-{note}"),
    });
    let report = run_at(case, actor, &[Work], EVIDENCE, &args, now).await;
    assert_eq!(report["receipts"], json!([report["value"]["receipt"]]));
    success(&report["value"]).clone()
}

#[derive(Debug, PartialEq, Eq)]
enum ProviderFailure {
    ReplyLost,
    Unavailable,
}

// The runner owns these provider files. Each create would add a distinct PR,
// even if another draft already carried the same marker.
struct DraftProvider(PathBuf);

impl DraftProvider {
    fn new(directory: PathBuf) -> Self {
        fs::create_dir(&directory).unwrap();
        Self(directory)
    }

    fn create_and_lose_reply(&self, marker: &str) -> Result<Value, ProviderFailure> {
        let number = self.drafts().len() + 1;
        let record = json!({
            "marker": marker, "draft": true,
            "url": format!("https://example.invalid/example/project/pull/{number}"),
        });
        fs::write(self.0.join(format!("{number}.json")), record.to_string()).unwrap();
        Err(ProviderFailure::ReplyLost)
    }

    fn unavailable(&self) -> Result<Value, ProviderFailure> {
        Err(ProviderFailure::Unavailable)
    }

    fn drafts(&self) -> Vec<Value> {
        fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| serde_json::from_slice(&fs::read(entry.unwrap().path()).unwrap()).unwrap())
            .collect()
    }

    fn find(&self, marker: &str) -> Option<Value> {
        self.drafts()
            .into_iter()
            .find(|record| record["marker"] == marker)
    }
}
