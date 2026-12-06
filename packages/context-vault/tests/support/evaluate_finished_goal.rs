use super::{recover_worker_context::recover_draft, *};

#[path = "keep_worker_receipts_deliverable.rs"]
mod keep_worker_receipts_deliverable;

const PLANNER: &str = "acceptance-planner";
const FINISH: &str = r#"
ctx.finish_goal(args["goal_id"], expected_revision=args["expected_revision"],
                expected_guidance_revision=args["expected_guidance_revision"],
                completion_note=args["completion_note"], result_refs=args["result_refs"],
                request_id=args["request_id"])
"#;

#[tokio::test]
async fn test_cv_025_goal_completion_one_byte_over_leaves_exact_limit_retry_available() {
    let case = initialized();
    let guidance = case.read(READ_GUIDANCE, &json!({})).await;
    let previous_goal = make_goal(&case, "previous-goal");
    let note = format!("{}e", "é".repeat(16 * 1024));
    let mut previous_args = finish_args(&previous_goal, &guidance, &note, json!([]));
    previous_args["request_id"] = json!("previous-finish");
    let invoke = |args: &Value| direct(&case, PLANNER, &[Work], "finish_goal", args);
    let previous_completion = invoke(&previous_args);
    let previous_done = success(&previous_completion);
    let previous_body = previous_done["item"]["body"].as_str().unwrap();
    let section = previous_body.strip_prefix(BODY).unwrap();
    assert!(section.ends_with(&note));

    let body = format!(
        "{}{BODY}",
        "g".repeat(ITEM_BODY_LIMIT - previous_body.len())
    );
    let mut create = goal_creation("boundary-goal", "boundary-goal");
    create["body"] = json!(body);
    let created = direct(&case, ACTOR, &[Work], "create_item", &create);
    let goal = success(&created);
    let task = make_task(&case, goal, "optional-task", json!({}), json!({}));
    let cancelled = case
        .transition(Work, &task, "cancelled", "cancel-optional")
        .await;
    let baseline = case.events().await;
    let revision = goal["ref"]["revision"].as_u64().unwrap() + 1;

    let longer_note = format!("{}é", note.strip_suffix('e').unwrap());
    assert_eq!(
        body.len() + section.len() + longer_note.len() - note.len(),
        ITEM_BODY_LIMIT + 1
    );
    let mut args = finish_args(goal, &guidance, &longer_note, json!([cancelled["ref"]]));
    let overflow = invoke(&args);
    let accepted_bytes = overflow["value"]["item"]["body"].as_str().map(str::len);
    assert_eq!(
        overflow["error"]["code"].as_str(),
        Some("VALIDATION_ERROR"),
        "finish_goal must reject a canonical body one byte over the limit (accepted bytes: {accepted_bytes:?})"
    );
    assert_error(&overflow, "VALIDATION_ERROR");
    assert_eq!(case.get(id(goal), None).await, item_value(goal));
    assert_eq!(case.get(id(&task), None).await, cancelled);
    assert_error(
        &case
            .call(
                &[Read],
                GET,
                &json!({"item_id": id(goal), "revision": revision}),
            )
            .await,
        "NOT_FOUND",
    );
    let absent = case.cli(PLANNER, &[Read, Work], RECEIPT, &args).await;
    assert_error(&absent["value"], "NOT_FOUND");
    assert_eq!(case.events().await, baseline);
    let saved = case
        .ok(PLANNER, &[Read, Work], RECEIPT, &previous_args)
        .await;
    assert_eq!(
        saved,
        json!({"value": previous_done, "receipt": previous_completion["receipt"]})
    );
    assert_eq!(
        read_item_ref(&case, &previous_goal["ref"]).await,
        item_value(&previous_goal)
    );
    assert_eq!(
        read_item_ref(&case, &previous_done["ref"]).await,
        item_value(previous_done)
    );

    args["completion_note"] = json!(note);
    let retry = case.cli(PLANNER, &[Work], FINISH, &args).await;
    let reply = &retry["value"];
    let done = success(reply);
    let stored = done["item"]["body"].as_str().unwrap();
    assert_eq!(stored.len(), ITEM_BODY_LIMIT);
    assert!(
        stored.strip_prefix(&body) == Some(section),
        "Goal body changed"
    );
    assert_eq!(retry["receipts"], json!([reply["receipt"]]));
    assert_finished(&case, goal, &args, &baseline, reply).await;
    let events = case.events().await;
    assert_replay(&invoke(&args), reply);
    assert_eq!(case.events().await, events);
}

#[tokio::test]
async fn test_cv_021_checked_evaluation_requires_terminal_children_and_current_revisions() {
    let case = initialized();
    let goal = make_goal(&case, "check-release");
    let child = make_task(&case, &goal, "verify-release", json!({}), json!({}));
    let cancelled = make_task(&case, &goal, "optional-check", json!({}), json!({}));
    let cancelled = case
        .transition(Work, &cancelled, "cancelled", "cancel-optional")
        .await;
    let initial_guidance = case.read(READ_GUIDANCE, &json!({})).await;
    let note = "Verified the release. The optional check was cancelled because it duplicates the required check.";
    let args = finish_args(&goal, &initial_guidance, note, json!([cancelled["ref"]]));
    assert_rejected_without_write(&case, &goal, &args, "VALIDATION_ERROR").await;

    let blocked = case
        .transition(Work, &child, "blocked", "await-input")
        .await;
    assert_rejected_without_write(&case, &goal, &args, "VALIDATION_ERROR").await;
    case.transition(Work, &blocked, "ready", "input-arrived")
        .await;
    let claim = run_at(&case, ACTOR, &[Work], CLAIM, &poll("verify"), START).await;
    let claim = success(&claim["value"]);
    assert_eq!(claim["task_ref"]["id"], id(&child));
    assert_rejected_without_write(&case, &goal, &args, "VALIDATION_ERROR").await;

    let paused = case.transition(Work, &goal, "paused", "pause-review").await;
    let guidance = write_guidance(&case, "Review required checks.", "review-policy").await;
    make_task(
        &case,
        &make_goal(&case, "unrelated-release"),
        "unrelated-unfinished",
        json!({}),
        json!({}),
    );
    let complete = r#"
ctx.complete_task(args["task_ref"]["id"], attempt_id=args["attempt_id"], token=args["token"],
                  expected_revision=args["task_ref"]["revision"], result_note="Release verified.",
                  result_refs=[], request_id="verified-release")
"#;
    let report = run_at(&case, ACTOR, &[Work], complete, claim, BEFORE_EXPIRY).await;
    let done = success(&report["value"]);
    assert_eq!(done["item"]["state"], "done");
    assert_eq!(case.get(id(&goal), None).await, paused);
    let args = finish_args(
        &paused,
        &guidance,
        note,
        json!([done["ref"], cancelled["ref"]]),
    );

    let mut stale_goal = args.clone();
    stale_goal["expected_revision"] = goal["ref"]["revision"].clone();
    let conflict =
        assert_rejected_without_write(&case, &paused, &stale_goal, "REVISION_CONFLICT").await;
    assert_eq!(conflict["error"]["details"]["current_ref"], paused["ref"]);
    let mut stale_guidance = args.clone();
    stale_guidance["expected_guidance_revision"] = initial_guidance["revision"].clone();
    let conflict =
        assert_rejected_without_write(&case, &paused, &stale_guidance, "REVISION_CONFLICT").await;
    assert_eq!(
        conflict["error"]["details"]["current_revision"],
        guidance["revision"]
    );

    assert_error(
        &case
            .call(
                &[Work],
                STATE,
                &transition(&paused, "done", "skip-evaluation"),
            )
            .await,
        "VALIDATION_ERROR",
    );
    let before = case.events().await;
    let report = case.cli(PLANNER, &[Work], FINISH, &args).await;
    let reply = &report["value"];
    assert_eq!(report["receipts"], json!([reply["receipt"]]));
    assert_finished(&case, &paused, &args, &before, reply).await;
    assert_eq!(case.get(id(&child), None).await, item_value(done));
}

#[tokio::test]
async fn test_cv_021_direct_evaluation_validates_input_and_freezes_the_result() {
    let case = initialized();
    let guidance = write_guidance(&case, "Use the signed review.", "acceptance-policy").await;
    let evidence = case
        .create(Work, "assessment", json!({"basis": []}), json!({}))
        .await;
    let goal = case
        .create(
            Work,
            "goal",
            json!({"concern_refs": [], "basis": [evidence["ref"]]}),
            json!({"work_key": "audit-release", "summary": "Review the release",
                   "tags": ["release"], "related_to": [id(&evidence)]}),
        )
        .await;
    let updated_evidence = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(&evidence, "update-evidence", json!({"body": EDIT})),
        )
        .await;
    let args = finish_args(
        &goal,
        &guidance,
        "Accepted the signed review.\r\n\n- Café release",
        json!([evidence["ref"]]),
    );
    let before = case.events().await;
    let invoke =
        |grants: &[VaultGrant], args: &Value| direct(&case, PLANNER, grants, "finish_goal", args);
    for grants in [&[Read][..], &[Policy], &[Read, Policy]] {
        assert_error(&invoke(grants, &args), "CAPABILITY_DENIED");
        let report = case.cli(PLANNER, grants, FINISH, &args).await;
        assert_error(&report["value"], "CAPABILITY_DENIED");
        assert_eq!(report["receipts"], json!([]));
    }
    let foreign_case = initialized();
    let foreign = make_goal(&foreign_case, "foreign-evidence");
    for (field, value, code) in [
        ("completion_note", json!(""), "VALIDATION_ERROR"),
        ("completion_note", json!(" \t\n"), "VALIDATION_ERROR"),
        (
            "result_refs",
            json!([{"id": id(&evidence)}]),
            "VALIDATION_ERROR",
        ),
        ("result_refs", json!([foreign["ref"]]), "VALIDATION_ERROR"),
        ("result_refs", json!([exact(&evidence, 99)]), "NOT_FOUND"),
        ("goal_id", json!(id(&evidence)), "VALIDATION_ERROR"),
        ("goal_id", json!("gol_missing"), "NOT_FOUND"),
    ] {
        let mut invalid = args.clone();
        invalid[field] = value;
        assert_error(&invoke(&[Work], &invalid), code);
    }
    let cancelled = make_goal(&case, "cancelled-goal");
    let cancelled = case
        .transition(Work, &cancelled, "cancelled", "cancel")
        .await;
    let mut invalid = args.clone();
    invalid["goal_id"] = cancelled["ref"]["id"].clone();
    invalid["expected_revision"] = cancelled["ref"]["revision"].clone();
    assert_rejected_without_write(&case, &cancelled, &invalid, "VALIDATION_ERROR").await;
    assert_eq!(case.get(id(&goal), None).await, item_value(&goal));
    assert_error(
        &case.cli(PLANNER, &[Read, Work], RECEIPT, &args).await["value"],
        "NOT_FOUND",
    );
    // The separately created and cancelled Goal accounts for both intervening events.
    let events = case.events().await;
    let previous = before.as_array().unwrap();
    let current = events.as_array().unwrap();
    assert!(current.starts_with(previous));
    assert_eq!(current.len(), previous.len() + 2);

    let original = invoke(&[Work], &args);
    let done = success(&original);
    assert_finished(&case, &goal, &args, &events, &original).await;
    let after_finish = case.events().await;
    let mut fresh_finish = finish_args(
        done,
        &guidance,
        "Replace the evaluation.",
        args["result_refs"].clone(),
    );
    fresh_finish["request_id"] = json!("finish-again");
    assert_rejected_without_write(&case, done, &fresh_finish, "VALIDATION_ERROR").await;
    assert_error(
        &case
            .call(&[Work], STATE, &transition(done, "active", "reopen-goal"))
            .await,
        "VALIDATION_ERROR",
    );
    for (index, patch) in [
        json!({"title": "Rewrite accepted goal"}),
        json!({"body": EDIT}),
        json!({"summary": "Rewrite accepted summary"}),
        json!({"fields": {"concern_refs": [], "basis": []}}),
        json!({"fields": {"concern_refs": [], "basis": [], "result_refs": [],
                         "evaluated_ref": done["ref"], "guidance_revision": 1}}),
    ]
    .into_iter()
    .enumerate()
    {
        let rewrite = edit(done, &format!("rewrite-{index}"), patch);
        assert_error(
            &case.call(&[Work], REVISE, &rewrite).await,
            "VALIDATION_ERROR",
        );
    }
    let new_child = task_args(&goal, "late-child", json!({}), json!({}));
    assert_error(
        &case.call(&[Work], CREATE, &new_child).await,
        "VALIDATION_ERROR",
    );
    assert_eq!(
        case.list(json!({"kind": "task", "goal_id": id(&goal)}))
            .await,
        json!([])
    );
    assert_eq!(case.events().await, after_finish);

    let annotation = json!({"tags": ["audited"], "related_to": [id(&cancelled)]});
    let annotated = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(done, "annotate", annotation.clone()),
        )
        .await;
    for key in ["tags", "related_to"] {
        assert_eq!(annotated["item"][key], annotation[key]);
    }
    for key in ["state", "title", "body", "fields", "work_key"] {
        assert_eq!(annotated["item"][key], done["item"][key]);
    }
    write_guidance(&case, "Later policy.", "later-policy").await;
    let events = case.events().await;
    let replay = case.cli(PLANNER, &[Work], FINISH, &args).await;
    assert_replay(&replay["value"], &original);
    assert_eq!(replay["receipts"], json!([replay["value"]["receipt"]]));
    let stored = case.ok(PLANNER, &[Read, Work], RECEIPT, &args).await;
    assert_eq!(
        stored,
        json!({"value": done, "receipt": original["receipt"]})
    );
    let mut changed = args.clone();
    changed["completion_note"] = json!("Different acceptance");
    let conflict = case.cli(PLANNER, &[Work], FINISH, &changed).await;
    assert_error(&conflict["value"], "IDEMPOTENCY_CONFLICT");
    assert_eq!(conflict["receipts"], json!([]));
    assert_eq!(case.events().await, events);

    let lookup = json!({"kind": "goal", "work_key": goal["item"]["work_key"]});
    assert_eq!(case.read(LOOKUP, &lookup).await, annotated);
    assert_eq!(read_item_ref(&case, &done["ref"]).await, item_value(done));
    let fields = &annotated["item"]["fields"];
    assert_eq!(
        read_item_ref(&case, &fields["evaluated_ref"]).await,
        item_value(&goal)
    );
    assert_eq!(
        read_item_ref(&case, &fields["result_refs"][0]).await,
        item_value(&evidence)
    );
    assert_eq!(case.get(id(&evidence), None).await, updated_evidence);
    assert_eq!(
        case.read(
            READ_GUIDANCE,
            &json!({"revision": fields["guidance_revision"]})
        )
        .await,
        guidance
    );
}

#[tokio::test]
async fn test_cv_021_planner_accepts_the_recovered_draft_with_exact_late_evidence() {
    let case = initialized();
    let recovered = recover_draft(&case).await;
    let goal = case.get(id(&recovered.goal), None).await;
    let task = case.get(id(&recovered.task), None).await;
    assert_eq!(goal, recovered.goal);
    assert_eq!(goal["item"]["state"], "active");
    assert_eq!(task, recovered.task);
    assert_eq!(task["item"]["state"], "done");
    let guidance = case.read(READ_GUIDANCE, &json!({})).await;
    let late_ref = &task["item"]["fields"]["result_refs"][0];
    let late = read_item_ref(&case, late_ref).await;
    assert_eq!(late, item_value(&recovered.late_observation));
    assert_ne!(case.get(id(&late), None).await["ref"], *late_ref);
    let observed: Value = serde_json::from_str(late["item"]["body"].as_str().unwrap()).unwrap();
    assert_eq!(observed["url"], recovered.draft["url"]);
    assert_eq!(observed["marker"], recovered.draft["marker"]);
    let url = recovered.draft["url"].as_str().unwrap();
    let note = format!(
        "Accepted draft {url}. The replacement verified the original marker and reused the same draft reported by the first attempt."
    );
    let args = finish_args(&goal, &guidance, &note, json!([task["ref"], late_ref]));
    let before = case.events().await;
    let report = case.cli(PLANNER, &[Work], FINISH, &args).await;
    assert_eq!(report["receipts"], json!([report["value"]["receipt"]]));
    assert_finished(&case, &goal, &args, &before, &report["value"]).await;
    let evaluated = success(&report["value"]);
    let links = case.links(id(&goal), "outbound").await;
    assert_edge(
        &links,
        "evaluated_ref",
        &evaluated["ref"],
        &goal["ref"],
        None,
    );
    assert_edge(&links, "result_refs", &evaluated["ref"], late_ref, None);
    assert_edge(&links, "result_refs", &evaluated["ref"], &task["ref"], None);
    let after = case.events().await;
    let mut retry = args;
    retry["result_refs"] = json!([late_ref, task["ref"], late_ref]);
    let replay = case.cli(PLANNER, &[Work], FINISH, &retry).await;
    assert_replay(&replay["value"], &report["value"]);
    assert_eq!(case.events().await, after);
}

fn finish_args(goal: &Value, guidance: &Value, note: &str, refs: Value) -> Value {
    json!({
        "goal_id": id(goal), "expected_revision": goal["ref"]["revision"],
        "expected_guidance_revision": guidance["revision"], "completion_note": note,
        "result_refs": refs, "request_id": "accept-goal",
    })
}

async fn assert_rejected_without_write(
    case: &VaultCase,
    goal: &Value,
    args: &Value,
    code: &str,
) -> Value {
    let before = case.events().await;
    let report = case.cli(PLANNER, &[Work], FINISH, args).await;
    assert_error(&report["value"], code);
    assert_eq!(report["receipts"], json!([]));
    assert_eq!(case.get(id(goal), None).await, item_value(goal));
    assert_eq!(case.events().await, before);
    assert_error(
        &case.cli(PLANNER, &[Read, Work], RECEIPT, args).await["value"],
        "NOT_FOUND",
    );
    report["value"].clone()
}

async fn assert_finished(
    case: &VaultCase,
    goal: &Value,
    args: &Value,
    before: &Value,
    reply: &Value,
) {
    let value = success(reply);
    let item = &value["item"];
    let revision = goal["ref"]["revision"].as_u64().unwrap() + 1;
    assert_eq!(value["ref"], exact(goal, revision));
    assert_eq!(item["revision"], revision);
    assert_eq!(item["state"], "done");
    assert_eq!(item["updated_by"], PLANNER);
    for key in [
        "title",
        "summary",
        "work_key",
        "tags",
        "related_to",
        "created_by",
        "created_at",
    ] {
        assert_eq!(item[key], goal["item"][key]);
    }
    let fields = &item["fields"];
    for key in ["concern_refs", "basis"] {
        assert_eq!(fields[key], goal["item"]["fields"][key]);
    }
    assert_eq!(fields["evaluated_ref"], goal["ref"]);
    assert_eq!(
        fields["guidance_revision"],
        args["expected_guidance_revision"]
    );
    let actual_refs = fields["result_refs"].as_array().expect("exact result refs");
    let expected_refs = args["result_refs"].as_array().unwrap();
    assert_eq!(actual_refs.len(), expected_refs.len());
    assert!(
        expected_refs
            .iter()
            .all(|reference| actual_refs.contains(reference))
    );
    assert_completion_section(item, goal, args["completion_note"].as_str().unwrap());
    assert_eq!(case.get(id(goal), None).await, item_value(value));
    assert_eq!(read_item_ref(case, &goal["ref"]).await, item_value(goal));

    let receipt = &reply["receipt"];
    assert_eq!(receipt["request_id"], args["request_id"]);
    assert_eq!(receipt["operation"], "finish_goal");
    assert_eq!(receipt["changed"], true);
    assert_eq!(receipt["replayed"], false);
    let events = case.events().await;
    let after = events.as_array().unwrap();
    let before = before.as_array().unwrap();
    assert!(after.starts_with(before));
    let [event] = &after[before.len()..] else {
        panic!("expected one Goal completion event: {events}");
    };
    assert_eq!(event["seq"].as_u64(), receipt["commit_seq"].as_u64());
    assert!(event["seq"].as_u64().is_some_and(|seq| seq > 0));
    assert_eq!(event["subject_type"], "item");
    assert_eq!(event["kind"], "goal");
    assert_eq!(event["id"], id(goal));
    assert_eq!(event["revision"], revision);
}

fn assert_completion_section(item: &Value, goal: &Value, expected_note: &str) {
    let original = goal["item"]["body"].as_str().unwrap();
    let appended = item["body"]
        .as_str()
        .unwrap()
        .strip_prefix(original)
        .expect("preserve the exact evaluated body");
    let (heading, note) = appended
        .trim_start_matches(['\r', '\n'])
        .split_once('\n')
        .expect("a Markdown Completion heading followed by the evaluation");
    let heading = heading.trim();
    let note = if heading == "Completion" {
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
        assert_eq!(heading.trim_matches('#').trim(), "Completion");
        note
    };
    assert_eq!(note.trim_matches(['\r', '\n']), expected_note);
}
