use super::*;

const PROGRESS: &str = r#"
ctx.get_source_progress(args["source_id"], stream=args["stream"],
                        purpose=args["purpose"], parameters=args["parameters"])
"#;
const RECORD: &str = "ctx.record_scan(args['report'], request_id=args['request_id'])";
const STREAM: &str = "production-unresolved";
const CURSOR: &str = "z/é:8\nopaque=+";

#[tokio::test]
async fn test_cv_027_reports_discover_existing_captures_at_the_exact_reported_revisions() {
    let case = initialized();
    let original_source = create_source(&case, "original-poller");
    let reporting_source = create_source(&case, "reporting-poller");
    let captured = case
        .create(
            Work,
            "observation",
            json!({"source_ref": original_source["ref"], "origin": origin()}),
            json!({}),
        )
        .await;
    let second = case.create(Work, "observation", json!({}), json!({})).await;
    let known = case
        .create(
            Work,
            "observation",
            json!({"source_ref": reporting_source["ref"]}),
            json!({}),
        )
        .await;
    let current_source = case
        .ok(
            EDITOR,
            &[Policy],
            REVISE,
            &edit(&reporting_source, "edit-recipe", json!({"body": EDIT})),
        )
        .await;
    let current_capture = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(&captured, "tag-capture", json!({"tags": ["seen"]})),
        )
        .await;
    let reported_refs = json!([captured["ref"], second["ref"], second["ref"], known["ref"]]);
    let baseline = changes_since(&case, &json!({}), 0).await["high_water"]
        .as_u64()
        .unwrap();
    let filters = json!({"kind": "observation", "source_id": id(&reporting_source)});

    // The same captures can be reported without a Source before being acquired by one.
    let mut ad_hoc = scan(&reporting_source, "ad-hoc-discovery", reported_refs.clone());
    ad_hoc["report"]
        .as_object_mut()
        .unwrap()
        .remove("source_ref");
    ad_hoc["report"]["purpose"] = json!("investigation");
    let ad_hoc_reply = case.call(&[Work], RECORD, &ad_hoc).await;
    assert_scan(&ad_hoc_reply, &ad_hoc, ACTOR);
    ad_hoc["report"]["source_ref"] = Value::Null;
    assert_replay(&record(&case, ACTOR, &ad_hoc), &ad_hoc_reply);
    assert_eq!(
        changes_since(&case, &json!({}), baseline).await["items"],
        json!([])
    );
    assert_ids(&case.list(filters.clone()).await, &[id(&known)]);

    // A delayed report may carry historical refs without advancing Source progress.
    let args = scan(&reporting_source, "discover-captures", reported_refs);
    let written = case.cli(EDITOR, &[Work], RECORD, &args).await;
    let original = &written["value"];
    assert!(assert_recorded_scan(original, &args, EDITOR)["progress"].is_null());
    assert_eq!(written["receipts"], json!([original["receipt"]]));
    let page = changes_since(&case, &filters, baseline).await;
    let events = page["items"].as_array().unwrap();
    assert_eq!(
        events.len(),
        2,
        "fresh Source subscription missed discoveries: {page}"
    );
    for observation in [&captured, &second] {
        let event = events
            .iter()
            .find(|event| event["observation_ref"] == observation["ref"])
            .expect("discovery must use the reported Observation revision");
        assert_eq!(event["subject_type"], "source_observation");
        assert_eq!(event["source_id"], id(&reporting_source));
        assert_eq!(event["source_ref"], reporting_source["ref"]);
    }
    let last = page["high_water"].as_u64().unwrap();
    assert!(events[0]["seq"].as_u64().unwrap() > baseline);
    assert!(events[0]["seq"].as_u64().unwrap() < last);
    assert_eq!(events[1]["seq"].as_u64(), Some(last));
    assert_eq!(original["receipt"]["commit_seq"].as_u64(), Some(last));
    assert_eq!(original["receipt"]["changed"], true);
    assert_eq!(
        changes_since(&case, &json!({}), baseline).await["items"],
        page["items"]
    );
    assert_ids(
        &case.list(filters).await,
        &[id(&captured), id(&second), id(&known)],
    );

    let later = scan(
        &current_source,
        "report-again",
        json!([current_capture["ref"]]),
    );
    assert_scan(&record(&case, ACTOR, &later), &later, ACTOR);
    let recapture = creation(
        "observation",
        "capture-after-report",
        json!({"source_ref": current_source["ref"], "origin": origin()}),
        json!({}),
    );
    let repeated = case.call(&[Work], CREATE, &recapture).await;
    assert_match(&repeated, &current_capture, "observation_identity");
    assert_eq!(repeated["receipt"].get("commit_seq"), Some(&Value::Null));
    let replay = case.cli(EDITOR, &[Work], RECORD, &args).await;
    assert_replay(&replay["value"], original);
    let saved = case.ok(EDITOR, &[Read, Work], RECEIPT, &args).await;
    assert_eq!(
        saved,
        json!({"value": original["value"], "receipt": original["receipt"]})
    );
    assert_eq!(
        changes_since(&case, &json!({}), last).await["items"],
        json!([])
    );
    assert_eq!(case.get(id(&captured), None).await, current_capture);
    assert_eq!(
        case.get(id(&captured), Some(1)).await,
        item_value(&captured)
    );

    let outbound = case.links(id(&reporting_source), "outbound").await;
    assert_eq!(outbound.as_array().unwrap().len(), 3);
    for observation in [&captured, &second, &known] {
        assert_edge(
            &outbound,
            "source_observation",
            &reporting_source["ref"],
            &observation["ref"],
            None,
        );
    }
    let inbound = case.links(id(&captured), "inbound").await;
    assert_eq!(inbound.as_array().unwrap().len(), 2);
    for source in [&original_source, &reporting_source] {
        assert_edge(
            &inbound,
            "source_observation",
            &source["ref"],
            &captured["ref"],
            None,
        );
    }
}

#[tokio::test]
async fn test_cv_027_scan_discovery_and_progress_roll_back_together() {
    let case = initialized();
    let source = create_source(&case, "transactional-feed");
    let capture = case.create(Work, "observation", json!({}), json!({})).await;
    let scope = scope(&source);
    let initial = advancing(
        scan(&source, "bind-progress", json!([])),
        0,
        json!(CURSOR),
        "boundary",
    );
    let bound = record(&case, ACTOR, &initial);
    let before = case.read(PROGRESS, &scope).await;
    assert_eq!(assert_scan(&bound, &initial, ACTOR)["progress"], before);
    assert_progress(&before, &scope, &source["ref"], 1, json!(CURSOR));
    let feed = case.events().await;
    let baseline = feed.as_array().unwrap().last().unwrap()["seq"]
        .as_u64()
        .unwrap();

    let request = "retry-discovery";
    let args = advancing(
        scan(&source, request, json!([capture["ref"]])),
        1,
        json!("next/é"),
        "continue",
    );
    let mut stale = args.clone();
    stale["report"]["progress"]["expected_progress_revision"] = json!(0);
    let mut unresolved = args.clone();
    unresolved["report"]["observation_refs"] = json!([capture["ref"], exact(&capture, 99)]);
    let filters = json!({"kind": "observation", "source_id": id(&source)});
    for (invalid, code) in [(&stale, "CHECKPOINT_CONFLICT"), (&unresolved, "NOT_FOUND")] {
        assert_rejected_scan(&case, ACTOR, invalid, code).await;
        assert_eq!(case.read(PROGRESS, &scope).await, before);
        assert_eq!(case.events().await, feed);
        assert_ids(&case.list(filters.clone()).await, &[]);
        assert_eq!(case.links(id(&source), "outbound").await, json!([]));
    }

    let fault = ExecutionFault::BeforeCommit {
        request_id: request,
    };
    let rolled_back = case
        .execute(ACTOR, &[Work], RECORD, &args, Some(fault))
        .await;
    let failure = rolled_back.outcome.unwrap_err();
    assert_eq!(failure.status, ExecutionFailureStatus::NotCommitted);
    assert_eq!(failure.code, "NOT_COMMITTED");
    assert!(rolled_back.receipts.is_empty());
    assert!(rolled_back.unresolved_request_ids.is_empty());
    assert_error(&case.call(&[Read, Work], RECEIPT, &args).await, "NOT_FOUND");
    assert_eq!(case.read(PROGRESS, &scope).await, before);
    assert_eq!(case.events().await, feed);
    assert_ids(&case.list(filters.clone()).await, &[]);
    assert_eq!(case.links(id(&source), "outbound").await, json!([]));

    let written = case.cli(ACTOR, &[Work], RECORD, &args).await;
    let reply = &written["value"];
    let value = assert_recorded_scan(reply, &args, ACTOR);
    let progress = case.read(PROGRESS, &scope).await;
    assert_progress(&progress, &scope, &source["ref"], 2, json!("next/é"));
    assert_eq!(value["progress"], progress);
    let page = changes_since(&case, &json!({}), baseline).await;
    let [event] = page["items"].as_array().unwrap().as_slice() else {
        panic!("expected one discovery after retry, got {page}");
    };
    assert_eq!(event["subject_type"], "source_observation");
    assert_eq!(event["source_ref"], source["ref"]);
    assert_eq!(event["observation_ref"], capture["ref"]);
    assert!(event["seq"].as_u64().unwrap() > baseline);
    assert_eq!(reply["receipt"]["commit_seq"], event["seq"]);
    assert_eq!(written["receipts"], json!([reply["receipt"]]));
}

async fn changes_since(case: &VaultCase, filters: &Value, after_seq: u64) -> Value {
    let page = case
        .read(
            "ctx.changes('scan-discovery', filters=args['filters'], after_seq=args['after_seq'])",
            &json!({"filters": filters, "after_seq": after_seq}),
        )
        .await;
    assert_eq!(page["complete"], true);
    page
}

#[tokio::test]
async fn test_cv_027_restarts_after_capture_before_acknowledging_coverage() {
    let case = initialized();
    let source = create_source(&case, "incident-feed");
    let scope = scope(&source);
    let initial = read_progress(&case, &scope);
    assert_progress(&initial, &scope, &Value::Null, 0, Value::Null);

    let capture_args = creation(
        "observation",
        "capture-before-stop",
        json!({"source_ref": source["ref"], "origin": origin()}),
        json!({}),
    );
    let interrupted = case
        .execution(
            ACTOR,
            &[Work],
            &format!("{CREATE}\nraise RuntimeError('poller stopped before reporting')"),
            &capture_args,
        )
        .await;
    assert_eq!(interrupted["status"], "failed");
    assert_eq!(interrupted["error"]["code"], "EXECUTION_ERROR");
    let saved = case.ok(ACTOR, &[Read, Work], RECEIPT, &capture_args).await;
    assert_eq!(interrupted["receipts"], json!([saved["receipt"]]));
    let capture = &saved["value"];
    assert_eq!(capture["created"], true);
    assert_eq!(case.get(id(capture), Some(1)).await, item_value(capture));
    assert_eq!(case.read(PROGRESS, &scope).await, initial);

    let feed = case.events().await;
    let mut retry = capture_args;
    retry["request_id"] = json!("capture-after-restart");
    let recovered = case.cli(EDITOR, &[Work], CREATE, &retry).await;
    assert_match(&recovered["value"], capture, "observation_identity");
    assert_ne!(interrupted["execution_id"], recovered["execution_id"]);
    assert_eq!(case.read(PROGRESS, &scope).await, initial);
    // The report still names the exact capture after a later item edit.
    let annotated = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(capture, "tag-capture", json!({"tags": ["seen"]})),
        )
        .await;
    assert_eq!(annotated["ref"], exact(capture, 2));
    let before = case.events().await;
    assert_eq!(
        before.as_array().unwrap().len(),
        feed.as_array().unwrap().len() + 1
    );

    let args = advancing(
        scan(&source, "acknowledge", json!([capture["ref"]])),
        0,
        json!(CURSOR),
        "boundary",
    );
    let rolled_back = case
        .execute(
            EDITOR,
            &[Work],
            RECORD,
            &args,
            Some(ExecutionFault::BeforeCommit {
                request_id: "acknowledge",
            }),
        )
        .await;
    assert_eq!(
        rolled_back.outcome.unwrap_err().status,
        ExecutionFailureStatus::NotCommitted
    );
    assert!(rolled_back.receipts.is_empty());
    assert!(rolled_back.unresolved_request_ids.is_empty());
    assert_error(
        &case.cli(EDITOR, &[Read, Work], RECEIPT, &args).await["value"],
        "NOT_FOUND",
    );
    assert_eq!(case.read(PROGRESS, &scope).await, initial);

    let written = case.cli(EDITOR, &[Work], RECORD, &args).await;
    let original = &written["value"];
    let value = assert_scan(original, &args, EDITOR);
    assert_eq!(written["receipts"], json!([original["receipt"]]));
    let current = case.read(PROGRESS, &scope).await;
    assert_progress(&current, &scope, &source["ref"], 1, json!(CURSOR));
    assert_eq!(value["progress"], current);
    assert_eq!(case.get(id(capture), Some(1)).await, item_value(capture));
    assert_eq!(case.get(id(&source), None).await, item_value(&source));
    assert_eq!(case.events().await, before);
}

#[tokio::test]
async fn test_cv_027_out_of_order_pollers_preserve_winning_progress_and_exact_replay() {
    let case = initialized();
    let source = create_source(&case, "shared-feed");
    let scope = scope(&source);
    let start = case.cli(ACTOR, &[Read], PROGRESS, &scope).await;
    let other_start = case.cli(EDITOR, &[Read], PROGRESS, &scope).await;
    assert_ne!(start["execution_id"], other_start["execution_id"]);
    let initial = success(&start["value"]);
    assert_eq!(success(&other_start["value"]), initial);
    assert_progress(initial, &scope, &Value::Null, 0, Value::Null);

    let older_capture = case
        .create(
            Work,
            "observation",
            json!({"source_ref": source["ref"]}),
            json!({}),
        )
        .await;
    let newer_capture = case
        .create(
            Work,
            "observation",
            json!({"source_ref": source["ref"]}),
            json!({}),
        )
        .await;
    let before = case.events().await;
    let reports = [
        (&older_capture, "older-poller", "z:older"),
        (&newer_capture, "newer-poller", "a:newer"),
    ]
    .map(|(capture, request, cursor)| {
        advancing(
            scan(&source, request, json!([capture["ref"]])),
            initial["progress_revision"].as_i64().unwrap(),
            json!(cursor),
            "boundary",
        )
    });
    let [older, newer] = reports;
    let winner = case.cli(EDITOR, &[Work], RECORD, &newer).await;
    assert_scan(&winner["value"], &newer, EDITOR);
    assert_rejected_scan(&case, ACTOR, &older, "CHECKPOINT_CONFLICT").await;
    let current = case.read(PROGRESS, &scope).await;
    assert_progress(&current, &scope, &source["ref"], 1, json!("a:newer"));
    assert_eq!(
        case.get(id(&older_capture), Some(1)).await,
        item_value(&older_capture)
    );
    assert_eq!(case.events().await, before);

    let next = advancing(
        scan(&source, "next-prefix", json!([])),
        1,
        json!("0:next"),
        "continue",
    );
    let response = record(&case, ACTOR, &next);
    assert_scan(&response, &next, ACTOR);
    let current = case.read(PROGRESS, &scope).await;
    assert_progress(&current, &scope, &source["ref"], 2, json!("0:next"));

    case.transition(Policy, &source, "paused", "pause-before-replay")
        .await;
    let before_replay = case.events().await;
    let replay = record(&case, EDITOR, &newer);
    assert_replay(&replay, &winner["value"]);
    let stored = case.ok(EDITOR, &[Read, Work], RECEIPT, &newer).await;
    assert_eq!(
        stored,
        json!({"value": winner["value"]["value"], "receipt": winner["value"]["receipt"]})
    );
    let mut different = newer;
    different["report"]["coverage"] = json!("A different prefix.");
    assert_error(&record(&case, EDITOR, &different), "IDEMPOTENCY_CONFLICT");
    assert_eq!(case.read(PROGRESS, &scope).await, current);
    assert_eq!(case.events().await, before_replay);
}

#[tokio::test]
async fn test_cv_027_retains_each_outcome_and_isolates_canonical_scopes() {
    let case = initialized();
    let source = create_source(&case, "coverage-feed");
    let another = create_source(&case, "independent-feed");
    let scope = scope(&source);
    let first = case
        .create(
            Work,
            "observation",
            json!({"source_ref": source["ref"]}),
            json!({}),
        )
        .await;
    let second = case
        .create(
            Work,
            "observation",
            json!({"source_ref": source["ref"]}),
            json!({}),
        )
        .await;
    let before = case.events().await;
    let complete = advancing(
        scan(&source, "empty-success", json!([])),
        0,
        json!(CURSOR),
        "boundary",
    );
    assert_scan(&record(&case, ACTOR, &complete), &complete, ACTOR);

    let mut partial = advancing(
        scan(
            &source,
            "partial-prefix",
            json!([second["ref"], first["ref"]]),
        ),
        1,
        json!("a/é\u{0}"),
        "continue",
    );
    partial["report"]["outcome"] = json!("partial");
    partial["report"]["coverage"] = json!("Covered page 2 only.\r\nPage 3 is still pending.");
    let written = case.cli(EDITOR, &[Work], RECORD, &partial).await;
    assert_scan(&written["value"], &partial, EDITOR);
    let current = read_progress(&case, &scope);
    assert_progress(&current, &scope, &source["ref"], 2, json!("a/é\u{0}"));
    assert_eq!(success(&written["value"])["progress"], current);

    let mut unavailable = scan(&source, "provider-unavailable", json!([]));
    unavailable["report"]["outcome"] = json!("unavailable");
    unavailable["report"]["coverage"] = json!("The provider returned no page.");
    unavailable["report"]["diagnostic"] = json!("Request timed out before receiving headers.");
    let reply = record(&case, ACTOR, &unavailable);
    assert!(assert_scan(&reply, &unavailable, ACTOR)["progress"].is_null());
    assert_ne!(
        reply["value"]["scan_id"],
        written["value"]["value"]["scan_id"]
    );
    assert_eq!(case.read(PROGRESS, &scope).await, current);

    // Build the same nested map in a different insertion order inside Monty.
    let reordered = r#"
ctx.get_source_progress(args["source_id"], stream=args["stream"], purpose=args["purpose"],
    parameters={"query": {"labels": ["urgent", "café"], "open": True}, "environment": "production"})
"#;
    assert_eq!(case.read(reordered, &scope).await, current);
    for (key, value) in [
        ("source_id", json!(id(&another))),
        ("stream", json!("other-stream")),
        ("purpose", json!("investigation")),
        (
            "parameters",
            json!({"environment": "production", "query": {"open": true, "labels": ["café", "urgent"]}}),
        ),
    ] {
        let mut independent = scope.clone();
        independent[key] = value;
        let progress = case.read(PROGRESS, &independent).await;
        assert_progress(&progress, &independent, &Value::Null, 0, Value::Null);
    }
    assert_eq!(case.events().await, before);
}

#[tokio::test]
async fn test_cv_027_requires_explicit_rebinding_and_keeps_old_or_paused_reports() {
    let case = initialized();
    let mut current_source = create_source(&case, "changing-feed");
    let scope = scope(&current_source);
    let first = advancing(
        scan(&current_source, "first-boundary", json!([])),
        0,
        json!(CURSOR),
        "boundary",
    );
    assert_scan(&record(&case, ACTOR, &first), &first, ACTOR);
    let capture = case
        .create(
            Work,
            "observation",
            json!({"source_ref": current_source["ref"]}),
            json!({}),
        )
        .await;

    for (index, mode) in ["restart", "backfill", "boundary"].into_iter().enumerate() {
        let prior = read_progress(&case, &scope);
        let old_source = current_source;
        current_source = case
            .ok(
                EDITOR,
                &[Policy],
                REVISE,
                &edit(
                    &old_source,
                    &format!("change-for-{mode}"),
                    json!({"body": format!("Poll a new query for {mode}")}),
                ),
            )
            .await;
        let baseline = case.events().await;
        let revision = index as i64 + 1;
        let prior_cursor = prior["cursor"].clone();
        assert_progress(&prior, &scope, &old_source["ref"], revision, prior_cursor);

        let old = scan(&old_source, &format!("old-{mode}"), json!([capture["ref"]]));
        let old_advance = advancing(old.clone(), revision, json!("old-query-cursor"), "continue");
        assert_rejected_scan(&case, ACTOR, &old_advance, "DEFINITION_CHANGED").await;
        let historical = case.cli(ACTOR, &[Work], RECORD, &old).await;
        assert!(assert_scan(&historical["value"], &old, ACTOR)["progress"].is_null());

        let fresh = scan(&current_source, &format!("explicit-{mode}"), json!([]));
        let cursor = match mode {
            "restart" => Value::Null,
            "backfill" => json!("backfill/1"),
            _ => json!("explicit/boundary"),
        };
        let implicit = advancing(fresh.clone(), revision, cursor.clone(), "continue");
        assert_rejected_scan(&case, ACTOR, &implicit, "DEFINITION_CHANGED").await;
        let explicit = advancing(fresh, revision, cursor.clone(), mode);
        let mut blank = explicit.clone();
        blank["report"]["progress"]["progress_note"] = json!(" \t");
        assert_rejected_scan(&case, ACTOR, &blank, "VALIDATION_ERROR").await;
        assert_eq!(case.read(PROGRESS, &scope).await, prior);

        let accepted = record(&case, ACTOR, &explicit);
        let progress = read_progress(&case, &scope);
        assert_eq!(
            assert_scan(&accepted, &explicit, ACTOR)["progress"],
            progress
        );
        assert_progress(
            &progress,
            &scope,
            &current_source["ref"],
            revision + 1,
            cursor,
        );
        let saved = case.ok(ACTOR, &[Read, Work], RECEIPT, &old).await;
        assert_eq!(saved["value"], historical["value"]["value"]);
        assert_eq!(
            case.get(id(&old_source), old_source["ref"]["revision"].as_u64())
                .await,
            item_value(&old_source)
        );
        assert_eq!(case.events().await, baseline);
    }

    let paused = case
        .transition(Policy, &current_source, "paused", "pause-feed")
        .await;
    let baseline = case.events().await;
    let before = read_progress(&case, &scope);
    let report = scan(&paused, "paused-report", json!([capture["ref"]]));
    let advance = advancing(report.clone(), 4, json!("paused-cursor"), "boundary");
    assert_rejected_scan(&case, ACTOR, &advance, "DEFINITION_CHANGED").await;
    let recorded = record(&case, ACTOR, &report);
    assert!(assert_scan(&recorded, &report, ACTOR)["progress"].is_null());
    assert_eq!(case.read(PROGRESS, &scope).await, before);
    assert_eq!(case.get(id(&paused), None).await, paused);
    assert_eq!(case.events().await, baseline);
}

#[tokio::test]
async fn test_cv_027_rejects_invalid_reports_without_receipts_or_cursor_changes() {
    let case = initialized();
    let source = create_source(&case, "validation-feed");
    let scope = scope(&source);
    let capture = case
        .create(
            Work,
            "observation",
            json!({"source_ref": source["ref"]}),
            json!({}),
        )
        .await;
    let foreign = initialized()
        .create(Work, "observation", json!({}), json!({}))
        .await;
    let initial = read_progress(&case, &scope);
    let new_continue = advancing(
        scan(&source, "no-prior-binding", json!([])),
        0,
        json!(CURSOR),
        "continue",
    );
    assert_rejected_scan(&case, ACTOR, &new_continue, "DEFINITION_CHANGED").await;
    assert_eq!(read_progress(&case, &scope), initial);

    let first = advancing(
        scan(&source, "initial-boundary", json!([])),
        0,
        json!(CURSOR),
        "boundary",
    );
    assert_scan(&record(&case, ACTOR, &first), &first, ACTOR);
    let before = read_progress(&case, &scope);
    let feed = case.events().await;
    let valid = advancing(
        scan(&source, "rejected-then-retried", json!([capture["ref"]])),
        1,
        json!("next"),
        "continue",
    );

    for (pointer, value, code) in [
        ("/report/source_ref", Value::Null, "VALIDATION_ERROR"),
        (
            "/report/source_ref",
            capture["ref"].clone(),
            "VALIDATION_ERROR",
        ),
        ("/report/source_ref", exact(&source, 99), "NOT_FOUND"),
        ("/report/stream", json!(""), "VALIDATION_ERROR"),
        ("/report/purpose", json!("background"), "VALIDATION_ERROR"),
        ("/report/parameters", json!([]), "VALIDATION_ERROR"),
        (
            "/report/parameters",
            json!({"query": [1.5]}),
            "VALIDATION_ERROR",
        ),
        ("/report/outcome", json!("unknown"), "VALIDATION_ERROR"),
        ("/report/outcome", json!("unavailable"), "VALIDATION_ERROR"),
        ("/report/coverage", json!(""), "VALIDATION_ERROR"),
        (
            "/report/observation_refs",
            json!([capture["ref"], {"id": id(&capture)}]),
            "VALIDATION_ERROR",
        ),
        (
            "/report/observation_refs",
            json!([capture["ref"], source["ref"]]),
            "VALIDATION_ERROR",
        ),
        (
            "/report/observation_refs",
            json!([capture["ref"], foreign["ref"]]),
            "VALIDATION_ERROR",
        ),
        (
            "/report/observation_refs",
            json!([capture["ref"], exact(&capture, 99)]),
            "NOT_FOUND",
        ),
        (
            "/report/progress/cursor_after",
            json!(23),
            "VALIDATION_ERROR",
        ),
        (
            "/report/progress/expected_progress_revision",
            json!(-1),
            "VALIDATION_ERROR",
        ),
        (
            "/report/progress/progress_mode",
            json!("force"),
            "VALIDATION_ERROR",
        ),
    ] {
        let mut invalid = valid.clone();
        *invalid.pointer_mut(pointer).unwrap() = value;
        let reply = record(&case, ACTOR, &invalid);
        assert_eq!(reply["error"]["code"], code, "invalid {pointer}: {reply}");
        assert_error(&reply, code);
        assert_eq!(read_progress(&case, &scope), before, "invalid {pointer}");
    }
    for (key, value) in [
        ("recorded_by", json!(EDITOR)),
        ("recorded_at", json!("2099-01-01T00:00:00Z")),
    ] {
        let mut spoofed = valid.clone();
        spoofed["report"][key] = value;
        assert_rejected_scan(&case, ACTOR, &spoofed, "VALIDATION_ERROR").await;
    }

    let mut ad_hoc = scan(&source, "ad-hoc-report", json!([capture["ref"]]));
    ad_hoc["report"]["source_ref"] = Value::Null;
    ad_hoc["report"]["purpose"] = json!("investigation");
    let mut unresolved = ad_hoc.clone();
    unresolved["report"]["observation_refs"] = json!([exact(&capture, 99)]);
    assert_rejected_scan(&case, ACTOR, &unresolved, "NOT_FOUND").await;
    let ad_hoc_reply = case.cli(ACTOR, &[Work], RECORD, &ad_hoc).await;
    assert!(assert_scan(&ad_hoc_reply["value"], &ad_hoc, ACTOR)["progress"].is_null());
    assert_error(
        &case.call(&[Read, Work], RECEIPT, &valid).await,
        "NOT_FOUND",
    );
    assert_eq!(case.read(PROGRESS, &scope).await, before);
    let succeeded = case.cli(ACTOR, &[Work], RECORD, &valid).await;
    assert_scan(&succeeded["value"], &valid, ACTOR);
    assert_progress(
        &case.read(PROGRESS, &scope).await,
        &scope,
        &source["ref"],
        2,
        json!("next"),
    );
    assert_eq!(case.get(id(&capture), None).await, item_value(&capture));
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_027_checks_signatures_and_host_grants_in_both_entry_points() {
    let case = initialized();
    let source = create_source(&case, "grants-feed");
    let scope = scope(&source);
    let args = advancing(
        scan(&source, "authorized-scan", json!([])),
        0,
        json!(CURSOR),
        "boundary",
    );
    let before = case.events().await;

    for (name, script, input, grants) in [
        ("get_source_progress", PROGRESS, &scope, &[Work, Policy][..]),
        ("record_scan", RECORD, &args, &[Read, Policy][..]),
    ] {
        assert_error(
            &direct(&case, ACTOR, grants, name, input),
            "CAPABILITY_DENIED",
        );
        let denied = case.cli(ACTOR, grants, script, input).await;
        assert_error(&denied["value"], "CAPABILITY_DENIED");
        assert_eq!(denied["receipts"], json!([]));
    }
    for (key, value, code) in [
        ("source_id", json!("obs_wrong_kind"), "VALIDATION_ERROR"),
        ("source_id", json!("src_missing"), "NOT_FOUND"),
        ("stream", json!(""), "VALIDATION_ERROR"),
        ("purpose", json!("unsupported"), "VALIDATION_ERROR"),
        ("parameters", json!([]), "VALIDATION_ERROR"),
    ] {
        let mut bad_scope = scope.clone();
        bad_scope[key] = value;
        assert_error(
            &direct(&case, ACTOR, &[Read], "get_source_progress", &bad_scope),
            code,
        );
        assert_error(&case.call(&[Read], PROGRESS, &bad_scope).await, code);
    }
    for bad_call in [
        "ctx.get_source_progress(17, stream='feed', purpose='routine', parameters={})",
        "ctx.record_scan('invalid report', request_id='never')",
    ] {
        let program = format!("{RECORD}\n{bad_call}");
        let failed = case.execution(ACTOR, &[Read, Work], &program, &args).await;
        assert_eq!(failed["status"], "failed", "{failed}");
        assert_eq!(failed["error"]["code"], "TYPING_ERROR");
        assert_eq!(failed["receipts"], json!([]));
    }
    assert_error(&case.call(&[Read, Work], RECEIPT, &args).await, "NOT_FOUND");
    assert_progress(
        &case.read(PROGRESS, &scope).await,
        &scope,
        &Value::Null,
        0,
        Value::Null,
    );
    let mut empty_key = args.clone();
    empty_key["request_id"] = json!("");
    assert_error(
        &case.call(&[Work], RECORD, &empty_key).await,
        "VALIDATION_ERROR",
    );

    let accepted = record(&case, ACTOR, &args);
    assert_scan(&accepted, &args, ACTOR);
    assert_error(
        &case.call(&[Read, Policy], RECORD, &args).await,
        "CAPABILITY_DENIED",
    );
    assert_error(
        &case.call(&[Read], RECEIPT, &args).await,
        "CAPABILITY_DENIED",
    );
    assert_error(
        &case.cli(EDITOR, &[Read, Work], RECEIPT, &args).await["value"],
        "NOT_FOUND",
    );
    assert_replay(&case.call(&[Work], RECORD, &args).await, &accepted);
    assert_eq!(case.events().await, before);
}

fn initialized() -> VaultCase {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    case
}

fn create_source(case: &VaultCase, request: &str) -> Value {
    let args = creation("source", request, source_fields(), json!({}));
    success(&direct(case, ACTOR, &[Policy], "create_item", &args)).clone()
}

fn scope(source: &Value) -> Value {
    json!({"source_id": id(source), "stream": STREAM, "purpose": "routine", "parameters": {
        "environment": "production", "query": {"open": true, "labels": ["urgent", "café"]}
    }})
}

fn scan(source: &Value, request_id: &str, refs: Value) -> Value {
    let scope = scope(source);
    json!({"request_id": request_id, "report": {
        "source_ref": source["ref"], "stream": scope["stream"], "purpose": scope["purpose"],
        "parameters": scope["parameters"], "outcome": "complete",
        "coverage": "Checked this provider page.\r\nCafé alerts only.", "observation_refs": refs,
        "diagnostic": null,
    }})
}

fn advancing(mut args: Value, revision: i64, cursor: Value, mode: &str) -> Value {
    args["report"]["progress"] = json!({
        "expected_progress_revision": revision, "cursor_after": cursor, "progress_mode": mode,
        "progress_note": if mode == "continue" { "" } else { "Use the documented provider window." },
    });
    args
}

fn read_progress(case: &VaultCase, scope: &Value) -> Value {
    let reply = direct(case, ACTOR, &[Read], "get_source_progress", scope);
    assert_eq!(reply.get("receipt"), Some(&Value::Null));
    success(&reply).clone()
}

fn record(case: &VaultCase, actor: &str, args: &Value) -> Value {
    direct(case, actor, &[Work], "record_scan", args)
}

fn assert_progress(progress: &Value, scope: &Value, binding: &Value, revision: i64, cursor: Value) {
    for (key, expected) in scope.as_object().unwrap() {
        assert_eq!(&progress[key], expected, "progress {key}: {progress}");
    }
    assert_eq!(progress.get("source_ref"), Some(binding));
    assert_eq!(progress["progress_revision"].as_i64(), Some(revision));
    assert_eq!(progress.get("cursor"), Some(&cursor));
}

fn assert_scan<'a>(reply: &'a Value, args: &Value, actor: &str) -> &'a Value {
    let value = assert_recorded_scan(reply, args, actor);
    assert_eq!(reply["receipt"].get("commit_seq"), Some(&Value::Null));
    value
}

fn assert_recorded_scan<'a>(reply: &'a Value, args: &Value, actor: &str) -> &'a Value {
    let value = success(reply);
    assert!(value["scan_id"].as_str().is_some_and(|id| !id.is_empty()));
    for (key, expected) in args["report"].as_object().unwrap() {
        assert_eq!(&value["report"][key], expected, "historical {key}: {value}");
    }
    assert_eq!(value["recorded_by"], actor);
    assert_utc(&value["recorded_at"]);
    assert_eq!(reply["receipt"]["request_id"], args["request_id"]);
    assert_eq!(reply["receipt"]["operation"], "record_scan");
    assert_eq!(reply["receipt"]["replayed"], false);
    value
}

async fn assert_rejected_scan(case: &VaultCase, actor: &str, args: &Value, code: &str) {
    let rejected = case.cli(actor, &[Work], RECORD, args).await;
    assert_error(&rejected["value"], code);
    assert_eq!(rejected["receipts"], json!([]));
    let saved = case.cli(actor, &[Read, Work], RECEIPT, args).await;
    assert_error(&saved["value"], "NOT_FOUND");
}

#[tokio::test]
async fn test_cv_043_cli_keeps_incomplete_and_historical_coverage_separate() {
    let case = initialized();
    let source = create_source(&case, "coverage-source");
    let scope = scope(&source);
    let first = advancing(
        scan(&source, "coverage-complete", json!([])),
        0,
        json!("acknowledged"),
        "boundary",
    );
    let complete = record(&case, ACTOR, &first)["value"].clone();
    let mut next = scan(&source, "coverage-partial", json!([]));
    next["report"]["outcome"] = json!("partial");
    next["report"]["coverage"] = json!("First provider page only");
    let partial = record(&case, ACTOR, &next)["value"].clone();
    let mut unrelated = scan(&source, "coverage-investigation", json!([]));
    unrelated["report"]["source_ref"] = Value::Null;
    assert_scan(&record(&case, ACTOR, &unrelated), &unrelated, ACTOR);
    unrelated["request_id"] = json!("coverage-other-scope");
    unrelated["report"]["source_ref"] = source["ref"].clone();
    unrelated["report"]["parameters"] = json!({"different": true});
    assert_scan(&record(&case, ACTOR, &unrelated), &unrelated, ACTOR);
    let coverage = r#"
ctx.get_source_progress(args["source_id"], stream=args["stream"], purpose=args["purpose"],
                        parameters=args["parameters"], include_scans=True)
"#;
    let current = case.ok(EDITOR, &[Read], coverage, &scope).await;
    assert_eq!(current["latest_scan"]["scan_id"], partial["scan_id"]);
    assert_eq!(current["latest_scan"]["outcome"], "partial");
    assert_eq!(
        current["latest_scan"]["recorded_at"],
        partial["recorded_at"]
    );
    assert_eq!(current["latest_scan"]["source_ref"], source["ref"]);
    assert_eq!(
        current["latest_complete"]["coverage"],
        first["report"]["coverage"]
    );
    assert_eq!(
        current["latest_scan"]["coverage"],
        "First provider page only"
    );
    assert_eq!(current["latest_complete"]["scan_id"], complete["scan_id"]);
    assert_eq!(
        current["latest_complete"]["recorded_at"],
        complete["recorded_at"]
    );
    assert_eq!(current["latest_complete"]["source_ref"], source["ref"]);
    assert_eq!(current["latest_complete"]["definition_compatible"], true);
    assert_eq!(current["current_source_ref"], source["ref"]);
    assert_eq!(current["source_state"], "active");
    assert!(current["checked_at"].as_str().unwrap().ends_with('Z'));
    assert_progress(&current, &scope, &source["ref"], 1, json!("acknowledged"));

    let mut unavailable = scan(&source, "coverage-unavailable", json!([]));
    unavailable["report"]["outcome"] = json!("unavailable");
    let failed = record(&case, ACTOR, &unavailable)["value"].clone();
    let after = case.ok(EDITOR, &[Read], coverage, &scope).await;
    assert_eq!(after["latest_scan"]["scan_id"], failed["scan_id"]);
    assert_eq!(after["latest_scan"]["outcome"], "unavailable");
    assert_eq!(after["latest_complete"], current["latest_complete"]);
    assert_progress(&after, &scope, &source["ref"], 1, json!("acknowledged"));

    let edited = case
        .ok(
            EDITOR,
            &[Policy],
            REVISE,
            &edit(&source, "coverage-edit", json!({"body": EDIT})),
        )
        .await;
    let historical = case.ok(EDITOR, &[Read], coverage, &scope).await;
    assert_eq!(historical["current_source_ref"], edited["ref"]);
    assert_eq!(historical["latest_scan"]["definition_compatible"], false);
    assert_eq!(
        historical["latest_complete"]["definition_compatible"],
        false
    );
    assert_eq!(historical["latest_complete"]["source_ref"], source["ref"]);
    assert_progress(
        &historical,
        &scope,
        &source["ref"],
        1,
        json!("acknowledged"),
    );
}
