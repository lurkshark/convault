use super::*;

const RENEW: &str = r#"
ctx.renew_claim(args["task_id"], attempt_id=args["attempt_id"], token=args["token"],
                lease_seconds=args["lease_seconds"], request_id=args["request_id"])
"#;
const RELEASE: &str = r#"
ctx.release_claim(args["task_id"], attempt_id=args["attempt_id"], token=args["token"],
                  disposition=args["disposition"], note=args["note"], request_id=args["request_id"])
"#;
const COMPLETE: &str = r#"
ctx.complete_task(args["task_id"], attempt_id=args["attempt_id"], token=args["token"],
                  expected_revision=args["expected_revision"], result_note=args["result_note"],
                  result_refs=args["result_refs"], request_id=args["request_id"])
"#;
const EVIDENCE: &str = r#"
ctx.report_attempt_evidence(args["task_id"], attempt_id=args["attempt_id"],
                            evidence_refs=args["evidence_refs"], note=args["note"],
                            request_id=args["request_id"])
"#;
const REVOKE: &str = r#"
ctx.set_state(args["item_id"], args["state"], expected_revision=args["expected_revision"],
              revoke_claim=args["revoke_claim"], request_id=args["request_id"])
"#;
const RESULT_NOTE: &str = "Confirmed the artifact.\r\n\n- Café receipt";
const RELEASE_NOTE: &str = "Provider asked us to retry after approval.";

#[tokio::test]
async fn test_cv_026_oversized_settlements_preserve_the_current_attempt() {
    let case = initialized();
    let goal = make_goal(&case, "settlement-goal");
    let body = format!("{BODY}{}", "\u{1}".repeat(150_000));
    let task = make_task(
        &case,
        &goal,
        "settlement-task",
        json!({}),
        json!({"body": body}),
    );
    let claim = claim_live(&case);
    let claimed = claimed_record(&claim);
    let baseline = case.events().await;
    let status = status_args(&claim);
    let before = case.read(STATUS, &status).await;
    assert_eq!(before["status"], "current");

    let mut completion = complete_args(&claim, json!([]));
    completion["result_note"] = json!(format!("{RESULT_NOTE}{}", "\u{1}".repeat(30_000)));
    let mut release = release_args(&claim);
    release["request_id"] = json!("r".repeat(160_000));
    let mut revoke = transition(&claimed, "blocked", &"v".repeat(160_000));
    revoke["revoke_claim"] = json!(true);

    for (operation, args) in [
        ("complete_task", completion),
        ("release_claim", release),
        ("set_state", revoke),
    ] {
        let reply = direct(&case, ACTOR, &[Work], operation, &args);
        assert_eq!(
            reply["error"]["code"].as_str(),
            Some("BUDGET_EXCEEDED"),
            "{operation} returned ok={}",
            reply["ok"]
        );
        assert_error(&reply, "BUDGET_EXCEEDED");
        let request = json!({"request_id": args["request_id"]});
        assert_error(
            &direct(&case, ACTOR, &[Read, Work], "get_receipt", &request),
            "NOT_FOUND",
        );
        let after = case.read(STATUS, &status).await;
        for key in ["status", "owned_by_caller", "expires_at"] {
            assert_eq!(after[key], before[key], "{operation} changed {key}");
        }
        assert!(
            case.get(id(&task), None).await == claimed,
            "{operation} altered the Task"
        );
        let revision = json!({"item_id": id(&task), "revision": 3});
        assert_error(&case.call(&[Read], GET, &revision).await, "NOT_FOUND");
        assert_eq!(case.events().await, baseline);
    }
}

#[tokio::test]
async fn test_cv_026_checked_oversized_renewal_leaves_expiry_unchanged() {
    let case = initialized();
    work(&case);
    let claim = claim_at(&case, ACTOR, "renewal-claim", START).await;
    let mut args = renew_args(&claim);
    args["lease_seconds"] = json!(60);
    let before = run_at(&case, ACTOR, &[Work], RENEW, &args, START).await;
    let before = &before["value"];
    assert_instant(&success(before)["expires_at"], EXPIRY);
    let receipt = case.call(&[Read, Work], RECEIPT, &args).await;
    success(&receipt);
    let limit = FixtureLimits::default().max_result_bytes;
    let request_size = args["request_id"].as_str().unwrap().len();
    let padding = limit - serde_json::to_vec(&receipt).unwrap().len() + 1;
    let key_len = request_size + padding;
    assert!(serde_json::to_vec(before).unwrap().len() + padding <= limit);
    args["key_len"] = json!(key_len);
    let renew = RENEW.replace(r#"args["request_id"]"#, r#""k" * args["key_len"]"#);
    let feed = case.events().await;
    let halfway = "2024-07-01T12:00:30Z";
    let report = run_at(&case, ACTOR, &[Work], &renew, &args, halfway).await;
    let reply = &report["value"];
    assert_eq!(
        reply["error"]["code"].as_str(),
        Some("BUDGET_EXCEEDED"),
        "renewal returned ok={} with expiry {}",
        reply["ok"],
        reply["value"]["expires_at"]
    );
    rejected(&report, "BUDGET_EXCEEDED");
    assert_eq!(report["unresolved_request_ids"], json!([]));
    let status = read_at(&case, ACTOR, STATUS, &status_args(&claim), halfway).await;
    assert_status(&status, &claim, "current", true, "active", halfway);
    let request = json!({"request_id": "k".repeat(key_len)});
    assert_error(
        &direct(&case, ACTOR, &[Read, Work], "get_receipt", &request),
        "NOT_FOUND",
    );
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_025_task_result_one_byte_over_keeps_claim_available_for_exact_limit_retry() {
    let case = initialized();
    let (goal, previous_task) = work(&case);
    let note = "Café result e";
    let previous_claim = claim_at(&case, ACTOR, "previous-claim", START).await;
    let mut previous_args = complete_args(&previous_claim, json!([]));
    previous_args["result_note"] = json!(note);
    let report = run_at(&case, ACTOR, &[Work], COMPLETE, &previous_args, START).await;
    let previous_completion = &report["value"];
    let previous_done = success(previous_completion);
    let previous_body = previous_done["item"]["body"].as_str().unwrap();
    let section = previous_body.strip_prefix(BODY).unwrap();
    assert!(section.ends_with(note));

    // Use the generated section's byte count without prescribing its Markdown layout.
    let body = format!(
        "{}{BODY}",
        "t".repeat(ITEM_BODY_LIMIT - previous_body.len())
    );
    let task = make_task(
        &case,
        &goal,
        "boundary-task",
        json!({}),
        json!({"body": body}),
    );
    let claim_args = poll("boundary-claim");
    let report = run_at(&case, ACTOR, &[Work], CLAIM, &claim_args, START).await;
    let claim = success(&report["value"]);
    assert_eq!(claim["task_ref"]["id"], id(&task));
    let saved_claim = case.call(&[Read, Work], RECEIPT, &claim_args).await;
    assert_eq!(success(&saved_claim)["value"], *claim);
    let claimed = claimed_record(claim);
    let baseline = case.events().await;
    let revision = claimed["ref"]["revision"].as_u64().unwrap() + 1;

    let mut args = complete_args(claim, json!([previous_done["ref"]]));
    args["request_id"] = json!("complete-at-limit");
    // Replace one ASCII byte with a two-byte character while keeping the character count.
    let longer_note = "Café result é";
    assert_eq!(
        body.len() + section.len() + longer_note.len() - note.len(),
        ITEM_BODY_LIMIT + 1
    );
    args["result_note"] = json!(longer_note);
    let overflow = run_at(&case, ACTOR, &[Work], COMPLETE, &args, BEFORE_EXPIRY).await;
    let accepted_bytes = overflow["value"]["value"]["item"]["body"]
        .as_str()
        .map(str::len);
    assert_eq!(
        overflow["value"]["error"]["code"].as_str(),
        Some("VALIDATION_ERROR"),
        "complete_task must reject a canonical body one byte over the limit (accepted bytes: {accepted_bytes:?})"
    );
    rejected(&overflow, "VALIDATION_ERROR");
    assert_eq!(overflow["unresolved_request_ids"], json!([]));
    let status = read_at(&case, ACTOR, STATUS, &status_args(claim), BEFORE_EXPIRY).await;
    assert_status(&status, claim, "current", true, "active", BEFORE_EXPIRY);
    assert_eq!(case.get(id(&task), None).await, claimed);
    assert_eq!(case.get(id(&goal), None).await, item_value(&goal));
    assert_error(
        &case
            .call(
                &[Read],
                GET,
                &json!({"item_id": id(&task), "revision": revision}),
            )
            .await,
        "NOT_FOUND",
    );
    assert_error(&case.call(&[Read, Work], RECEIPT, &args).await, "NOT_FOUND");
    assert_eq!(case.events().await, baseline);
    assert_eq!(
        case.call(&[Read, Work], RECEIPT, &claim_args).await,
        saved_claim
    );
    assert_receipt_value(&case, previous_completion, &previous_args).await;
    assert_eq!(
        case.get(id(&previous_task), Some(1)).await,
        item_value(&previous_task)
    );
    assert_eq!(case.get(id(&task), Some(1)).await, item_value(&task));

    args["result_note"] = json!(note);
    let retry = run_at(&case, ACTOR, &[Work], COMPLETE, &args, BEFORE_EXPIRY).await;
    let reply = &retry["value"];
    let done = success(reply);
    let stored = done["item"]["body"].as_str().unwrap();
    assert_eq!(stored.len(), ITEM_BODY_LIMIT);
    assert!(
        stored.strip_prefix(&body) == Some(section),
        "Task body changed"
    );
    assert_eq!(done["item"]["state"], "done");
    assert_eq!(done["ref"], exact(&task, revision));
    assert_eq!(done["item"]["fields"]["result_refs"], args["result_refs"]);
    assert_eq!(reply["receipt"]["operation"], "complete_task");
    assert_eq!(reply["receipt"]["request_id"], args["request_id"]);
    assert_eq!(reply["receipt"]["replayed"], false);
    assert_eq!(retry["receipts"], json!([reply["receipt"]]));
    assert_task_event(&case, &baseline, reply).await;
    assert_eq!(case.get(id(&task), Some(revision)).await, item_value(done));
    assert_eq!(read_item_ref(&case, &claim["task_ref"]).await, claimed);
    let status = read_at(&case, ACTOR, STATUS, &status_args(claim), BEFORE_EXPIRY).await;
    assert_status(&status, claim, "completed", true, "active", BEFORE_EXPIRY);
    assert_receipt_value(&case, reply, &args).await;
    let events = case.events().await;
    let replay = run_at(&case, ACTOR, &[Work], COMPLETE, &args, EXPIRY).await;
    assert_replay(&replay["value"], reply);
    assert_eq!(replay["receipts"], json!([replay["value"]["receipt"]]));
    assert_eq!(case.events().await, events);
}

#[tokio::test]
async fn test_cv_019_requires_actor_token_and_unexpired_authority_for_each_settlement() {
    let case = initialized();
    let (goal, task) = work(&case);
    let claim = claim_at(&case, ACTOR, "claim", START).await;
    make_task(&case, &goal, "another-task", json!({}), json!({}));
    let other_claim = claim_at(&case, ACTOR, "another-claim", START).await;
    let baseline = case.events().await;

    for (operation, script, args) in [
        ("renew_claim", RENEW, renew_args(&claim)),
        ("release_claim", RELEASE, release_args(&claim)),
        ("complete_task", COMPLETE, complete_args(&claim, json!([]))),
    ] {
        let mut wrong_token = args.clone();
        wrong_token["token"] = other_claim["token"].clone();

        assert_error(
            &direct(&case, ACTOR, &[Read, Policy], operation, &args),
            "CAPABILITY_DENIED",
        );
        rejected(
            &run_at(&case, ACTOR, &[Read, Policy], script, &args, START).await,
            "CAPABILITY_DENIED",
        );
        for (actor, args, now) in [
            (EDITOR, &args, BEFORE_EXPIRY),
            (ACTOR, &wrong_token, BEFORE_EXPIRY),
            (ACTOR, &args, EXPIRY),
        ] {
            let report = run_at(&case, actor, &[Work], script, args, now).await;
            rejected(&report, "CLAIM_NOT_CURRENT");
            assert_error(
                &direct(
                    &case,
                    actor,
                    &[Read, Work],
                    "get_receipt",
                    &json!({"request_id": args["request_id"]}),
                ),
                "NOT_FOUND",
            );
        }
    }
    let expired = read_at(&case, ACTOR, STATUS, &status_args(&claim), EXPIRY).await;
    assert_status(&expired, &claim, "expired", true, "active", EXPIRY);
    assert_eq!(case.get(id(&task), None).await, claimed_record(&claim));
    assert_eq!(case.events().await, baseline);
}

#[tokio::test]
async fn test_cv_019_renewal_uses_host_time_and_preserves_the_task_and_feed() {
    let case = initialized();
    let (_, task) = work(&case);
    let claim = claim_at(&case, ACTOR, "claim", START).await;
    let args = renew_args(&claim);
    let baseline = case.events().await;

    let report = run_at(
        &case,
        ACTOR,
        &[Work],
        RENEW,
        &args,
        "2024-07-01T12:00:30.25Z",
    )
    .await;
    let envelope = &report["value"];
    assert_instant(&success(envelope)["expires_at"], "2024-07-01T12:02:00.25Z");
    assert_eq!(envelope["receipt"]["operation"], "renew_claim");
    assert_eq!(envelope["receipt"].get("commit_seq"), Some(&Value::Null));
    assert_eq!(report["receipts"], json!([envelope["receipt"]]));
    assert_eq!(case.get(id(&task), None).await, claimed_record(&claim));
    assert_eq!(case.events().await, baseline);

    let query = status_args(&claim);
    let live = read_at(&case, ACTOR, STATUS, &query, EXPIRY).await;
    assert_eq!(live["status"], "current");
    assert_eq!(live["owned_by_caller"], true);
    assert_instant(&live["expires_at"], "2024-07-01T12:02:00.25Z");
    assert_no_token(&live, &claim);
    let deadline = "2024-07-01T12:02:00.25Z";
    let expired = read_at(&case, ACTOR, STATUS, &query, deadline).await;
    assert_eq!(expired["status"], "expired");

    let replay = direct(&case, ACTOR, &[Work], "renew_claim", &args);
    assert_replay(&replay, envelope);
    let mut fresh = args.clone();
    fresh["request_id"] = json!("too-late-to-renew");
    rejected(
        &run_at(&case, ACTOR, &[Work], RENEW, &fresh, deadline).await,
        "CLAIM_NOT_CURRENT",
    );
    assert_eq!(case.events().await, baseline);
}

#[tokio::test]
async fn test_cv_019_release_records_reason_and_selects_ready_or_blocked() {
    for disposition in ["ready", "blocked"] {
        let case = initialized();
        let (_, task) = work(&case);
        // Use a live lease from the real host clock for the direct mutation.
        let claim = claim_live(&case);
        let mut args = release_args(&claim);
        args["disposition"] = json!(disposition);
        let baseline = case.events().await;
        for (key, value) in [
            ("disposition", json!("cancelled")),
            ("note", json!(" \t")),
            ("note", json!(format!("{}x", "é".repeat(1024)))),
        ] {
            let mut invalid = args.clone();
            invalid[key] = value;
            assert_error(
                &direct(&case, ACTOR, &[Work], "release_claim", &invalid),
                "VALIDATION_ERROR",
            );
        }
        assert_eq!(case.get(id(&task), None).await, claimed_record(&claim));
        assert_eq!(case.events().await, baseline);

        let release = if disposition == "ready" {
            direct(&case, ACTOR, &[Work], "release_claim", &args)
        } else {
            args["note"] = json!("é".repeat(1024));
            case.call(&[Work], RELEASE, &args).await
        };
        let value = success(&release);
        assert_eq!(value["item"]["state"], disposition);
        assert_eq!(value["item"]["body"], claim["task"]["body"]);
        assert_eq!(value["ref"], exact(&task, 3));
        assert_eq!(value["note"], args["note"]);
        assert_task_event(&case, &baseline, &release).await;
        let status = case.read(STATUS, &status_args(&claim)).await;
        assert_eq!(status["status"], "released");
        assert_eq!(status["owned_by_caller"], true);
        assert_no_token(&status, &claim);
        let status_expiry = claim["expires_at"].as_str().unwrap();
        assert_instant(&status["expires_at"], status_expiry);

        let replay = case.call(&[Work], RELEASE, &args).await;
        assert_replay(&replay, &release);
        assert_receipt_value(&case, &release, &args).await;
        let next = claim_at(&case, EDITOR, "poll-after-release", status_expiry).await;
        if disposition == "ready" {
            assert_eq!(next["task_ref"], exact(&task, 4));
            assert_eq!(next["attempt_number"], 2);
            assert_ne!(next["attempt_id"], claim["attempt_id"]);
        } else {
            assert_eq!(next, Value::Null);
        }
    }
}

#[tokio::test]
async fn test_cv_019_pausing_and_annotating_a_goal_preserves_completion_authority() {
    let case = initialized();
    let (goal, task) = work(&case);
    let queued = make_task(&case, &goal, "queued", json!({}), json!({}));
    let claim = claim_at(&case, ACTOR, "claim", START).await;
    assert_eq!(claim["task_ref"]["id"], id(&task));

    let annotated = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(
                &goal,
                "annotate-goal",
                json!({"tags": ["reviewed"], "related_to": [id(&queued)]}),
            ),
        )
        .await;
    let paused = case
        .transition(Work, &annotated, "paused", "pause-goal")
        .await;
    assert_eq!(
        claim_at(&case, EDITOR, "poll-paused", BEFORE_EXPIRY).await,
        Value::Null
    );
    let status = read_at(&case, ACTOR, STATUS, &status_args(&claim), BEFORE_EXPIRY).await;
    assert_status(&status, &claim, "current", true, "paused", BEFORE_EXPIRY);

    let args = complete_args(&claim, json!([]));
    let report = run_at(&case, ACTOR, &[Work], COMPLETE, &args, BEFORE_EXPIRY).await;
    assert_completion_signals(success(&report["value"]), "paused", false, false);
    assert_eq!(success(&report["value"])["item"]["state"], "done");
    assert_eq!(case.get(id(&goal), None).await, paused);
    assert_eq!(case.get(id(&queued), None).await, item_value(&queued));
}

#[tokio::test]
async fn test_cv_019_compares_claim_time_goal_definition_and_guidance_independently() {
    for (definition_changed, guidance_changed) in [(true, false), (false, true), (true, true)] {
        let case = initialized();
        let (goal, task) = work(&case);
        let claim = if guidance_changed {
            claim_live(&case)
        } else {
            claim_at(&case, ACTOR, "claim", START).await
        };
        let current_goal = if definition_changed {
            let changes = if guidance_changed {
                let basis = case.create(Work, "observation", json!({}), json!({})).await;
                json!({"fields": {"basis": [basis["ref"]], "concern_refs": []}})
            } else {
                json!({"body": EDIT})
            };
            case.ok(
                EDITOR,
                &[Work],
                REVISE,
                &edit(&goal, "change-goal", changes),
            )
            .await
        } else {
            // A new revision with the same operative definition is not a definition change.
            case.ok(
                EDITOR,
                &[Work],
                REVISE,
                &edit(&goal, "tag-goal", json!({"tags": ["triage"]})),
            )
            .await
        };
        if guidance_changed {
            let guidance = write_guidance(&case, EDIT, "updated-guidance").await;
            assert_ne!(guidance["revision"], claim["guidance_revision"]);
        }
        let args = complete_args(&claim, json!([]));
        let reply = if guidance_changed {
            direct(&case, ACTOR, &[Work], "complete_task", &args)
        } else {
            run_at(&case, ACTOR, &[Work], COMPLETE, &args, BEFORE_EXPIRY).await["value"].clone()
        };
        let value = success(&reply);
        assert_completion_signals(value, "active", definition_changed, guidance_changed);
        assert_eq!(value["ref"], exact(&task, 3));
        assert_eq!(case.get(id(&goal), None).await, current_goal);
        assert_eq!(
            read_item_ref(&case, &claim["goal_ref"]).await,
            item_value(&goal)
        );
    }
}

#[tokio::test]
async fn test_cv_019_completion_checks_exact_evidence_and_current_task_revision() {
    let case = initialized();
    let (goal, task) = work(&case);
    let evidence = case.create(Work, "observation", json!({}), json!({})).await;
    let assessment = case
        .create(
            Work,
            "assessment",
            json!({"basis": [evidence["ref"]]}),
            json!({}),
        )
        .await;
    let claim = claim_at(&case, ACTOR, "claim", START).await;
    let annotated = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(
                &claimed_record(&claim),
                "annotate-task",
                json!({"tags": ["has-evidence"]}),
            ),
        )
        .await;
    let updated_evidence = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(&evidence, "tag-evidence", json!({"tags": ["reviewed"]})),
        )
        .await;
    assert_ne!(updated_evidence["ref"], evidence["ref"]);

    let refs = json!([evidence["ref"], assessment["ref"]]);
    let mut args = complete_args(&claim, refs.clone());
    let baseline = case.events().await;
    let stale = run_at(&case, ACTOR, &[Work], COMPLETE, &args, BEFORE_EXPIRY).await;
    rejected(&stale, "REVISION_CONFLICT");
    assert_eq!(
        stale["value"]["error"]["details"]["current_ref"],
        annotated["ref"]
    );

    args["expected_revision"] = annotated["ref"]["revision"].clone();
    assert_invalid_refs(
        &case,
        COMPLETE,
        &args,
        "result_refs",
        &evidence,
        BEFORE_EXPIRY,
    )
    .await;
    assert_eq!(case.get(id(&task), None).await, annotated);
    assert_eq!(case.events().await, baseline);

    args["result_refs"] = json!([evidence["ref"], assessment["ref"], evidence["ref"]]);
    let report = run_at(&case, ACTOR, &[Work], COMPLETE, &args, BEFORE_EXPIRY).await;
    let completed = &report["value"];
    let value = success(completed);
    let body = value["item"]["body"].as_str().unwrap();
    let appended = body
        .strip_prefix(BODY)
        .expect("original body bytes remain intact");
    let (heading, note) = appended
        .trim_start_matches(['\r', '\n'])
        .split_once('\n')
        .expect("a Result heading followed by the note");
    let heading = heading.trim();
    let note = if heading == "Result" {
        let (underline, note) = note.split_once('\n').expect("a Markdown heading underline");
        let underline = underline.trim();
        assert!(
            !underline.is_empty()
                && (underline.bytes().all(|byte| byte == b'=')
                    || underline.bytes().all(|byte| byte == b'-'))
        );
        note
    } else {
        assert!(heading.starts_with('#'));
        assert_eq!(heading.trim_matches('#').trim(), "Result");
        note
    };
    assert_eq!(note.trim_matches(['\n', '\r']), RESULT_NOTE);
    assert_exact_ref_set(&value["item"]["fields"]["result_refs"], &refs);
    assert_eq!(value["item"]["state"], "done");
    assert_eq!(value["item"]["tags"], annotated["item"]["tags"]);
    assert_eq!(value["ref"], exact(&task, 4));
    assert_eq!(case.get(id(&task), None).await, item_value(value));
    assert_eq!(
        read_item_ref(&case, &claim["task_ref"]).await,
        claimed_record(&claim)
    );
    assert_eq!(case.get(id(&goal), None).await, item_value(&goal));
    assert_task_event(&case, &baseline, completed).await;
    let status = read_at(&case, ACTOR, STATUS, &status_args(&claim), BEFORE_EXPIRY).await;
    assert_status(&status, &claim, "completed", true, "active", BEFORE_EXPIRY);

    let links = case.links(id(&task), "outbound").await;
    for evidence in [evidence, assessment] {
        assert_edge(&links, "result_refs", &value["ref"], &evidence["ref"], None);
    }
    assert_no_token(value, &claim);
}

#[tokio::test]
async fn test_cv_019_completion_replays_after_a_lost_reply_and_later_edits() {
    let case = initialized();
    let (_, task) = work(&case);
    let first = case.create(Work, "observation", json!({}), json!({})).await;
    let second = case.create(Work, "observation", json!({}), json!({})).await;
    let claim = claim_live(&case);
    let mut args = complete_args(&claim, json!([first["ref"], second["ref"]]));
    let baseline = case.events().await;

    let rollback = case
        .execute(
            ACTOR,
            &[Work],
            COMPLETE,
            &args,
            Some(ExecutionFault::BeforeCommit {
                request_id: "complete",
            }),
        )
        .await;
    assert_eq!(
        rollback.outcome.unwrap_err().status,
        ExecutionFailureStatus::NotCommitted
    );
    assert!(rollback.receipts.is_empty());
    assert!(rollback.unresolved_request_ids.is_empty());
    assert_error(&case.call(&[Read, Work], RECEIPT, &args).await, "NOT_FOUND");
    assert_eq!(case.get(id(&task), None).await, claimed_record(&claim));
    assert_eq!(
        case.read(STATUS, &status_args(&claim)).await["status"],
        "current"
    );
    assert_eq!(case.events().await, baseline);

    let lost = case
        .execute(
            ACTOR,
            &[Work],
            COMPLETE,
            &args,
            Some(ExecutionFault::AfterCommitBeforeReply {
                request_id: "complete",
            }),
        )
        .await;
    assert_eq!(
        lost.outcome.unwrap_err().status,
        ExecutionFailureStatus::Unknown
    );
    assert!(lost.receipts.is_empty());
    assert_eq!(lost.unresolved_request_ids, ["complete"]);
    for (actor, grants, code) in [
        (EDITOR, &[Read, Work][..], "NOT_FOUND"),
        (ACTOR, &[Read, Policy][..], "CAPABILITY_DENIED"),
    ] {
        rejected(&case.cli(actor, grants, RECEIPT, &args).await, code);
    }
    let saved = case.call(&[Read, Work], RECEIPT, &args).await;
    let stored = success(&saved);
    let original = json!({"ok": true, "value": stored["value"], "receipt": stored["receipt"]});
    assert_eq!(stored["receipt"]["operation"], "complete_task");
    assert_eq!(stored["receipt"]["replayed"], false);
    assert_eq!(stored["value"]["item"]["state"], "done");
    assert_eq!(
        case.read(STATUS, &status_args(&claim)).await["status"],
        "completed"
    );
    assert_task_event(&case, &baseline, &original).await;

    let current = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(
                &stored["value"],
                "tag-completed-task",
                json!({"tags": ["audited"]}),
            ),
        )
        .await;
    let events = case.events().await;
    args["result_refs"] = json!([second["ref"], first["ref"], second["ref"]]);
    let after_expiry = "2099-01-01T00:00:00Z";
    let replay = run_at(&case, ACTOR, &[Work], COMPLETE, &args, after_expiry).await;
    assert_replay(&replay["value"], &original);
    assert_eq!(replay["receipts"], json!([replay["value"]["receipt"]]));
    assert_replay(
        &direct(&case, ACTOR, &[Work], "complete_task", &args),
        &original,
    );

    args["result_note"] = json!("Different note under the original key");
    rejected(
        &run_at(&case, ACTOR, &[Work], COMPLETE, &args, after_expiry).await,
        "IDEMPOTENCY_CONFLICT",
    );
    assert_eq!(case.get(id(&task), None).await, current);
    assert_eq!(case.events().await, events);
}

#[tokio::test]
async fn test_cv_019_revokes_explicitly_and_rolls_back_attempt_and_task_together() {
    for state in ["ready", "blocked", "cancelled"] {
        let case = initialized();
        let (_, task) = work(&case);
        let claim = claim_at(&case, ACTOR, "claim", START).await;
        let record = claimed_record(&claim);
        let mut args = transition(&record, state, "revoke");
        let baseline = case.events().await;
        rejected(
            &case.cli(EDITOR, &[Work], STATE, &args).await,
            "VALIDATION_ERROR",
        );
        args["revoke_claim"] = json!(true);
        rejected(
            &case.cli(EDITOR, &[Read, Policy], REVOKE, &args).await,
            "CAPABILITY_DENIED",
        );
        let mut invalid = args.clone();
        invalid["state"] = json!("done");
        rejected(
            &case.cli(EDITOR, &[Work], REVOKE, &invalid).await,
            "VALIDATION_ERROR",
        );
        let mut stale = args.clone();
        stale["expected_revision"] = task["ref"]["revision"].clone();
        rejected(
            &case.cli(EDITOR, &[Work], REVOKE, &stale).await,
            "REVISION_CONFLICT",
        );

        let rollback = case
            .execute(
                EDITOR,
                &[Work],
                REVOKE,
                &args,
                Some(ExecutionFault::BeforeCommit {
                    request_id: "revoke",
                }),
            )
            .await;
        assert_eq!(
            rollback.outcome.unwrap_err().status,
            ExecutionFailureStatus::NotCommitted
        );
        assert!(rollback.receipts.is_empty());
        assert!(rollback.unresolved_request_ids.is_empty());
        let query = status_args(&claim);
        let status = read_at(&case, ACTOR, STATUS, &query, BEFORE_EXPIRY).await;
        assert_status(&status, &claim, "current", true, "active", BEFORE_EXPIRY);
        assert_eq!(case.get(id(&task), None).await, record);
        assert_eq!(case.events().await, baseline);
        rejected(
            &case.cli(EDITOR, &[Read, Work], RECEIPT, &args).await,
            "NOT_FOUND",
        );

        let report = if state == "cancelled" {
            case.cli(EDITOR, &[Work], REVOKE, &args).await["value"].clone()
        } else {
            direct(&case, EDITOR, &[Work], "set_state", &args)
        };
        let value = success(&report);
        assert_eq!(value["item"]["state"], state);
        assert_eq!(value["item"]["updated_by"], EDITOR);
        assert_eq!(value["ref"], exact(&task, 3));
        assert_eq!(case.get(id(&task), None).await, item_value(value));
        assert_task_event(&case, &baseline, &report).await;
        let status = read_at(&case, ACTOR, STATUS, &query, BEFORE_EXPIRY).await;
        assert_status(&status, &claim, "revoked", true, "active", BEFORE_EXPIRY);
        let mut attempted_completion = complete_args(&claim, json!([]));
        attempted_completion["expected_revision"] = value["ref"]["revision"].clone();
        rejected(
            &run_at(
                &case,
                ACTOR,
                &[Work],
                COMPLETE,
                &attempted_completion,
                BEFORE_EXPIRY,
            )
            .await,
            "CLAIM_NOT_CURRENT",
        );
        assert_replay(
            &case.cli(EDITOR, &[Work], REVOKE, &args).await["value"],
            &report,
        );

        let next = claim_at(&case, EDITOR, "poll-after-revocation", BEFORE_EXPIRY).await;
        if state == "ready" {
            assert_eq!(next["task_ref"], exact(&task, 4));
            assert_eq!(next["attempt_number"], 2);
        } else {
            assert_eq!(next, Value::Null);
        }
    }
}

#[tokio::test]
async fn test_cv_019_retains_attributed_evidence_after_expiry_and_replacement() {
    let case = initialized();
    let (goal, task) = work(&case);
    let other_task = make_task(
        &case,
        &goal,
        "other-task",
        json!({}),
        json!({"state": "blocked"}),
    );
    let intent = case
        .create(
            Work,
            "observation",
            json!({}),
            json!({"body": "Stable effect key: draft-42"}),
        )
        .await;
    let result = case
        .create(
            Work,
            "observation",
            json!({}),
            json!({"body": "Provider returned draft-42"}),
        )
        .await;
    let old = claim_at(&case, ACTOR, "claim", START).await;
    let mut args = json!({
        "task_id": id(&task), "attempt_id": old["attempt_id"], "request_id": "intent",
        "note": "Before calling the provider", "evidence_refs": [intent["ref"]]
    });

    assert_error(
        &direct(
            &case,
            ACTOR,
            &[Read, Policy],
            "report_attempt_evidence",
            &args,
        ),
        "CAPABILITY_DENIED",
    );
    rejected(
        &run_at(&case, ACTOR, &[Read, Policy], EVIDENCE, &args, START).await,
        "CAPABILITY_DENIED",
    );
    assert_invalid_refs(&case, EVIDENCE, &args, "evidence_refs", &intent, START).await;
    let recorded = run_at(&case, ACTOR, &[Work], EVIDENCE, &args, START).await;
    assert_evidence(&recorded["value"], &args, ACTOR, false);
    assert_eq!(case.get(id(&task), None).await, claimed_record(&old));

    let original_args = args.clone();
    args["request_id"] = json!("expired-evidence");
    args["note"] = json!("Lost the provider acknowledgement");
    let expired = run_at(&case, ACTOR, &[Work], EVIDENCE, &args, EXPIRY).await;
    assert_evidence(&expired["value"], &args, ACTOR, true);
    let expired_args = args.clone();

    let next = claim_at(&case, EDITOR, "replace", EXPIRY).await;
    assert_eq!(next["task_ref"], exact(&task, 3));
    let before_append = case.get(id(&task), None).await;
    args["request_id"] = json!("late-evidence");
    args["note"] = json!("Found the provider artifact");
    args["evidence_refs"] = json!([result["ref"]]);
    let baseline = case.events().await;

    rejected(
        &run_at(&case, EDITOR, &[Work], EVIDENCE, &args, EXPIRY).await,
        "CLAIM_NOT_CURRENT",
    );
    let mut mismatch = args.clone();
    mismatch["task_id"] = json!(id(&other_task));
    rejected(
        &run_at(&case, ACTOR, &[Work], EVIDENCE, &mismatch, EXPIRY).await,
        "NOT_FOUND",
    );
    let late = direct(&case, ACTOR, &[Work], "report_attempt_evidence", &args);
    assert_evidence(&late, &args, ACTOR, true);
    assert_receipt_value(&case, &late, &args).await;
    assert_receipt_value(&case, &expired["value"], &expired_args).await;
    assert_receipt_value(&case, &recorded["value"], &original_args).await;

    let mut stale_completion = complete_args(&old, json!([result["ref"]]));
    stale_completion["expected_revision"] = next["task_ref"]["revision"].clone();
    for (script, args) in [
        (RENEW, renew_args(&old)),
        (RELEASE, release_args(&old)),
        (COMPLETE, stale_completion),
    ] {
        // Checking before the old expiry cannot restore a replaced attempt.
        rejected(
            &run_at(&case, ACTOR, &[Work], script, &args, BEFORE_EXPIRY).await,
            "CLAIM_NOT_CURRENT",
        );
    }
    let replay = run_at(&case, ACTOR, &[Work], EVIDENCE, &original_args, EXPIRY).await;
    assert_replay(&replay["value"], &recorded["value"]);
    let status = read_at(&case, EDITOR, STATUS, &status_args(&next), EXPIRY).await;
    assert_status(&status, &next, "current", true, "active", EXPIRY);
    let status = read_at(&case, ACTOR, STATUS, &status_args(&old), EXPIRY).await;
    assert_status(&status, &old, "replaced", true, "active", EXPIRY);
    assert_eq!(case.get(id(&task), None).await, before_append);
    // Evidence may have its own event. It must never publish a changed Task.
    let events = case.events().await;
    let events = events.as_array().unwrap();
    let baseline = baseline.as_array().unwrap();
    assert!(events.starts_with(baseline));
    assert!(
        events[baseline.len()..]
            .iter()
            .all(|event| { event["subject_type"] != "item" || event["id"] != id(&task) })
    );
}

#[tokio::test]
async fn test_cv_019_checked_signatures_reject_mistyped_calls_before_effects() {
    let case = initialized();
    for call in [
        "ctx.renew_claim('tsk_example', attempt_id='a', token='t', request_id='r', lease_seconds='60')",
        "ctx.release_claim('tsk_example', attempt_id='a', token='t', disposition='ready', note=42, request_id='r')",
        "ctx.complete_task('tsk_example', attempt_id='a', token='t', expected_revision='2', result_note='done', result_refs=[], request_id='r')",
        "ctx.report_attempt_evidence('tsk_example', attempt_id='a', evidence_refs='bad', note='found', request_id='r')",
        "ctx.set_state('tsk_example', 'ready', expected_revision=2, request_id='r', revoke_claim='true')",
    ] {
        let source = format!("{CREATE}\n{call}");
        let args = creation("observation", "before-typing-error", json!({}), json!({}));
        let report = case.execution(ACTOR, &[Work], &source, &args).await;
        assert_eq!(report["status"], "failed", "{call}: {report}");
        assert_eq!(report["error"]["code"], "TYPING_ERROR", "{call}: {report}");
        assert_eq!(report["receipts"], json!([]));
    }
    assert_eq!(case.events().await, json!([]));
}

fn work(case: &VaultCase) -> (Value, Value) {
    let goal = make_goal(case, "goal");
    let task = make_task(case, &goal, "task", json!({}), json!({}));
    (goal, task)
}

async fn claim_at(case: &VaultCase, actor: &str, request_id: &str, now: &str) -> Value {
    success(&run_at(case, actor, &[Work], CLAIM, &poll(request_id), now).await["value"]).clone()
}

fn claim_live(case: &VaultCase) -> Value {
    let args = json!({"capabilities": [], "lease_seconds": 3600, "request_id": "claim"});
    success(&direct(case, ACTOR, &[Work], "claim_next_task", &args)).clone()
}

fn claimed_record(claim: &Value) -> Value {
    json!({"item": claim["task"], "ref": claim["task_ref"]})
}

fn owned_args(claim: &Value, request_id: &str) -> Value {
    json!({"task_id": claim["task_ref"]["id"], "attempt_id": claim["attempt_id"],
           "token": claim["token"], "request_id": request_id})
}

fn renew_args(claim: &Value) -> Value {
    let mut args = owned_args(claim, "renew");
    args["lease_seconds"] = json!(90);
    args
}

fn release_args(claim: &Value) -> Value {
    let mut args = owned_args(claim, "release");
    args["disposition"] = json!("ready");
    args["note"] = json!(RELEASE_NOTE);
    args
}

fn complete_args(claim: &Value, refs: Value) -> Value {
    let mut args = owned_args(claim, "complete");
    args["expected_revision"] = claim["task_ref"]["revision"].clone();
    args["result_note"] = json!(RESULT_NOTE);
    args["result_refs"] = refs;
    args
}

fn rejected(report: &Value, code: &str) {
    assert_error(&report["value"], code);
    assert_eq!(report["receipts"], json!([]));
}

fn assert_completion_signals(value: &Value, goal_state: &str, definition: bool, guidance: bool) {
    assert_eq!(value["goal_state"], goal_state);
    assert_eq!(value["definition_changed"].as_bool(), Some(definition));
    assert_eq!(value["guidance_changed"].as_bool(), Some(guidance));
}

fn assert_evidence(reply: &Value, args: &Value, actor: &str, late: bool) {
    let value = success(reply);
    for key in ["task_id", "attempt_id", "note"] {
        assert_eq!(value[key], args[key]);
    }
    assert_exact_ref_set(&value["evidence_refs"], &args["evidence_refs"]);
    assert_eq!(value["owner"], actor);
    assert_eq!(value["late"].as_bool(), Some(late));
    assert_eq!(reply["receipt"]["operation"], "report_attempt_evidence");
    assert_eq!(reply["receipt"]["request_id"], args["request_id"]);
}

fn assert_exact_ref_set(actual: &Value, expected: &Value) {
    let actual = actual.as_array().expect("returned exact refs");
    let expected = expected.as_array().expect("expected exact refs");
    assert_eq!(actual.len(), expected.len());
    assert!(expected.iter().all(|reference| actual.contains(reference)));
}

async fn assert_invalid_refs(
    case: &VaultCase,
    script: &str,
    args: &Value,
    key: &str,
    evidence: &Value,
    now: &str,
) {
    let mut foreign = evidence["ref"].clone();
    let other = initialized();
    foreign["vault_id"] = json!(
        VaultStore::open(&other.vault)
            .unwrap()
            .info()
            .unwrap()
            .vault_id
    );
    for (reference, code) in [
        (json!({"id": id(evidence)}), "VALIDATION_ERROR"),
        (foreign, "VALIDATION_ERROR"),
        (exact(evidence, 999), "NOT_FOUND"),
    ] {
        let mut invalid = args.clone();
        invalid[key] = json!([evidence["ref"], reference]);
        rejected(
            &run_at(case, ACTOR, &[Work], script, &invalid, now).await,
            code,
        );
    }
}

async fn assert_receipt_value(case: &VaultCase, envelope: &Value, args: &Value) {
    let receipt = case.call(&[Read, Work], RECEIPT, args).await;
    assert_eq!(
        success(&receipt),
        &json!({"value": envelope["value"], "receipt": envelope["receipt"]})
    );
}

async fn assert_task_event(case: &VaultCase, before: &Value, envelope: &Value) {
    let after = case.events().await;
    let after = after.as_array().unwrap();
    let before = before.as_array().unwrap();
    assert!(after.starts_with(before));
    let reference = &success(envelope)["ref"];
    assert_eq!(envelope["receipt"]["changed"], true);
    let mut events = after[before.len()..]
        .iter()
        .filter(|event| event["subject_type"] == "item" && event["id"] == reference["id"]);
    let event = events.next().expect("one event for the changed Task");
    assert!(
        events.next().is_none(),
        "mutation published multiple Task events"
    );
    assert_eq!(event["kind"], "task");
    assert_eq!(event["revision"], reference["revision"]);
    let commit_seq = envelope["receipt"]["commit_seq"]
        .as_u64()
        .expect("commit sequence");
    assert!(event["seq"].as_u64().unwrap() <= commit_seq);
    assert!(
        after[before.len()..]
            .iter()
            .any(|event| event["seq"] == commit_seq)
    );
}
