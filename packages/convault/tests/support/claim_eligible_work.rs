use rusqlite::{Connection, params};

use super::{work_identity::goal_creation, *};

#[path = "evaluate_finished_goal.rs"]
mod evaluate_finished_goal;
#[path = "recover_worker_context.rs"]
mod recover_worker_context;
#[path = "settle_worker_attempt.rs"]
mod settle_worker_attempt;

const CLOCK: &str = "CV_TEST_NOW";
const START: &str = "2024-07-01T12:00:00Z";
const BEFORE_EXPIRY: &str = "2024-07-01T12:00:59.999Z";
const EXPIRY: &str = "2024-07-01T12:01:00Z";
const NEXT_EXPIRY: &str = "2024-07-01T12:02:00Z";
const ITEM_BODY_LIMIT: usize = 256 * 1024;
const PEEK: &str =
    "ctx.peek_next_task(capabilities=args['capabilities'], goal_id=args.get('goal_id'))";
const CLAIM: &str = r#"
ctx.claim_next_task(capabilities=args['capabilities'], goal_id=args.get('goal_id'),
                    lease_seconds=args['lease_seconds'], request_id=args['request_id'])
"#;
const CLAIM_DEFAULT: &str =
    "ctx.claim_next_task(capabilities=args['capabilities'], request_id=args['request_id'])";
const STATUS: &str = "ctx.get_claim_status(args['task_id'], args['attempt_id'])";

#[cfg(unix)]
#[tokio::test]
async fn test_cv_018_cli_races_make_one_owner_and_replace_at_exact_expiry() {
    use super::identity_race::race_work_callbacks;

    let case = initialized();
    let goal = make_goal(&case, "intake");
    let task = make_task(&case, &goal, "prerequisite", json!({}), json!({}));
    make_task(
        &case,
        &goal,
        "dependent",
        json!({"dependencies": [id(&task)], "priority": 100}),
        json!({}),
    );
    let guidance = case.read(READ_GUIDANCE, &json!({})).await;
    let baseline = case.events().await;
    let first_args = ["first-poll", "second-poll"].map(poll);
    let first_workers = workers([ACTOR, EDITOR], &first_args);
    let snapshots = race_work_callbacks(&case, CLAIM, first_workers, &[(CLOCK, START)]).await;
    let (winner, loser) = one_owner(&snapshots, first_workers);
    let claim = success(winner.reply);
    assert_claim(claim, &task, &goal, &guidance, winner.actor, 1, EXPIRY);
    let first_events = case.events().await;
    assert_claim_event(&baseline, &first_events, winner.reply);
    assert_eq!(case.get(id(&task), None).await["ref"], claim["task_ref"]);

    let query = status_args(claim);
    for (actor, owned) in [(winner.actor, true), (loser.actor, false)] {
        let status = read_at(&case, actor, STATUS, &query, BEFORE_EXPIRY).await;
        assert_status(&status, claim, "current", owned, "active", BEFORE_EXPIRY);
    }
    let peek_args = json!({"capabilities": []});
    assert_eq!(
        read_at(&case, ACTOR, PEEK, &peek_args, BEFORE_EXPIRY).await,
        Value::Null
    );

    let expired = read_at(&case, winner.actor, STATUS, &query, EXPIRY).await;
    assert_status(&expired, claim, "expired", true, "active", EXPIRY);
    let preview = read_at(&case, ACTOR, PEEK, &peek_args, EXPIRY).await;
    assert_eq!(preview["task_ref"], claim["task_ref"]);
    let first_revision = json!({"ref": claim["task_ref"], "item": claim["task"]});
    let rewrite = edit(&first_revision, "rewrite-expired", json!({"body": EDIT}));
    let rejected = run_at(&case, winner.actor, &[Work], REVISE, &rewrite, EXPIRY).await;
    assert_error(&rejected["value"], "VALIDATION_ERROR");
    assert_eq!(rejected["receipts"], json!([]));
    for original in [&winner, &loser] {
        let replay = run_at(&case, original.actor, &[Work], CLAIM, original.args, EXPIRY).await;
        assert_replay(&replay["value"], original.reply);
    }
    assert_eq!(case.events().await, first_events);

    // Fault the replacement after staging. The old attempt remains expired, and
    // the same request can still join the subsequent race with a fresh contender.
    // The pinned fixture times are in the past for the ordinary Rust host clock.
    let args = ["replacement-one", "replacement-two"].map(poll);
    let successors = workers(["successor-one", "successor-two"], &args);
    let (rollback_actor, rollback_args) = successors[0];
    let rollback = case
        .execute(
            rollback_actor,
            &[Work],
            CLAIM,
            rollback_args,
            Some(ExecutionFault::BeforeCommit {
                request_id: "replacement-one",
            }),
        )
        .await;
    assert_eq!(
        rollback.outcome.unwrap_err().status,
        ExecutionFailureStatus::NotCommitted
    );
    assert!(rollback.receipts.is_empty());
    assert!(rollback.unresolved_request_ids.is_empty());
    assert_error(
        &case
            .cli(rollback_actor, &[Read, Work], RECEIPT, rollback_args)
            .await["value"],
        "NOT_FOUND",
    );
    assert_eq!(case.events().await, first_events);
    let expired_after_rollback = read_at(&case, winner.actor, STATUS, &query, EXPIRY).await;
    assert_status(
        &expired_after_rollback,
        claim,
        "expired",
        true,
        "active",
        EXPIRY,
    );

    let replacements = race_work_callbacks(&case, CLAIM, successors, &[(CLOCK, EXPIRY)]).await;
    let (next, _) = one_owner(&replacements, successors);
    let replacement = success(next.reply);
    assert_claim(
        replacement,
        &first_revision,
        &goal,
        &guidance,
        next.actor,
        2,
        NEXT_EXPIRY,
    );
    assert_ne!(claim["attempt_id"], replacement["attempt_id"]);
    assert_ne!(claim["token"], replacement["token"]);
    let replacement_events = case.events().await;
    assert_claim_event(&first_events, &replacement_events, next.reply);

    for (actor, owned) in [(winner.actor, true), (loser.actor, false)] {
        for checked_at in [EXPIRY, BEFORE_EXPIRY] {
            let status = read_at(&case, actor, STATUS, &query, checked_at).await;
            assert_status(&status, claim, "replaced", owned, "active", checked_at);
            assert_no_token(&status, replacement);
        }
    }
    let latest = read_at(&case, next.actor, STATUS, &status_args(replacement), EXPIRY).await;
    assert_status(&latest, replacement, "current", true, "active", EXPIRY);
    assert_no_token(&latest, claim);
    for original in [&winner, &loser] {
        let replay = run_at(&case, original.actor, &[Work], CLAIM, original.args, EXPIRY).await;
        assert_replay(&replay["value"], original.reply);
        let saved = case
            .cli(original.actor, &[Read, Work], RECEIPT, original.args)
            .await;
        assert_eq!(
            success(&saved["value"]),
            &json!({
                "value": original.reply["value"], "receipt": original.reply["receipt"],
            })
        );
    }
    let foreign_receipt = case
        .cli(loser.actor, &[Read, Work], RECEIPT, winner.args)
        .await;
    assert_error(&foreign_receipt["value"], "NOT_FOUND");
    for revision in [None, Some(1), Some(2), Some(3)] {
        let record = case.get(id(&task), revision).await;
        assert_no_token(&record, claim);
        assert_no_token(&record, replacement);
    }
    assert_no_token(&replacement_events, claim);
    assert_no_token(&replacement_events, replacement);
    assert_eq!(case.events().await, replacement_events);
}

#[cfg(unix)]
#[tokio::test]
async fn test_cv_018_waits_for_every_current_prerequisite_and_never_counts_cancellation() {
    use super::identity_race::race_work_callbacks;

    let case = initialized();
    let goal = make_goal(&case, "release");
    let first = make_task(
        &case,
        &goal,
        "first",
        json!({}),
        json!({"state": "blocked"}),
    );
    let second = make_task(
        &case,
        &goal,
        "second",
        json!({}),
        json!({"state": "blocked"}),
    );
    let cancelled = make_task(&case, &goal, "cancelled", json!({}), json!({}));
    case.transition(Work, &cancelled, "cancelled", "cancel-prerequisite")
        .await;
    let dependent = make_task(
        &case,
        &goal,
        "dependent",
        json!({"dependencies": [id(&first), id(&second)], "priority": 10}),
        json!({}),
    );
    make_task(
        &case,
        &goal,
        "cancelled-dependent",
        json!({"dependencies": [id(&first), id(&cancelled)], "priority": 20}),
        json!({}),
    );

    seed_completed(&case, &first);
    assert_eq!(
        read_at(&case, ACTOR, PEEK, &json!({"capabilities": []}), START).await,
        Value::Null
    );
    let args = ["gated-one", "gated-two"].map(poll);
    let baseline = case.events().await;
    let empty = race_work_callbacks(
        &case,
        CLAIM,
        workers([ACTOR, EDITOR], &args),
        &[(CLOCK, START)],
    )
    .await;
    for (report, args) in empty.iter().zip(&args) {
        assert_poll(report, args, false);
    }
    assert_eq!(case.events().await, baseline);
    assert_eq!(case.get(id(&dependent), None).await, item_value(&dependent));

    seed_completed(&case, &second);
    let preview = read_at(&case, ACTOR, PEEK, &json!({"capabilities": []}), START).await;
    assert_eq!(preview["task_ref"], dependent["ref"]);
    // Replaying a poll must stay empty even after its prerequisites are done.
    for ((actor, args), report) in [ACTOR, EDITOR].into_iter().zip(&args).zip(&empty) {
        let replay = run_at(&case, actor, &[Work], CLAIM, args, START).await;
        assert_replay(&replay["value"], &report["value"]);
    }
    let fresh = ["ready-one", "ready-two"].map(poll);
    let contenders = workers([ACTOR, EDITOR], &fresh);
    let claims = race_work_callbacks(&case, CLAIM, contenders, &[(CLOCK, START)]).await;
    let (winner, _) = one_owner(&claims, contenders);
    assert_eq!(success(winner.reply)["task_ref"], exact(&dependent, 2));
    assert_eq!(
        read_at(&case, ACTOR, PEEK, &json!({"capabilities": []}), START).await,
        Value::Null
    );
}

#[tokio::test]
async fn test_cv_018_peek_and_claim_share_eligibility_priority_and_creation_order() {
    let case = initialized();
    let goal = make_goal(&case, "work");
    let paused = make_goal(&case, "paused");
    let paused = case
        .transition(Work, &paused, "paused", "pause-other")
        .await;
    let held_goal = make_goal(&case, "held");
    let low = make_task(&case, &goal, "low", json!({"priority": 1}), json!({}));
    let tie_first = make_task(&case, &goal, "tie-first", json!({"priority": 8}), json!({}));
    let tie_second = make_task(
        &case,
        &goal,
        "tie-second",
        json!({"priority": 8}),
        json!({}),
    );
    let tie_third = make_task(&case, &goal, "tie-third", json!({"priority": 8}), json!({}));
    let tie_fourth = make_task(
        &case,
        &goal,
        "tie-fourth",
        json!({"priority": 8}),
        json!({}),
    );
    let tie_fifth = make_task(&case, &goal, "tie-fifth", json!({"priority": 8}), json!({}));
    let high = make_task(&case, &goal, "high", json!({"priority": 9}), json!({}));
    let tie_first = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(&tie_first, "label-first", json!({"tags": ["labeled"]})),
        )
        .await;

    let scheduled = make_task(
        &case,
        &goal,
        "scheduled",
        json!({"priority": 90, "not_before": "2024-07-01T12:00:00.001+00:00"}),
        json!({}),
    );
    let restricted = make_task(
        &case,
        &goal,
        "needs-both",
        json!({"priority": 91, "required_capabilities": ["network", "read-issues"]}),
        json!({}),
    );
    make_task(
        &case,
        &held_goal,
        "held-parent",
        json!({"priority": 99}),
        json!({}),
    );
    make_task(
        &case,
        &paused,
        "paused-parent",
        json!({"priority": 99}),
        json!({}),
    );
    make_task(
        &case,
        &goal,
        "blocked",
        json!({"priority": 98}),
        json!({"state": "blocked"}),
    );
    let held_task = make_task(
        &case,
        &goal,
        "held-task",
        json!({"priority": 98}),
        json!({}),
    );
    for record in [&held_goal, &held_task] {
        seed_item_update(&case, record, |item| {
            item["recovery"] = json!({
                "snapshot_id": "fixture-snapshot", "previous_state": item["state"],
                "reason": "external effects require reconciliation",
            });
        });
    }

    let query = json!({"capabilities": ["read-issues"]});
    let baseline = case.events().await;
    for owner in [&paused, &held_goal] {
        let args = json!({"capabilities": [], "goal_id": id(owner), "lease_seconds": 60,
                         "request_id": format!("skip-{}", id(owner))});
        assert_eq!(read_at(&case, ACTOR, PEEK, &args, START).await, Value::Null);
        assert_poll(
            &run_at(&case, ACTOR, &[Work], CLAIM, &args, START).await,
            &args,
            false,
        );
    }
    let rich = json!({"capabilities": ["extra", "read-issues", "network", "network"]});
    let preview = read_at(&case, ACTOR, PEEK, &rich, START).await;
    assert_eq!(preview["task_ref"], restricted["ref"]);
    let preview = read_at(&case, ACTOR, PEEK, &query, "2024-07-01T12:00:00.001Z").await;
    assert_eq!(preview["task_ref"], scheduled["ref"]);
    assert_eq!(case.events().await, baseline);

    for (index, expected) in [
        &high,
        &tie_first,
        &tie_second,
        &tie_third,
        &tie_fourth,
        &tie_fifth,
        &low,
    ]
    .into_iter()
    .enumerate()
    {
        let args = json!({"capabilities": query["capabilities"], "goal_id": id(&goal),
                         "lease_seconds": 60, "request_id": format!("ordered-{index}")});
        let preview = read_at(&case, ACTOR, PEEK, &args, START).await;
        assert_eq!(preview["task_ref"], expected["ref"]);
        assert_eq!(preview["task"], expected["item"]);
        assert_eq!(preview["goal_ref"], goal["ref"]);
        let report = run_at(&case, ACTOR, &[Work], CLAIM, &args, START).await;
        assert_poll(&report, &args, true);
        let claim = success(&report["value"]);
        let revision = expected["ref"]["revision"].as_u64().unwrap() + 1;
        assert_eq!(claim["task_ref"], exact(expected, revision));
        assert_no_token(&preview, claim);
    }
    assert_eq!(
        read_at(&case, ACTOR, PEEK, &query, START).await,
        Value::Null
    );
}

#[tokio::test]
async fn test_cv_018_pins_exact_claim_time_bytes_and_freezes_the_task_definition() {
    let case = initialized();
    let goal = make_goal(&case, "history");
    let goal = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(&goal, "refine-goal", json!({"body": EDIT})),
        )
        .await;
    let dependency = make_task(&case, &goal, "done", json!({}), json!({"state": "blocked"}));
    seed_completed(&case, &dependency);
    let task = make_task(
        &case,
        &goal,
        "task",
        json!({"dependencies": [id(&dependency)]}),
        json!({"summary": "Original summary"}),
    );
    let guidance = write_guidance(&case, BODY, "initial-guidance").await;
    let args = json!({"capabilities": [], "request_id": "default-lease"});
    let report = run_at(&case, ACTOR, &[Work], CLAIM_DEFAULT, &args, START).await;
    assert_poll(&report, &args, true);
    let claim = success(&report["value"]);
    assert_claim(
        claim,
        &task,
        &goal,
        &guidance,
        ACTOR,
        1,
        "2024-07-01T12:10:00Z",
    );

    let record = json!({"ref": claim["task_ref"], "item": claim["task"]});
    let mut changed_fields = task["item"]["fields"].clone();
    changed_fields["dependencies"] = json!([]);
    let before_edits = case.events().await;
    for (index, patch) in [
        json!({"title": "Rewrite title"}),
        json!({"body": EDIT}),
        json!({"summary": null}),
        json!({"fields": changed_fields}),
    ]
    .into_iter()
    .enumerate()
    {
        let reply = case
            .call(
                &[Work],
                REVISE,
                &edit(&record, &format!("blocked-edit-{index}"), patch),
            )
            .await;
        assert_error(&reply, "VALIDATION_ERROR");
    }
    assert_eq!(case.events().await, before_edits);
    assert_eq!(case.get(id(&task), None).await, record);

    let annotation = json!({"tags": ["seen"], "related_to": [id(&goal)]});
    let tagged = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(&record, "annotate-task", annotation.clone()),
        )
        .await;
    assert_eq!(tagged["ref"], exact(&task, 3));
    for key in ["tags", "related_to"] {
        assert_eq!(tagged["item"][key], annotation[key]);
    }
    for key in ["title", "summary", "body", "fields"] {
        assert_eq!(tagged["item"][key], task["item"][key]);
    }
    let revised_goal = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(&goal, "later-goal", json!({"body": "# Later goal\n"})),
        )
        .await;
    case.transition(Work, &revised_goal, "paused", "pause-historical-goal")
        .await;
    let new_guidance = write_guidance(&case, EDIT, "later-guidance").await;
    assert_eq!(new_guidance["body"], EDIT);

    let status = read_at(&case, ACTOR, STATUS, &status_args(claim), START).await;
    assert_status(&status, claim, "current", true, "paused", START);
    let historical_task = read_item_ref(&case, &claim["task_ref"]).await;
    let historical_goal = read_item_ref(&case, &claim["goal_ref"]).await;
    let historical_guidance = case
        .read(
            READ_GUIDANCE,
            &json!({"revision": claim["guidance_revision"]}),
        )
        .await;
    assert_eq!(historical_task, record);
    assert_eq!(historical_goal, goal);
    assert_eq!(historical_guidance, guidance);
    for (value, expected) in [
        (&historical_task["item"]["body"], BODY),
        (&historical_goal["item"]["body"], EDIT),
        (&historical_guidance["body"], BODY),
    ] {
        assert_eq!(value.as_str().unwrap().as_bytes(), expected.as_bytes());
    }
    for record in [&historical_task, &historical_goal, &tagged] {
        assert_no_token(record, claim);
    }
    let mut retry = args.clone();
    retry["lease_seconds"] = json!(600);
    let replay = run_at(&case, ACTOR, &[Work], CLAIM, &retry, EXPIRY).await;
    assert_replay(&replay["value"], &report["value"]);
}

#[tokio::test]
async fn test_cv_018_direct_and_checked_entry_points_validate_grants_and_arguments() {
    let case = initialized();
    let goal = make_goal(&case, "grants");
    let task = make_task(&case, &goal, "task", json!({}), json!({}));
    let different_goal = make_goal(&case, "different-goal");
    let higher = make_task(
        &case,
        &different_goal,
        "other-high-priority",
        json!({"priority": 100}),
        json!({}),
    );
    let peek_args = json!({"capabilities": [], "goal_id": id(&goal)});
    let mut claim_args = poll("direct-owner");
    claim_args["goal_id"] = goal["ref"]["id"].clone();
    claim_args["lease_seconds"] = json!(3600);
    claim_args["actor"] = json!("guest-actor");
    let baseline = case.events().await;
    for (operation, script, grants, args) in [
        ("peek_next_task", PEEK, &[Work, Policy][..], &peek_args),
        ("claim_next_task", CLAIM, &[Read, Policy][..], &claim_args),
    ] {
        // Bound guest args can carry a claimed actor, but are only data.
        let mut named = args.clone();
        named.as_object_mut().unwrap().remove("actor");
        assert_error(
            &direct(&case, ACTOR, grants, operation, &named),
            "CAPABILITY_DENIED",
        );
        assert_error(&case.call(grants, script, args).await, "CAPABILITY_DENIED");
    }

    for lease in [
        json!(-1),
        json!(0),
        json!(59),
        json!(3601),
        json!(i64::MAX),
        json!(true),
    ] {
        let mut invalid = poll("invalid-lease");
        invalid["lease_seconds"] = lease;
        assert_error(
            &direct(&case, ACTOR, &[Work], "claim_next_task", &invalid),
            "VALIDATION_ERROR",
        );
        assert_error(
            &case.call(&[Work], CLAIM, &invalid).await,
            "VALIDATION_ERROR",
        );
    }
    for (operation, args) in [
        ("peek_next_task", json!({"capabilities": [], "now": START})),
        (
            "claim_next_task",
            json!({"capabilities": [], "request_id": "caller-clock", "now": START}),
        ),
        (
            "claim_next_task",
            json!({"capabilities": [], "request_id": ""}),
        ),
        ("peek_next_task", json!({"capabilities": [true]})),
        (
            "peek_next_task",
            json!({"capabilities": [], "goal_id": id(&task)}),
        ),
    ] {
        assert_error(
            &direct(&case, ACTOR, &[Read, Work], operation, &args),
            "VALIDATION_ERROR",
        );
    }
    for invalid_call in [
        "ctx.peek_next_task([])",
        "ctx.claim_next_task(capabilities=[], request_id='never', lease_seconds='600')",
        "ctx.get_claim_status('tsk_invalid', 123)",
        "ctx.claim_next_task(capabilities=[], request_id='never', now='2024-07-01T12:00:00Z')",
    ] {
        let script = format!("{CLAIM_DEFAULT}\n{invalid_call}");
        let report = case
            .execution(ACTOR, &[Read, Work], &script, &claim_args)
            .await;
        assert_eq!(report["status"], "failed", "{report}");
        assert_eq!(report["error"]["code"], "TYPING_ERROR", "{report}");
        assert_eq!(report["receipts"], json!([]));
    }
    assert_eq!(case.events().await, baseline);
    let preview = direct(&case, ACTOR, &[Read], "peek_next_task", &peek_args);
    assert_eq!(preview.get("receipt"), Some(&Value::Null));
    assert_eq!(success(&preview)["task_ref"], task["ref"]);
    assert_eq!(case.call(&[Read], PEEK, &peek_args).await, preview);
    let unscoped = case
        .read("ctx.peek_next_task(capabilities=[])", &json!({}))
        .await;
    assert_eq!(unscoped["task_ref"], higher["ref"]);
    assert_eq!(case.events().await, baseline);

    let guest_args = claim_args.clone();
    claim_args.as_object_mut().unwrap().remove("actor");
    let claim = direct(&case, ACTOR, &[Work], "claim_next_task", &claim_args);
    let value = success(&claim);
    assert_eq!(value["task_ref"], exact(&task, 2));
    assert_eq!(value["owner"], ACTOR);
    let replay = case.call(&[Work], CLAIM, &guest_args).await;
    assert_replay(&replay, &claim);
    let mut changed_lease = claim_args.clone();
    changed_lease["lease_seconds"] = json!(600);
    assert_error(
        &case.call(&[Work], CLAIM, &changed_lease).await,
        "IDEMPOTENCY_CONFLICT",
    );

    let query = status_args(value);
    let status = direct(&case, ACTOR, &[Read], "get_claim_status", &query);
    assert_eq!(status.get("receipt"), Some(&Value::Null));
    assert_eq!(success(&status)["status"], "current");
    assert_eq!(success(&status)["owned_by_caller"], true);
    assert_no_token(success(&status), value);
    assert_error(
        &direct(&case, ACTOR, &[Work, Policy], "get_claim_status", &query),
        "CAPABILITY_DENIED",
    );
    assert_error(
        &case.call(&[Work, Policy], STATUS, &query).await,
        "CAPABILITY_DENIED",
    );
    let wrong_task = make_task(&case, &goal, "different-task", json!({}), json!({}));
    let mismatch = json!({"task_id": id(&wrong_task), "attempt_id": value["attempt_id"]});
    assert_error(&case.call(&[Read], STATUS, &mismatch).await, "NOT_FOUND");
}

#[tokio::test]
async fn test_cv_018_rejects_cross_goal_dependencies_and_cycles_without_effects() {
    let case = initialized();
    let goal = make_goal(&case, "graph");
    let foreign_goal = make_goal(&case, "foreign-graph");
    let other = make_task(&case, &foreign_goal, "other", json!({}), json!({}));
    let first = make_task(&case, &goal, "root", json!({}), json!({}));
    let second = make_task(
        &case,
        &goal,
        "middle",
        json!({"dependencies": [id(&first)]}),
        json!({}),
    );
    let last = make_task(
        &case,
        &goal,
        "leaf",
        json!({"dependencies": [id(&second)]}),
        json!({}),
    );
    let baseline = case.events().await;

    for (target, code) in [
        (id(&other), "VALIDATION_ERROR"),
        ("tsk_future", "NOT_FOUND"),
    ] {
        let args = task_args(
            &goal,
            "invalid-edge",
            json!({"dependencies": [target]}),
            json!({}),
        );
        assert_error(&direct(&case, ACTOR, &[Work], "create_item", &args), code);
        assert_error(&case.call(&[Work], CREATE, &args).await, code);
    }
    for target in [id(&first), id(&last), id(&other)] {
        let mut fields = first["item"]["fields"].clone();
        fields["dependencies"] = json!([target]);
        let args = edit(&first, "invalid-edit-edge", json!({"fields": fields}));
        assert_error(
            &direct(&case, ACTOR, &[Work], "revise_item", &args),
            "VALIDATION_ERROR",
        );
        assert_error(&case.call(&[Work], REVISE, &args).await, "VALIDATION_ERROR");
    }
    assert_eq!(case.get(id(&first), None).await, item_value(&first));
    assert_eq!(case.events().await, baseline);
}

#[tokio::test]
async fn test_cv_048_claim_binds_the_checked_task_revision_and_replays_it() {
    let case = initialized();
    let goal = make_goal(&case, "allocation");
    let other_goal = make_goal(&case, "other-allocation");
    let fallback = make_task(&case, &goal, "first", json!({"priority": 10}), json!({}));
    let selected = make_task(&case, &goal, "selected", json!({}), json!({}));
    let mut args = poll("allocated-task");
    args["task_ref"] = selected["ref"].clone();
    let claim = |args: &Value| direct(&case, ACTOR, &[Work], "claim_next_task", args);

    for reference in [json!({"id": id(&selected)}), goal["ref"].clone(), {
        let mut foreign = selected["ref"].clone();
        foreign["vault_id"] = json!("foreign");
        foreign
    }] {
        let mut invalid = args.clone();
        invalid["task_ref"] = reference;
        assert_error(&claim(&invalid), "VALIDATION_ERROR");
    }
    let mut outside_goal = args.clone();
    outside_goal["request_id"] = json!("other-goal");
    outside_goal["goal_id"] = other_goal["ref"]["id"].clone();
    assert_eq!(success(&claim(&outside_goal)), &Value::Null);

    let first = claim(&args);
    let claimed = success(&first);
    assert_eq!(claimed["task_ref"]["id"], selected["ref"]["id"]);
    assert_eq!(claimed["attempt_number"], 1);
    let after_claim = case.events().await;
    let replay = claim(&args);
    assert_eq!(success(&replay), claimed);
    assert_eq!(replay["receipt"]["replayed"], true);
    let mut changed = args.clone();
    changed["task_ref"] = fallback["ref"].clone();
    assert_error(&claim(&changed), "IDEMPOTENCY_CONFLICT");

    args["request_id"] = json!("stale-task-revision");
    assert_eq!(success(&claim(&args)), &Value::Null);
    args["request_id"] = json!("still-owned");
    args["task_ref"] = claimed["task_ref"].clone();
    assert_eq!(success(&claim(&args)), &Value::Null);
    assert_eq!(case.events().await, after_claim);
    assert_eq!(
        case.get(id(&fallback), None).await["item"]["state"],
        "ready"
    );
}

fn initialized() -> VaultCase {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    case
}

fn make_goal(case: &VaultCase, key: &str) -> Value {
    success(&direct(
        case,
        ACTOR,
        &[Work],
        "create_item",
        &goal_creation(key, key),
    ))
    .clone()
}

fn task_args(goal: &Value, key: &str, field_overrides: Value, mut options: Value) -> Value {
    let mut fields = json!({
        "goal_id": id(goal), "dependencies": [], "basis": [],
        "required_capabilities": [], "priority": 0,
    });
    fields
        .as_object_mut()
        .unwrap()
        .extend(field_overrides.as_object().unwrap().clone());
    options["work_key"] = json!(key);
    creation("task", key, fields, options)
}

fn make_task(case: &VaultCase, goal: &Value, key: &str, fields: Value, options: Value) -> Value {
    success(&direct(
        case,
        ACTOR,
        &[Work],
        "create_item",
        &task_args(goal, key, fields, options),
    ))
    .clone()
}

fn seed_completed(case: &VaultCase, task: &Value) {
    seed_item_update(case, task, |item| {
        item["state"] = json!("done");
        item["fields"]["result_refs"] = json!([]);
    });
}

fn seed_item_update(case: &VaultCase, record: &Value, update: impl FnOnce(&mut Value)) {
    // Completion and restore are separate changes. Create the ordinary records
    // above, then seed only the current state those unavailable operations supply.
    let mut db = Connection::open(case.vault.join("vault.sqlite3")).unwrap();
    let tx = db.transaction().unwrap();
    let mut item = record["item"].clone();
    update(&mut item);
    let revision = record["ref"]["revision"].as_i64().unwrap() + 1;
    item["revision"] = json!(revision);
    tx.execute(
        "INSERT INTO item_history (id, revision, item) VALUES (?1, ?2, ?3)",
        params![id(record), revision, item.to_string()],
    )
    .unwrap();
    tx.execute(
        "UPDATE current_items SET revision = ?1 WHERE id = ?2",
        params![revision, id(record)],
    )
    .unwrap();
    tx.execute(
        "INSERT INTO vault_events (subject_type, kind, id, revision, change)
                VALUES ('item', ?1, ?2, ?3, 'state_change')",
        params![item["kind"].as_str().unwrap(), id(record), revision],
    )
    .unwrap();
    tx.commit().unwrap();
}

async fn write_guidance(case: &VaultCase, body: &str, request_id: &str) -> Value {
    let current = case.read(READ_GUIDANCE, &json!({})).await;
    case.ok(
        EDITOR,
        &[Policy],
        REVISE_GUIDANCE,
        &json!({"expected_revision": current["revision"], "body": body, "request_id": request_id}),
    )
    .await
}

async fn read_item_ref(case: &VaultCase, reference: &Value) -> Value {
    case.get(
        reference["id"].as_str().unwrap(),
        reference["revision"].as_u64(),
    )
    .await
}

fn poll(request_id: &str) -> Value {
    json!({"capabilities": [], "lease_seconds": 60, "request_id": request_id})
}

async fn run_at(
    case: &VaultCase,
    actor: &str,
    grants: &[VaultGrant],
    script: &str,
    args: &Value,
    now: &str,
) -> Value {
    let mut args = args.clone();
    // A conflicting field in guest data cannot override the host clock.
    args["now"] = json!("2099-01-01T00:00:00Z");
    let mut command = case.command(actor, grants, script, &args, &worker());
    command.env(CLOCK, now);
    let report = execution_report(
        timeout(PROCESS_BUDGET, command.output())
            .await
            .unwrap()
            .unwrap(),
    );
    assert_eq!(report["status"], "completed", "{script}\n{report}");
    report
}

async fn read_at(case: &VaultCase, actor: &str, script: &str, args: &Value, now: &str) -> Value {
    let report = run_at(case, actor, &[Read], script, args, now).await;
    assert_eq!(report["receipts"], json!([]));
    assert_eq!(report["value"].get("receipt"), Some(&Value::Null));
    success(&report["value"]).clone()
}

#[cfg(unix)]
struct Poll<'a> {
    actor: &'static str,
    args: &'a Value,
    reply: &'a Value,
}

#[cfg(unix)]
fn workers<'a>(actors: [&'static str; 2], args: &'a [Value; 2]) -> [(&'static str, &'a Value); 2] {
    [0, 1].map(|index| (actors[index], &args[index]))
}

#[cfg(unix)]
fn one_owner<'a>(
    reports: &'a [Value; 2],
    contenders: [(&'static str, &'a Value); 2],
) -> (Poll<'a>, Poll<'a>) {
    let [first, second] = [0, 1].map(|index| Poll {
        actor: contenders[index].0,
        args: contenders[index].1,
        reply: &reports[index]["value"],
    });
    let first_claimed = !success(first.reply).is_null();
    assert_poll(&reports[0], first.args, first_claimed);
    assert_poll(&reports[1], second.args, !first_claimed);
    if first_claimed {
        (first, second)
    } else {
        (second, first)
    }
}

fn assert_poll(report: &Value, args: &Value, acquired: bool) {
    let envelope = &report["value"];
    let claim = success(envelope);
    assert_eq!(claim.is_object(), acquired);
    assert_eq!(claim.is_null(), !acquired);
    let receipt = &envelope["receipt"];
    assert_eq!(receipt["operation"], "claim_next_task");
    assert_eq!(receipt["request_id"], args["request_id"]);
    assert_eq!(receipt["replayed"].as_bool(), Some(false));
    assert_eq!(receipt["changed"].as_bool(), Some(acquired));
    if acquired {
        assert!(receipt["commit_seq"].as_i64().is_some_and(|seq| seq > 0));
    } else {
        assert_eq!(receipt.get("commit_seq"), Some(&Value::Null));
    }
    assert_eq!(report["receipts"], json!([receipt]));
}

fn assert_claim(
    claim: &Value,
    task: &Value,
    goal: &Value,
    guidance: &Value,
    actor: &str,
    attempt_number: i64,
    expires_at: &str,
) {
    let revision = task["ref"]["revision"].as_u64().unwrap() + 1;
    assert_eq!(claim["task_ref"], exact(task, revision));
    assert_eq!(claim["task"]["id"], id(task));
    assert_eq!(claim["task"]["revision"].as_u64(), Some(revision));
    assert_eq!(claim["task"]["state"], "claimed");
    assert_eq!(claim["task"]["fields"], task["item"]["fields"]);
    assert_eq!(claim["goal_ref"], goal["ref"]);
    assert_eq!(
        claim["guidance_revision"].as_u64(),
        guidance["revision"].as_u64()
    );
    assert_eq!(claim["owner"], actor);
    assert_eq!(claim["attempt_number"].as_i64(), Some(attempt_number));
    for key in ["attempt_id", "token"] {
        assert!(
            claim[key].as_str().is_some_and(|text| !text.is_empty()),
            "missing {key}"
        );
    }
    assert_ne!(claim["attempt_id"], claim["token"]);
    assert_instant(&claim["expires_at"], expires_at);
    assert_no_token(&claim["task"], claim);
}

#[cfg(unix)]
fn assert_claim_event(previous: &Value, next: &Value, envelope: &Value) {
    let previous = previous.as_array().unwrap();
    let next = next.as_array().unwrap();
    assert!(next.starts_with(previous));
    let [event] = &next[previous.len()..] else {
        panic!("expected one semantic event for each new owner: {next:?}");
    };
    assert_eq!(event["subject_type"], "item");
    assert_eq!(event["kind"], "task");
    assert_eq!(event["seq"], envelope["receipt"]["commit_seq"]);
    assert_eq!(event["id"], envelope["value"]["task_ref"]["id"]);
    assert_eq!(event["revision"], envelope["value"]["task_ref"]["revision"]);
}

fn status_args(claim: &Value) -> Value {
    json!({"task_id": claim["task_ref"]["id"], "attempt_id": claim["attempt_id"]})
}

fn assert_status(
    status: &Value,
    claim: &Value,
    state: &str,
    owned: bool,
    goal_state: &str,
    checked_at: &str,
) {
    assert_eq!(status["status"], state);
    assert_eq!(status["owned_by_caller"].as_bool(), Some(owned));
    assert_eq!(status["goal_state"], goal_state);
    assert_instant(&status["checked_at"], checked_at);
    assert_instant(&status["expires_at"], claim["expires_at"].as_str().unwrap());
    assert_no_token(status, claim);
}

fn assert_instant(actual: &Value, expected: &str) {
    // Permit equivalent UTC suffixes and fractional precision.
    fn utc_parts(timestamp: &str) -> (&str, &str) {
        let utc = timestamp
            .strip_suffix(['Z', 'z'])
            .or_else(|| timestamp.strip_suffix("+00:00"))
            .expect("RFC 3339 UTC timestamp");
        let (seconds, fraction) = utc.split_once('.').unwrap_or((utc, ""));
        (seconds, fraction.trim_end_matches('0'))
    }
    let actual = actual.as_str().expect("absolute UTC timestamp");
    let (seconds, fraction) = utc_parts(actual);
    let (expected_seconds, expected_fraction) = utc_parts(expected);
    assert!(
        seconds.eq_ignore_ascii_case(expected_seconds) && fraction == expected_fraction,
        "expected instant {expected}, got {actual}"
    );
}

fn assert_no_token(value: &Value, claim: &Value) {
    fn contains_secret(value: &Value, token: &str) -> bool {
        match value {
            Value::String(text) => text == token,
            Value::Array(entries) => entries.iter().any(|entry| contains_secret(entry, token)),
            Value::Object(entries) => entries.iter().any(|(key, entry)| {
                matches!(key.as_str(), "token" | "claim_token")
                    || key == token
                    || contains_secret(entry, token)
            }),
            _ => false,
        }
    }
    let token = claim["token"].as_str().expect("claim token");
    assert!(
        !contains_secret(value, token),
        "public response exposes claim token data"
    );
}
