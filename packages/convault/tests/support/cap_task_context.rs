use super::*;

const CEILING: u64 = 262_144;
const ABOVE_CEILING: u64 = 512 * 1024;
const DEFAULT_CONTEXT: &str = "ctx.get_context(args['item_id'])";
const ESCAPED_TEXT: &str = "é\"\\\r\n";
const BUDGETS: [(u64, u64); 5] = [
    (DEFAULT_BUDGET, 2),
    (CEILING - 1, 1),
    (CEILING, 1),
    (CEILING + 1, 1),
    (ABOVE_CEILING, 1),
];

#[test]
fn test_cv_024_direct_context_caps_optional_records_and_counts_metadata() {
    let case = initialized();
    let fixture = linked_context(&case);
    let read = |args: &Value| direct(&case, ACTOR, &[Read], "get_context", args);

    let default = read(&json!({"item_id": id(&fixture.task)}));
    let default_pack = success(&default);
    fixture.assert_pack(default_pack, DEFAULT_BUDGET, 2, &fixture.task);

    // With both links omitted, the complete remaining value fits exactly.
    let bytes = serde_json::to_vec(default_pack).unwrap().len() as u64;
    assert_eq!(read(&context_args(&fixture.task, bytes)), default);
    assert_error(
        &read(&context_args(&fixture.task, bytes - 1)),
        "BUDGET_EXCEEDED",
    );

    for (requested, omitted) in BUDGETS {
        let reply = read(&context_args(&fixture.task, requested));
        assert_eq!(reply.get("receipt"), Some(&Value::Null));
        fixture.assert_pack(success(&reply), requested, omitted, &fixture.task);
        if requested == DEFAULT_BUDGET {
            assert_eq!(reply, default);
        }
    }
}

#[tokio::test]
async fn test_cv_024_checked_context_caps_optional_records() {
    let case = initialized();
    let fixture = linked_context(&case);
    let implicit = case
        .read(DEFAULT_CONTEXT, &json!({"item_id": id(&fixture.task)}))
        .await;
    fixture.assert_pack(&implicit, DEFAULT_BUDGET, 2, &fixture.task);

    for (requested, omitted) in BUDGETS {
        let args = context_args(&fixture.task, requested);
        let pack = case.read(CONTEXT, &args).await;
        fixture.assert_pack(&pack, requested, omitted, &fixture.task);
        if requested == DEFAULT_BUDGET {
            assert_eq!(pack, implicit);
        }
    }
}

#[tokio::test]
async fn test_cv_024_worker_next_caps_optional_records_on_claim_replay() {
    let case = initialized();
    let fixture = linked_context(&case);
    let mut args = next_args("linked-context-poll");
    let first = worker_next(&case, OLD, "read,work", &args, START).await;
    let claim = executable(&first);
    assert_eq!(claim["task_ref"], exact(&fixture.task, 2));
    let claimed_task = json!({"ref": claim["task_ref"], "item": claim["task"]});
    let implicit = success(&first["value"]["context"]);
    fixture.assert_pack(implicit, DEFAULT_BUDGET, 2, &claimed_task);

    for (requested, omitted) in BUDGETS {
        args["max_bytes"] = json!(requested);
        let replay = worker_next(&case, OLD, "read,work", &args, START).await;
        let result = &replay["value"];
        assert_eq!(
            result["executable"].as_bool(),
            Some(true),
            "{requested} bytes"
        );
        assert_replay(&result["claim"], &first["value"]["claim"]);
        assert_eq!(replay["receipts"], json!([result["claim"]["receipt"]]));
        let pack = success(&result["context"]);
        fixture.assert_pack(pack, requested, omitted, &claimed_task);
        if requested == DEFAULT_BUDGET {
            assert_eq!(pack, implicit);
        }
    }
}

#[tokio::test]
async fn test_cv_024_oversized_mandatory_context_keeps_a_recoverable_claim() {
    let case = initialized();
    let goal = make_goal(&case, "mandatory-goal");
    let goal = revise(
        &case,
        &goal,
        "expand-goal",
        json!({"body": "g".repeat(216 * 1024)}),
    );
    let task = make_task(
        &case,
        &goal,
        "mandatory-task",
        json!({}),
        json!({"body": "t".repeat(28 * 1024)}),
    );
    let guidance = write_guidance(&case, &ESCAPED_TEXT.repeat(3_000), "full-guidance").await;
    let body_sizes = [
        &goal["item"]["body"],
        &task["item"]["body"],
        &guidance["body"],
    ]
    .map(|body| serde_json::to_vec(body).unwrap().len() as u64);
    let body_bytes: u64 = body_sizes.iter().sum();
    assert!(body_bytes > CEILING);
    // Leaving out any mandatory body would put the combined bodies under the ceiling.
    assert!(
        body_sizes
            .into_iter()
            .all(|bytes| body_bytes - bytes < CEILING)
    );

    let mut args = next_args("mandatory-context-poll");
    args["max_bytes"] = json!(ABOVE_CEILING);
    let report = worker_next(&case, OLD, "read,work", &args, START).await;
    let result = &report["value"];
    assert_eq!(
        result["executable"].as_bool(),
        Some(false),
        "worker.next accepted {body_bytes} mandatory body bytes for a {ABOVE_CEILING}-byte request"
    );
    assert_recovery(result);
    assert_error(&result["context"], "BUDGET_EXCEEDED");
    let claim = success(&result["claim"]);
    assert_eq!(claim["task_ref"], exact(&task, 2));
    assert_status(
        success(&result["status"]),
        claim,
        "current",
        true,
        "active",
        START,
    );
    assert_eq!(report["receipts"], json!([result["claim"]["receipt"]]));
    assert_eq!(report["unresolved_request_ids"], json!([]));
    let stored = case.cli(OLD, &[Read, Work], RECEIPT, &args).await;
    assert_eq!(
        success(&stored["value"]),
        &json!({"value": claim, "receipt": result["claim"]["receipt"]})
    );

    for (requested, _) in BUDGETS {
        let args = context_args(&task, requested);
        assert_error(
            &direct(&case, OLD, &[Read], "get_context", &args),
            "BUDGET_EXCEEDED",
        );
        assert_error(&case.call(&[Read], CONTEXT, &args).await, "BUDGET_EXCEEDED");
    }

    // Shrinking the current Goal lets the same oversized request recover the claim.
    let goal = revise(&case, &goal, "shorten-goal", json!({"body": EDIT}));
    let recovered = worker_next(&case, OLD, "read,work", &args, START).await;
    assert_eq!(executable(&recovered), claim);
    assert_replay(&recovered["value"]["claim"], &result["claim"]);
    let pack = success(&recovered["value"]["context"]);
    assert_eq!(pack["subject_ref"], claim["task_ref"]);
    assert_eq!(context_item(pack, &goal["ref"]), &goal["item"]);
    assert_eq!(context_item(pack, &claim["task_ref"]), &claim["task"]);
    assert_eq!(pack["guidance"], guidance);
    assert_eq!(pack["omissions"], json!([]));
    let args = context_args(&task, ABOVE_CEILING);
    let direct = direct(&case, OLD, &[Read], "get_context", &args);
    assert_eq!(success(&direct), pack);
    assert_eq!(case.read(CONTEXT, &args).await, *pack);
}

struct LinkedContext {
    goal: Value,
    task: Value,
    guidance: Value,
    observations: [Value; 2],
}

fn linked_context(case: &VaultCase) -> LinkedContext {
    let goal = make_goal(case, "optional-goal");
    let observations = ["first", "second"].map(|request| {
        let args = creation(
            "observation",
            request,
            json!({}),
            json!({"body": ESCAPED_TEXT.repeat(13_200)}),
        );
        success(&direct(case, ACTOR, &[Work], "create_item", &args)).clone()
    });
    let task = make_task(
        case,
        &goal,
        "optional-task",
        json!({"basis": [&observations[0]["ref"], &observations[1]["ref"]]}),
        json!({}),
    );
    let guidance = direct(
        case,
        EDITOR,
        &[Policy],
        "revise_guidance",
        &json!({"expected_revision": 1, "body": BODY, "request_id": "optional-guidance"}),
    );
    LinkedContext {
        goal,
        task,
        guidance: success(&guidance).clone(),
        observations,
    }
}

impl LinkedContext {
    fn assert_pack(&self, pack: &Value, requested: u64, omitted: u64, task: &Value) {
        assert_pack(pack, requested.min(CEILING));
        assert_eq!(pack["subject_ref"], task["ref"]);
        assert_eq!(pack["guidance"], self.guidance);
        assert_eq!(context_item(pack, &task["ref"]), &task["item"]);
        assert_eq!(context_item(pack, &self.goal["ref"]), &self.goal["item"]);
        assert_eq!(
            pack["omissions"],
            json!([{"section": "items", "count": omitted}])
        );
        let refs = pack["included_refs"].as_array().unwrap();
        let included: Vec<_> = self
            .observations
            .iter()
            .filter(|observation| refs.contains(&observation["ref"]))
            .collect();
        assert_eq!(
            included.len() as u64 + omitted,
            self.observations.len() as u64
        );
        assert_eq!(refs.len(), 2 + included.len());
        for observation in included {
            assert!(context_item(pack, &observation["ref"]) == &observation["item"]);
        }
    }
}
