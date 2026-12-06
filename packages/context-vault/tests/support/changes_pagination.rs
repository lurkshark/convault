use std::fmt::Write;

use rusqlite::Connection;

use super::*;

const SUBSCRIPTION: &str = "intake/café";
const START: &str = r#"
ctx.changes(args['subscription'], filters=args['filters'], after_seq=args['after_seq'],
            limit=args['limit'])
"#;
const RESUME: &str = r#"
ctx.changes(args['subscription'], filters=args['filters'], cursor=args['cursor'],
            limit=args['limit'])
"#;
const AMBIGUOUS: &str = r#"
ctx.changes(args['subscription'], filters=args['filters'], cursor=args['cursor'],
            after_seq=args['after_seq'], limit=args['limit'])
"#;

#[test]
fn test_cv_017_reports_empty_and_complete_pages() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let empty = direct_changes(&case, &start(0, 1));
    assert_page(&empty, &[], 0, 0, true);

    let sequence = commit_seq(&create_observation(&case, "first"));
    let from_empty = direct_changes(&case, &resume(checkpoint(&empty), 1));
    assert_page(&from_empty, &[sequence], sequence, sequence, true);

    let at_end = direct_changes(&case, &start(sequence, 1));
    assert_page(&at_end, &[], sequence, sequence, true);
}

#[test]
fn test_cv_017_direct_continuation_holds_its_window_and_checkpoint_repolls() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let [skip, first, second, third] = ["skip", "first", "second", "third"]
        .map(|request| commit_seq(&create_observation(&case, request)));
    let initial = direct_changes(&case, &start(skip, 1));

    let later = commit_seq(&create_observation(&case, "later"));
    let continued = direct_changes(&case, &resume(token(&initial, "next_cursor"), 3));
    assert_page(&continued, &[second, third], third, third, true);
    assert_page(&initial, &[first], third, first, false);

    // Even an unfinished page's checkpoint can start a new poll at its scan position.
    let polled = direct_changes(&case, &resume(checkpoint(&initial), 3));
    assert_page(&polled, &[second, third, later], later, later, true);
}

#[tokio::test]
async fn test_cv_017_fresh_cli_processes_traverse_each_event_once_across_writes() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let source = direct(
        &case,
        ACTOR,
        &[Policy],
        "create_item",
        &creation("source", "source", source_fields(), json!({})),
    );
    let capture = direct(
        &case,
        ACTOR,
        &[Work],
        "create_item",
        &creation(
            "observation",
            "capture",
            json!({"source_ref": success(&source)["ref"]}),
            json!({}),
        ),
    );
    let baseline = case.events().await;
    let [source_event, observation_event, association] = baseline.as_array().unwrap().as_slice()
    else {
        panic!("expected a Source, Observation and association event: {baseline}");
    };
    let first = commit_seq(&source);
    let second = observation_event["seq"].as_u64().unwrap();
    let third = commit_seq(&capture);
    assert_eq!(source_event["seq"], first);
    assert_eq!(observation_event["id"], id(success(&capture)));
    assert_eq!(association["seq"], third);
    assert_eq!(association["subject_type"], "source_observation");
    let page_one = case.read(START, &start(0, 1)).await;

    let fourth = cli_create_observation(&case, "fourth").await;
    let page_two = case
        .read(RESUME, &resume(token(&page_one, "next_cursor"), 1))
        .await;
    assert_page(&page_one, &[first], third, first, false);
    assert_page(&page_two, &[second], third, second, false);

    let guidance = case.read(READ_GUIDANCE, &json!({})).await;
    let fifth = commit_seq(
        &case
            .call(
                &[Policy],
                REVISE_GUIDANCE,
                &json!({"expected_revision": guidance["revision"], "body": EDIT,
                        "request_id": "fifth"}),
            )
            .await,
    );
    let page_three = case
        .read(RESUME, &resume(token(&page_two, "next_cursor"), 2))
        .await;
    assert_page(&page_three, &[third], third, third, true);
    assert_eq!(page_three["items"][0], *association);

    let page_four = case.read(RESUME, &resume(checkpoint(&page_three), 1)).await;
    assert_page(&page_four, &[fourth], fifth, fourth, false);
    let page_five = case
        .read(RESUME, &resume(token(&page_four, "next_cursor"), 2))
        .await;
    assert_page(&page_five, &[fifth], fifth, fifth, true);
    assert_eq!(page_five["items"][0]["subject_type"], "guidance");

    let idle = case.read(RESUME, &resume(checkpoint(&page_five), 1)).await;
    assert_page(&idle, &[], fifth, fifth, true);
}

#[tokio::test]
async fn test_cv_017_accepts_prechange_continuation_and_checkpoint_tokens() {
    let case = VaultCase::new();
    fs::create_dir(&case.vault).unwrap();
    let db = Connection::open(case.vault.join("vault.sqlite3")).unwrap();
    db.execute_batch(include_str!("identity_schema_four.sql"))
        .unwrap();
    drop(db);

    // These are the claims emitted by the pre-change reader after the first
    // event of this fixture. Keep the fixture independent of the current encoder.
    let legacy_token = |watermark: Value| {
        cv1(&json!([
            "58316bbbad430f119335d189b66864f5",
            "ba04791fa8364be93f7d944c838a2447",
            SUBSCRIPTION,
            {},
            1,
            watermark
        ])
        .to_string())
    };
    let later = commit_seq(&create_observation(&case, "post-cursor-write"));
    assert!(later > 8);
    let next = direct_changes(&case, &resume(&legacy_token(json!(8)), 20));
    assert_page(&next, &[2, 3, 4, 5, 6, 7, 8], 8, 8, true);

    let poll = case
        .read(RESUME, &resume(&legacy_token(Value::Null), 20))
        .await;
    assert_page(&poll, &[2, 3, 4, 5, 6, 7, 8, later], later, later, true);
}

#[tokio::test]
async fn test_cv_017_rejects_malformed_and_mismatched_cursors_without_mutating() {
    let case = VaultCase::new();
    let info = VaultStore::initialize(&case.vault).unwrap().info().unwrap();
    let created = create_observation(&case, "retained");
    let first = commit_seq(&created);
    let second = commit_seq(&create_observation(&case, "second"));
    let initial = direct_changes(&case, &start(0, 1));
    let next = token(&initial, "next_cursor");
    let checkpoint = checkpoint(&initial);

    let all_events = direct_changes(&case, &start(0, 20))["items"].clone();
    let item_args = json!({"item_id": id(success(&created))});
    let item = direct(&case, ACTOR, &[Read], "get_item", &item_args);
    let receipt_args = json!({"request_id": "retained"});
    let receipt = direct(&case, ACTOR, &[Read, Work], "get_receipt", &receipt_args);

    let list = direct(&case, ACTOR, &[Read], "list_items", &json!({"limit": 1}));
    let list_cursor = token(success(&list), "next_cursor");
    for invalid in [
        "",
        "unknown-cursor",
        "cv1.0",
        "cv1.zz",
        &cv1("["),
        list_cursor,
    ] {
        assert_rejected(&case, RESUME, &resume(invalid, 1)).await;
    }

    // Change one legacy claim at a time so each binding and validation is independent.
    let claims = json!([
        info.vault_id,
        info.instance_epoch,
        SUBSCRIPTION,
        {},
        first,
        second
    ]);
    for (index, value) in [
        (0, json!("foreign-vault")),
        (1, json!("stale-epoch")),
        (2, json!("different-subscription")),
        (3, json!({"kind": "observation"})),
        (4, json!("1")),
        (4, json!(-1)),
        (5, json!(false)),
        (5, json!(0)),
    ] {
        let mut invalid = claims.clone();
        invalid[index] = value;
        assert_rejected(&case, RESUME, &resume(&cv1(&invalid.to_string()), 1)).await;
    }

    let foreign = VaultCase::new();
    VaultStore::initialize(&foreign.vault).unwrap();
    create_observation(&foreign, "foreign-first");
    create_observation(&foreign, "foreign-second");
    let foreign_page = direct_changes(&foreign, &start(0, 1));
    for key in ["next_cursor", "checkpoint_cursor"] {
        assert_rejected(&case, RESUME, &resume(token(&foreign_page, key), 1)).await;
    }

    for cursor in [next, checkpoint] {
        let mut request = resume(cursor, 1);
        request["subscription"] = json!("another-consumer");
        assert_rejected(&case, RESUME, &request).await;
        request["subscription"] = json!(SUBSCRIPTION);
        request["filters"] = json!({"kind": "observation"});
        assert_rejected(&case, RESUME, &request).await;

        request["filters"] = json!({});
        for after_seq in [0, first] {
            request["after_seq"] = json!(after_seq);
            assert_rejected(&case, AMBIGUOUS, &request).await;
        }
    }

    assert_eq!(direct_changes(&case, &start(0, 20))["items"], all_events);
    assert_eq!(direct(&case, ACTOR, &[Read], "get_item", &item_args), item);
    assert_eq!(
        direct(&case, ACTOR, &[Read, Work], "get_receipt", &receipt_args),
        receipt
    );
    assert_eq!(VaultStore::open(&case.vault).unwrap().info().unwrap(), info);
}

fn create_observation(case: &VaultCase, request_id: &str) -> Value {
    let args = creation("observation", request_id, json!({}), json!({}));
    direct(case, ACTOR, &[Work], "create_item", &args)
}

async fn cli_create_observation(case: &VaultCase, request_id: &str) -> u64 {
    let args = creation("observation", request_id, json!({}), json!({}));
    commit_seq(&case.cli(EDITOR, &[Work], CREATE, &args).await["value"])
}

fn commit_seq(reply: &Value) -> u64 {
    success(reply);
    reply["receipt"]["commit_seq"]
        .as_u64()
        .expect("committed event sequence")
}

fn direct_changes(case: &VaultCase, args: &Value) -> Value {
    let reply = direct(case, ACTOR, &[Read], "changes", args);
    assert_eq!(reply.get("receipt"), Some(&Value::Null));
    success(&reply).clone()
}

async fn assert_rejected(case: &VaultCase, script: &str, args: &Value) {
    assert_error(
        &direct(case, ACTOR, &[Read], "changes", args),
        "VALIDATION_ERROR",
    );
    let report = case.cli(ACTOR, &[Read], script, args).await;
    assert_error(&report["value"], "VALIDATION_ERROR");
    assert_eq!(report["receipts"], json!([]));
}

fn start(after_seq: u64, limit: u64) -> Value {
    json!({"subscription": SUBSCRIPTION, "filters": {}, "after_seq": after_seq, "limit": limit})
}

fn resume(cursor: &str, limit: u64) -> Value {
    json!({"subscription": SUBSCRIPTION, "filters": {}, "cursor": cursor, "limit": limit})
}

fn assert_page(page: &Value, sequences: &[u64], high_water: u64, scanned: u64, complete: bool) {
    assert_eq!(page["subscription"].as_str(), Some(SUBSCRIPTION), "{page}");
    assert_eq!(page["high_water"].as_u64(), Some(high_water), "{page}");
    assert_eq!(page["scanned_through"].as_u64(), Some(scanned), "{page}");
    assert_eq!(page["complete"].as_bool(), Some(complete), "{page}");
    let items = page["items"].as_array().expect("event page items");
    let actual = items
        .iter()
        .map(|event| event["seq"].as_u64().expect("event sequence"));
    assert!(
        actual.eq(sequences.iter().copied()),
        "expected sequences {sequences:?}: {page}"
    );
    checkpoint(page);
    if complete {
        assert_eq!(page.get("next_cursor"), Some(&Value::Null), "{page}");
    } else {
        token(page, "next_cursor");
    }
}

fn checkpoint(page: &Value) -> &str {
    token(page, "checkpoint_cursor")
}

fn token<'a>(page: &'a Value, key: &str) -> &'a str {
    page[key]
        .as_str()
        .filter(|token| !token.is_empty())
        .unwrap_or_else(|| panic!("expected nonempty {key}: {page}"))
}

fn cv1(claims: &str) -> String {
    let mut cursor = String::from("cv1.");
    for byte in claims.bytes() {
        write!(cursor, "{byte:02x}").unwrap();
    }
    cursor
}
