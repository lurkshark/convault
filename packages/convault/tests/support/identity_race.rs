use std::{
    os::unix::fs::{PermissionsExt, symlink},
    process::Stdio,
};

use tokio::time::sleep;

use super::{capture_identity::association_events, work_identity::goal_creation, *};

#[tokio::test]
async fn test_cv_012_synchronized_captures_commit_one_item_and_association() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let source = case
        .create(Policy, "source", source_fields(), json!({}))
        .await;
    let args = |request| {
        creation(
            "observation",
            request,
            json!({"origin": origin(), "source_ref": source["ref"]}),
            json!({}),
        )
    };
    let first = args("cv012-race-first");
    let mut second = args("cv012-race-second");
    second["fields"]["origin"]["selector"] = json!("whole");
    let (one, two) = race(&case, &first, &second).await;
    let capture = assert_convergence(&one, &two, "observation_identity");
    let items = case
        .list(json!({"kind": "observation", "source_id": id(&source)}))
        .await;
    assert_ids(&items, &[id(capture)]);
    let events = case.events().await;
    let matches = association_events(&events);
    assert_eq!(matches.len(), 1, "{events}");
    assert_eq!(matches[0]["source_id"], id(&source));
    assert_eq!(matches[0]["source_ref"], source["ref"]);
    assert_eq!(matches[0]["observation_ref"], capture["ref"]);
    assert_receipts(&case, &first, &second, &one, &two).await;
}

#[tokio::test]
async fn test_cv_013_synchronized_planners_converge_on_one_goal() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let mut first = goal_creation("cv013-goal-first", "process-alert");
    first["tags"] = json!(["review", "triage"]);
    let mut second = goal_creation("cv013-goal-second", "process-alert");
    second["tags"] = json!(["triage", "review", "review"]);
    second["state"] = json!("active");
    let (one, two) = race(&case, &first, &second).await;
    let goal = assert_convergence(&one, &two, "work_key");
    assert_ids(
        &case
            .list(json!({"kind": "goal", "work_key": "process-alert"}))
            .await,
        &[id(goal)],
    );
    assert_receipts(&case, &first, &second, &one, &two).await;
}

#[tokio::test]
async fn test_cv_013_synchronized_planners_converge_on_one_task_per_owner() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let goal = case
        .ok(ACTOR, &[Work], CREATE, &goal_creation("owner", "parent"))
        .await;
    let args = |request| {
        creation(
            "task",
            request,
            task_fields(id(&goal), json!([]), json!([])),
            json!({"work_key": "review"}),
        )
    };
    let mut first = args("cv013-task-first");
    first["fields"]
        .as_object_mut()
        .unwrap()
        .remove("not_before");
    first["fields"]["required_capabilities"] = json!(["read-issues", "read-alerts"]);
    let mut second = args("cv013-task-second");
    second["state"] = json!("ready");
    second["fields"]["not_before"] = Value::Null;
    second["fields"]["required_capabilities"] =
        json!(["read-alerts", "read-issues", "read-issues"]);
    let (one, two) = race(&case, &first, &second).await;
    let task = assert_convergence(&one, &two, "work_key");
    let items = case
        .list(json!({"kind": "task", "goal_id": id(&goal), "work_key": "review"}))
        .await;
    assert_ids(&items, &[id(task)]);
    assert_receipts(&case, &first, &second, &one, &two).await;
}

#[tokio::test]
async fn test_cv_013_synchronized_different_goal_intents_report_the_winning_ref() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let first = goal_creation("cv013-different-first", "process-alert");
    let mut second = goal_creation("cv013-different-second", "process-alert");
    second["body"] = json!(EDIT);
    let (one, two) = race(&case, &first, &second).await;
    let (won, lost, winning_args, losing_actor, losing_args) = if one["ok"] == true {
        (&one, &two, &first, EDITOR, &second)
    } else {
        (&two, &one, &second, ACTOR, &first)
    };
    let goal = success(won);
    assert_eq!(goal["created"], true);
    assert_eq!(goal["item"]["body"], winning_args["body"]);
    assert_conflict(lost, "WORK_KEY_CONFLICT", &goal["ref"]);
    let receipt = case
        .cli(losing_actor, &[Read, Work], RECEIPT, losing_args)
        .await;
    assert_error(&receipt["value"], "NOT_FOUND");
    assert_ids(
        &case
            .list(json!({"kind": "goal", "work_key": "process-alert"}))
            .await,
        &[id(goal)],
    );
}

fn assert_convergence<'a>(one: &'a Value, two: &'a Value, matched_by: &str) -> &'a Value {
    let (created, reused) = if success(one)["created"] == true {
        (one, two)
    } else {
        (two, one)
    };
    let original = success(created);
    assert_eq!(original["created"], true, "{created}");
    assert_eq!(original["matched_by"], "new");
    assert_eq!(original["ref"]["revision"].as_u64(), Some(1));
    assert_eq!(created["receipt"]["replayed"], false);
    assert_eq!(created["receipt"]["changed"], true);
    assert_match(reused, original, matched_by);
    assert_eq!(reused["receipt"]["changed"], false);
    original
}

async fn assert_receipts(
    case: &VaultCase,
    first: &Value,
    second: &Value,
    one: &Value,
    two: &Value,
) {
    for (actor, args, envelope) in [(ACTOR, first, one), (EDITOR, second, two)] {
        let stored = case.cli(actor, &[Read, Work], RECEIPT, args).await;
        assert_eq!(
            success(&stored["value"]),
            &json!({"value": envelope["value"], "receipt": envelope["receipt"]})
        );
        let replay = case.cli(actor, &[Work], CREATE, args).await;
        assert_replay(&replay["value"], envelope);
    }
}

async fn race(case: &VaultCase, first: &Value, second: &Value) -> (Value, Value) {
    let [first, second] =
        race_work_callbacks(case, CREATE, [(ACTOR, first), (EDITOR, second)], &[]).await;
    (first["value"].clone(), second["value"].clone())
}

pub(super) async fn race_work_callbacks(
    case: &VaultCase,
    script: &str,
    [(first_actor, first), (second_actor, second)]: [(&str, &Value); 2],
    environment: &[(&str, &str)],
) -> [Value; 2] {
    let race = case.next_file.fetch_add(1, Ordering::Relaxed);
    let release = format!("race-release-{race}");
    let first_worker = gated_worker(case, &format!("first-{race}"), first, &release);
    let second_worker = gated_worker(case, &format!("second-{race}"), second, &release);
    let contender = |actor, args, worker| {
        case.command(actor, &[Work], script, args, worker)
            .envs(environment.iter().copied())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start independent cv process")
    };
    let first_child = contender(first_actor, first, &first_worker);
    let second_child = contender(second_actor, second, &second_worker);
    assert_ne!(first_child.id().unwrap(), second_child.id().unwrap());
    let one = first_child.wait_with_output();
    let two = second_child.wait_with_output();
    tokio::pin!(one, two);
    let ready = async {
        tokio::join!(
            wait_at_callback(&first_worker),
            wait_at_callback(&second_worker)
        );
    };
    tokio::select! {
        () = ready => {}
        output = &mut one => panic!("first cv exited before both callbacks were ready: {:?}", execution_report(output.unwrap())),
        output = &mut two => panic!("second cv exited before both callbacks were ready: {:?}", execution_report(output.unwrap())),
        () = sleep(Duration::from_secs(4)) => panic!("both work callbacks did not arrive"),
    }

    // Each worker has already emitted its callback. A shared gate releases both.
    fs::write(case.root.join(release), "").unwrap();
    let (one, two) = timeout(PROCESS_BUDGET, async { tokio::join!(one, two) })
        .await
        .expect("bounded synchronized work callbacks");
    let completed = |output| {
        let report = execution_report(output);
        assert_eq!(report["status"], "completed", "{report}");
        report
    };
    [completed(one.unwrap()), completed(two.unwrap())]
}

async fn wait_at_callback(worker: &Path) {
    let signal = worker.with_extension("output");
    while !signal.try_exists().unwrap() {
        sleep(Duration::from_millis(5)).await;
    }
}

fn gated_worker(case: &VaultCase, name: &str, args: &Value, release: &str) -> PathBuf {
    let request = args["request_id"].as_str().unwrap();
    assert!(
        request
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    );
    let wrapper = case.root.join(name);
    symlink(worker(), wrapper.with_extension("real")).unwrap();
    fs::write(
        wrapper.with_extension("py"),
        include_str!("gate_first_worker_reply.py"),
    )
    .unwrap();
    assert!(
        process::Command::new("mkfifo")
            .arg(wrapper.with_extension("pipe"))
            .status()
            .unwrap()
            .success()
    );
    let script = format!(
        r#"#!/bin/sh
if [ "$1" = --version ]; then
    exec "$0.real" "$@"
fi
python3 "$0.py" "$0" "{request}" "${{0%/*}}/{release}" < "$0.pipe" &
exec "$0.real" "$@" > "$0.pipe"
"#,
    );
    fs::write(&wrapper, script).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    wrapper
}
