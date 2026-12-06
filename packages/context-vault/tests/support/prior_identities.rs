use rusqlite::Connection;

use super::{capture_identity::association_events, work_identity::goal_creation, *};

const LEGACY_VAULT_ID: &str = "58316bbbad430f119335d189b66864f5";
const FIRST_OBSERVATION: &str = "obs_5f3fa6821fa64fd8c80287b243d2372c";
const SECOND_OBSERVATION: &str = "obs_458259cbf249142f7e9df42b1aad63f9";
const FIRST_GOAL: &str = "gol_1aa9161a6cfc16bd17d8c409096b97f1";
const SECOND_GOAL: &str = "gol_9091cd48aa0d882fa7a637789249a1b9";
const LEGACY_TASK: &str = "tsk_a2b3af60e6f893d1e8c2264fc2a69724";

#[tokio::test]
async fn test_cv_012_converges_prior_m1_captures_and_recovers_both_original_refs() {
    let case = prior_vault();
    let mut originals = Vec::new();
    for actor in [ACTOR, EDITOR] {
        let args = creation(
            "observation",
            "legacy-observation",
            json!({"origin": origin()}),
            json!({"title": format!("Capture by {actor}")}),
        );
        let receipt = legacy_receipt(&case, actor, "legacy-observation").await;
        let original = success(&receipt);
        assert_eq!(original["created"], true);
        assert_eq!(original["item"]["body"], BODY);
        assert_eq!(original["item"]["created_by"], actor);
        assert_eq!(original["ref"]["revision"].as_u64(), Some(1));
        assert_eq!(case.get(id(original), Some(1)).await, item_value(original));
        assert_replay(
            &case.cli(actor, &[Work], CREATE, &args).await["value"],
            &receipt,
        );
        originals.push(receipt);
    }
    let (first, second) = (&originals[0], &originals[1]);

    let source = case
        .create(Policy, "source", source_fields(), json!({}))
        .await;
    let before = case.events().await;
    let acquire = creation(
        "observation",
        "post-upgrade-capture",
        json!({"origin": origin(), "source_ref": source["ref"]}),
        json!({}),
    );
    let matched = case.call(&[Work], CREATE, &acquire).await;
    let canonical = success(&matched);
    let original = [first, second]
        .into_iter()
        .map(success)
        .find(|value| value["ref"] == canonical["ref"])
        .expect("reuse an existing capture from the prior schema");
    assert_match(&matched, original, "observation_identity");

    let events = case.events().await;
    assert_eq!(
        events.as_array().unwrap().len(),
        before.as_array().unwrap().len() + 1
    );
    let event = association_events(&events)
        .into_iter()
        .find(|event| event["source_id"] == id(&source))
        .expect("discover the association added to the prior capture");
    assert_eq!(event["source_ref"], source["ref"]);
    assert_eq!(event["observation_ref"], original["ref"]);
    assert_ids(
        &case
            .list(json!({"kind": "observation", "source_id": id(&source)}))
            .await,
        &[id(original)],
    );

    let repeated = case.cli(EDITOR, &[Work], CREATE, &acquire).await;
    assert_match(&repeated["value"], original, "observation_identity");
    assert_eq!(case.events().await, events);
    let mut conflict = acquire.clone();
    conflict["request_id"] = json!("post-upgrade-capture-conflict");
    conflict["body"] = json!(EDIT);
    assert_conflict(
        &case.call(&[Work], CREATE, &conflict).await,
        "CAPTURE_CONFLICT",
        &original["ref"],
    );
    for (actor, receipt) in [(ACTOR, first), (EDITOR, second)] {
        assert_eq!(
            legacy_receipt(&case, actor, "legacy-observation").await,
            *receipt
        );
        let original = success(receipt);
        assert_eq!(case.get(id(original), Some(1)).await, item_value(original));
    }
}

#[tokio::test]
async fn test_cv_013_converges_prior_edited_work_and_recovers_historical_refs_and_receipts() {
    let case = prior_vault();
    let goal_args = goal_creation("legacy-goal", "legacy-goal");
    let first = assert_legacy_work(&case, ACTOR, &goal_args, "legacy-edit-goal").await;
    let duplicate = assert_legacy_work(&case, EDITOR, &goal_args, "legacy-edit-goal").await;
    assert_ne!(first["ref"], duplicate["ref"]);

    let task_args = creation(
        "task",
        "legacy-task",
        task_fields(id(&first), json!([]), json!([])),
        json!({"work_key": "legacy-task"}),
    );
    let task = assert_legacy_work(&case, ACTOR, &task_args, "legacy-edit-task").await;
    let events = case.events().await;
    for (original_args, prior) in [
        (&goal_args, &[&first, &duplicate][..]),
        (&task_args, &[&task][..]),
    ] {
        let mut reuse = original_args.clone();
        reuse["request_id"] = json!(format!(
            "post-upgrade-reuse-{}",
            original_args["kind"].as_str().unwrap()
        ));
        let reused = case.cli("new-planner", &[Work], CREATE, &reuse).await;
        let returned = success(&reused["value"]);
        let current = prior
            .iter()
            .copied()
            .find(|value| value["ref"] == returned["ref"])
            .expect("reuse the current revision of work created through the previous schema");
        assert_match(&reused["value"], current, "work_key");
        assert_eq!(current["item"]["body"], EDIT);

        let lookup = json!({
            "kind": original_args["kind"], "work_key": original_args["work_key"],
            "goal_id": original_args["fields"]["goal_id"],
        });
        assert_eq!(item_value(&case.read(LOOKUP, &lookup).await), *current);
        let mut changed = reuse;
        changed["request_id"] = json!("post-upgrade-work-conflict");
        changed["body"] = json!(EDIT);
        assert_conflict(
            &case.call(&[Work], CREATE, &changed).await,
            "WORK_KEY_CONFLICT",
            &current["ref"],
        );
    }
    assert_eq!(case.events().await, events);
    assert_eq!(
        assert_legacy_work(&case, ACTOR, &goal_args, "legacy-edit-goal").await,
        first
    );
    assert_eq!(
        assert_legacy_work(&case, EDITOR, &goal_args, "legacy-edit-goal").await,
        duplicate
    );
    assert_eq!(
        assert_legacy_work(&case, ACTOR, &task_args, "legacy-edit-task").await,
        task
    );
}

fn prior_vault() -> VaultCase {
    let case = VaultCase::new();
    // Restore a frozen database from the previous cv because the current cv initializes the latest schema.
    fs::create_dir(&case.vault).unwrap();
    let db = Connection::open(case.vault.join("vault.sqlite3")).unwrap();
    db.execute_batch(include_str!("identity_schema_four.sql"))
        .unwrap();
    case
}

async fn assert_legacy_work(case: &VaultCase, actor: &str, args: &Value, edit_id: &str) -> Value {
    let created = legacy_receipt(case, actor, args["request_id"].as_str().unwrap()).await;
    let initial = success(&created);
    assert_eq!(initial["item"]["created_by"], actor);
    assert_eq!(initial["item"]["body"], BODY);
    assert_eq!(initial["item"]["work_key"], args["work_key"]);
    assert_eq!(initial["item"]["fields"], args["fields"]);
    assert_eq!(initial["ref"]["revision"].as_u64(), Some(1));
    assert_eq!(case.get(id(initial), Some(1)).await, item_value(initial));
    assert_replay(
        &case.cli(actor, &[Work], CREATE, args).await["value"],
        &created,
    );

    let edited = legacy_receipt(case, actor, edit_id).await;
    let current = success(&edited);
    assert_eq!(current["ref"], exact(initial, 2));
    assert_eq!(current["item"]["body"], EDIT);
    assert_eq!(current["item"]["created_by"], actor);
    assert_eq!(case.get(id(initial), Some(2)).await, *current);
    assert_eq!(case.get(id(initial), None).await, *current);
    let edit = edit(initial, edit_id, json!({"body": EDIT}));
    assert_replay(
        &case.cli(actor, &[Work], REVISE, &edit).await["value"],
        &edited,
    );
    current.clone()
}

async fn legacy_receipt(case: &VaultCase, actor: &str, request: &str) -> Value {
    let report = case
        .cli(
            actor,
            &[Read, Work],
            RECEIPT,
            &json!({"request_id": request}),
        )
        .await;
    let stored = success(&report["value"]);
    let (id, revision, sequence) = match (actor, request) {
        (ACTOR, "legacy-observation") => (FIRST_OBSERVATION, 1, 1),
        (ACTOR, "legacy-goal") => (FIRST_GOAL, 1, 2),
        (ACTOR, "legacy-task") => (LEGACY_TASK, 1, 3),
        (ACTOR, "legacy-edit-task") => (LEGACY_TASK, 2, 4),
        (ACTOR, "legacy-edit-goal") => (FIRST_GOAL, 2, 5),
        (EDITOR, "legacy-observation") => (SECOND_OBSERVATION, 1, 6),
        (EDITOR, "legacy-goal") => (SECOND_GOAL, 1, 7),
        (EDITOR, "legacy-edit-goal") => (SECOND_GOAL, 2, 8),
        _ => panic!("no frozen receipt for {actor}/{request}"),
    };
    assert_eq!(
        stored["value"]["ref"],
        json!({"vault_id": LEGACY_VAULT_ID, "id": id, "revision": revision})
    );
    assert_eq!(stored["receipt"]["request_id"], request);
    assert_eq!(stored["receipt"]["replayed"], false);
    assert_eq!(stored["receipt"]["changed"], true);
    assert_eq!(stored["receipt"]["commit_seq"].as_u64(), Some(sequence));
    json!({"ok": true, "value": stored["value"], "receipt": stored["receipt"]})
}
