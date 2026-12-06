use std::fmt::Write;

use super::*;

const CONSUMER: &str = "planner/café";
const PROCESSOR: &str = "triage-v1";
const START_SCAN: &str = r#"
ctx.changes(args["subscription"], filters=args["filters"], after_seq=args["after_seq"],
            limit=args["limit"])
"#;
const RESUME_SCAN: &str = r#"
ctx.changes(args["subscription"], filters=args["filters"], cursor=args["cursor"],
            limit=args["limit"])
"#;
const GET_CHECKPOINT: &str = r#"
ctx.get_checkpoint(args["consumer"], filters=args["filters"],
                   processor_version=args["processor_version"])
"#;
const PUT_CHECKPOINT: &str = r#"
ctx.put_checkpoint(args["consumer"], expected_version=args["expected_version"],
                   filters=args["filters"], processor_version=args["processor_version"],
                   cursor=args["cursor"], request_id=args["request_id"],
                   reset_reason=args.get("reset_reason"))
"#;
const POLL_CHECKPOINT: &str = r#"
saved = ctx.get_checkpoint(args["consumer"], filters=args["filters"],
                           processor_version=args["processor_version"])
page = ctx.changes(args["consumer"], filters=args["filters"],
                   cursor=saved["value"]["cursor"], limit=args["limit"])
{"checkpoint": saved, "page": page}
"#;

#[tokio::test]
async fn test_cv_029_filtered_windows_cross_empty_pages_and_use_historical_associations() {
    let case = initialized();
    let first = source(&case, "first-source");
    let second = source(&case, "second-source");
    let first_seq = commit_seq(&first);
    let second_seq = commit_seq(&second);
    let args = creation(
        "observation",
        "unassociated",
        json!({"origin": origin()}),
        json!({"tags": ["café", "triage"]}),
    );
    let captured = write(&case, Work, "create_item", &args);
    let observation = success(&captured);
    let capture_seq = commit_seq(&captured);
    let acquisition = |source: &Value, key: &str| {
        let mut args = args.clone();
        args["fields"]["source_ref"] = success(source)["ref"].clone();
        args["request_id"] = json!(key);
        args
    };
    let acquired_first = write(
        &case,
        Work,
        "create_item",
        &acquisition(&first, "acquire-first"),
    );
    assert_match(&acquired_first, observation, "observation_identity");
    let first_acquisition_seq = commit_seq(&acquired_first);
    let tagged = write(
        &case,
        Work,
        "revise_item",
        &edit(
            observation,
            "add-tag",
            json!({"tags": ["triage", "café", "new"]}),
        ),
    );
    let high_water = commit_seq(&tagged);

    let filters = json!({
        "kind": "observation", "state": "active", "tags_all": ["triage", "café"],
        "service": "issues", "namespace": "example/team", "object_type": "ticket",
        "external_id": "TEST-42", "provider_version": "etag-1", "selector": "whole",
        "source_id": id(success(&second)),
    });
    let opening = case.read(START_SCAN, &scan(&filters, 0, 1)).await;
    assert_page(&opening, &[], high_water, first_seq, false);

    // An independent process acquires the same capture above the open window.
    let acquired_second = case
        .cli(
            EDITOR,
            &[Work],
            CREATE,
            &acquisition(&second, "acquire-second"),
        )
        .await;
    let acquired_second = &acquired_second["value"];
    assert_match(acquired_second, success(&tagged), "observation_identity");
    let second_acquisition_seq = commit_seq(acquired_second);
    let revised_source = write(
        &case,
        Policy,
        "revise_item",
        &edit(success(&second), "edit-source", json!({"body": EDIT})),
    );
    let archived = write(
        &case,
        Work,
        "set_state",
        &transition(success(&tagged), "archived", "archive-input"),
    );
    let untagged = write(
        &case,
        Work,
        "revise_item",
        &edit(
            success(&archived),
            "remove-tags",
            json!({"tags": ["triage"]}),
        ),
    );
    let latest = commit_seq(&untagged);
    assert_ne!(success(&revised_source)["ref"], success(&second)["ref"]);
    assert_ne!(success(&untagged)["ref"], success(&tagged)["ref"]);

    // Reordering and repeating tags preserves the cursor scope. Each CLI call
    // starts a fresh process, with only the preceding continuation passed in.
    let mut equivalent = filters.clone();
    equivalent["tags_all"] = json!(["café", "triage", "café"]);
    let mut page = opening;
    for scanned in [second_seq, capture_seq, first_acquisition_seq, high_water] {
        page = case
            .read(RESUME_SCAN, &resume(&equivalent, &page["next_cursor"], 1))
            .await;
        assert_page(&page, &[], high_water, scanned, scanned == high_water);
    }

    let fresh = case
        .read(
            RESUME_SCAN,
            &resume(&filters, &page["checkpoint_cursor"], 20),
        )
        .await;
    assert_page(&fresh, &[second_acquisition_seq], latest, latest, true);
    let event = &fresh["items"][0];
    assert_eq!(event["subject_type"], "source_observation");
    assert_eq!(event["source_id"], id(success(&second)));
    assert_eq!(event["source_ref"], success(&second)["ref"]);
    assert_eq!(event["observation_ref"], success(&tagged)["ref"]);
    let historical = case
        .get(
            id(observation),
            event["observation_ref"]["revision"].as_u64(),
        )
        .await;
    assert_eq!(historical, item_value(success(&tagged)));

    // The first source sees its own acquisition and the following Observation edit.
    // The second acquisition only belongs to the newly associated source.
    let mut first_filters = filters.clone();
    first_filters["source_id"] = json!(id(success(&first)));
    let first_history = direct_page(&case, &scan(&first_filters, 0, 20));
    assert_page(
        &first_history,
        &[first_acquisition_seq, high_water],
        latest,
        latest,
        true,
    );
    assert_eq!(
        first_history["items"][0]["source_ref"],
        success(&first)["ref"]
    );
    assert_eq!(
        first_history["items"][0]["observation_ref"],
        observation["ref"]
    );
    assert_eq!(
        first_history["items"][1]["revision"],
        success(&tagged)["ref"]["revision"]
    );

    let mut all_sources = filters;
    all_sources.as_object_mut().unwrap().remove("source_id");
    let history = direct_page(&case, &scan(&all_sources, 0, 20));
    assert_page(
        &history,
        &[
            capture_seq,
            first_acquisition_seq,
            high_water,
            second_acquisition_seq,
        ],
        latest,
        latest,
        true,
    );
    // Change one predicate at a time so ignored predicates cannot pass.
    for (key, mismatch) in [
        ("kind", json!("source")),
        ("tags_all", json!(["triage", "absent"])),
        ("service", json!("other-service")),
        ("namespace", json!("other/team")),
        ("object_type", json!("comment")),
        ("external_id", json!("TEST-43")),
        ("provider_version", json!("etag-2")),
        ("selector", json!("section:2")),
    ] {
        let mut query = all_sources.clone();
        query[key] = mismatch;
        assert_page(
            &direct_page(&case, &scan(&query, 0, 20)),
            &[],
            latest,
            latest,
            true,
        );
    }
    let mut archive_filter = all_sources;
    archive_filter["state"] = json!("archived");
    assert_page(
        &direct_page(&case, &scan(&archive_filter, 0, 20)),
        &[commit_seq(&archived)],
        latest,
        latest,
        true,
    );
}

#[tokio::test]
async fn test_cv_029_acknowledges_scanned_empty_page_and_recovers_lost_reply() {
    let case = initialized();
    let filters = json!({"kind": "observation", "tags_all": ["triage", "café"]});
    let scope = checkpoint_scope(&filters);
    let first = commit_seq(&source(&case, "first-unmatched"));
    let second = commit_seq(&source(&case, "second-unmatched"));
    let initial_match = observation(&case, "initial-match");
    let third = commit_seq(&initial_match);

    let initial = case.read(GET_CHECKPOINT, &scope).await;
    assert_checkpoint(&initial, 0, &Value::Null);
    let page = case
        .read(RESUME_SCAN, &resume(&filters, &initial["cursor"], 2))
        .await;
    assert_page(&page, &[], third, second, false);
    assert!(first < second);
    assert_eq!(read_checkpoint(&case, &scope), initial);

    let args = acknowledgement(&scope, 0, &page["checkpoint_cursor"], "ack-empty");
    let later_args = matched_observation("later-match");
    let later = case.cli(EDITOR, &[Work], CREATE, &later_args).await;
    let fourth = commit_seq(&later["value"]);
    let feed = case.events().await;
    let old_window = case
        .read(RESUME_SCAN, &resume(&filters, &page["next_cursor"], 20))
        .await;
    assert_page(&old_window, &[third], third, third, true);

    let rolled_back = case
        .execute(
            ACTOR,
            &[Work],
            PUT_CHECKPOINT,
            &args,
            Some(ExecutionFault::BeforeCommit {
                request_id: "ack-empty",
            }),
        )
        .await;
    assert_eq!(
        rolled_back.outcome.unwrap_err().status,
        ExecutionFailureStatus::NotCommitted
    );
    assert!(rolled_back.receipts.is_empty());
    assert_eq!(read_checkpoint(&case, &scope), initial);
    assert_error(&case.call(&[Read, Work], RECEIPT, &args).await, "NOT_FOUND");

    let lost = case
        .execute(
            ACTOR,
            &[Work],
            PUT_CHECKPOINT,
            &args,
            Some(ExecutionFault::AfterCommitBeforeReply {
                request_id: "ack-empty",
            }),
        )
        .await;
    assert_eq!(
        lost.outcome.unwrap_err().status,
        ExecutionFailureStatus::Unknown
    );
    assert_eq!(lost.unresolved_request_ids, ["ack-empty"]);
    assert!(lost.receipts.is_empty());

    let mut poll = scope.clone();
    poll["limit"] = json!(20);
    poll["filters"]["tags_all"] = json!(["café", "triage", "triage"]);
    let resumed = case.cli(ACTOR, &[Read], POLL_CHECKPOINT, &poll).await;
    assert_eq!(resumed["receipts"], json!([]));
    assert_checkpoint(
        success(&resumed["value"]["checkpoint"]),
        1,
        &page["checkpoint_cursor"],
    );
    let new_window = success(&resumed["value"]["page"]);
    assert_page(new_window, &[third, fourth], fourth, fourth, true);
    assert_ne!(new_window["items"][0]["id"], new_window["items"][1]["id"]);

    let saved = case.cli(ACTOR, &[Read, Work], RECEIPT, &args).await;
    assert_eq!(saved["receipts"], json!([]));
    let stored = success(&saved["value"]);
    let original = json!({"ok": true, "value": stored["value"], "receipt": stored["receipt"]});
    assert_write_receipt(&original, "ack-empty");

    let advance = acknowledgement(&scope, 1, &new_window["checkpoint_cursor"], "advance");
    let advanced = write(&case, Work, "put_checkpoint", &advance);
    assert_write_receipt(&advanced, "advance");
    let mut retry = args.clone();
    retry["filters"] = poll["filters"].clone();
    let replay = case.cli(ACTOR, &[Work], PUT_CHECKPOINT, &retry).await;
    assert_replay(&replay["value"], &original);
    assert_eq!(replay["receipts"], json!([replay["value"]["receipt"]]));
    let mut changed_retry = args;
    changed_retry["cursor"] = new_window["checkpoint_cursor"].clone();
    assert_error(
        &case.call(&[Work], PUT_CHECKPOINT, &changed_retry).await,
        "IDEMPOTENCY_CONFLICT",
    );

    let final_poll = case.cli(ACTOR, &[Read], POLL_CHECKPOINT, &poll).await;
    assert_ne!(resumed["execution_id"], final_poll["execution_id"]);
    assert_eq!(final_poll["receipts"], json!([]));
    assert_checkpoint(
        success(&final_poll["value"]["checkpoint"]),
        2,
        &new_window["checkpoint_cursor"],
    );
    assert_page(
        success(&final_poll["value"]["page"]),
        &[],
        fourth,
        fourth,
        true,
    );
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_029_requires_cas_and_explicit_boundaries_for_resets() {
    let case = initialized();
    let filters = json!({"kind": "observation"});
    let scope = checkpoint_scope(&filters);
    let first = commit_seq(&observation(&case, "first"));
    let second = commit_seq(&observation(&case, "second"));
    let rewind = direct_page(&case, &scan(&filters, 0, 1));
    let end = direct_page(&case, &scan(&filters, 0, 2));
    let initial = acknowledgement(&scope, 0, &end["checkpoint_cursor"], "establish");
    assert_write_receipt(&write(&case, Work, "put_checkpoint", &initial), "establish");
    let before = read_checkpoint(&case, &scope);
    assert_checkpoint(&before, 1, &end["checkpoint_cursor"]);
    let feed = case.events().await;

    let stale = acknowledgement(&scope, 0, &end["checkpoint_cursor"], "stale");
    reject_write(&case, &stale, "CHECKPOINT_CONFLICT").await;
    let mut earlier = acknowledgement(&scope, 1, &rewind["checkpoint_cursor"], "rewind");
    reject_write(&case, &earlier, "VALIDATION_ERROR").await;
    earlier["reset_reason"] = json!(" \t");
    reject_write(&case, &earlier, "VALIDATION_ERROR").await;
    assert_eq!(read_checkpoint(&case, &scope), before);

    let mut new_processor = scope.clone();
    new_processor["processor_version"] = json!("triage-v2");
    let new_filters = json!({"kind": "observation", "tags_all": ["triage"]});
    let new_scope = checkpoint_scope(&new_filters);
    for incompatible in [&new_processor, &new_scope] {
        assert_error(
            &case.call(&[Read], GET_CHECKPOINT, incompatible).await,
            "DEFINITION_CHANGED",
        );
    }
    let changed_processor =
        acknowledgement(&new_processor, 1, &end["checkpoint_cursor"], "processor");
    reject_write(&case, &changed_processor, "DEFINITION_CHANGED").await;
    let filter_boundary = direct_page(&case, &scan(&new_filters, 0, 1));
    let mut changed_scope = acknowledgement(
        &new_scope,
        1,
        &filter_boundary["checkpoint_cursor"],
        "scope",
    );
    reject_write(&case, &changed_scope, "DEFINITION_CHANGED").await;
    changed_scope["processor_version"] = new_processor["processor_version"].clone();
    changed_scope["reset_reason"] = json!("Reprocess with the revised triage definition.");
    let mut wrong_boundary = changed_scope.clone();
    wrong_boundary["cursor"] = rewind["checkpoint_cursor"].clone();
    reject_write(&case, &wrong_boundary, "VALIDATION_ERROR").await;
    let mut missing_boundary = changed_scope.clone();
    missing_boundary.as_object_mut().unwrap().remove("cursor");
    assert_error(
        &write(&case, Work, "put_checkpoint", &missing_boundary),
        "VALIDATION_ERROR",
    );
    assert_eq!(read_checkpoint(&case, &scope), before);

    earlier["reset_reason"] = json!("Reevaluate the second event.");
    let rewound = case.cli(ACTOR, &[Work], PUT_CHECKPOINT, &earlier).await;
    assert_write_receipt(&rewound["value"], "rewind");
    assert_checkpoint(
        &read_checkpoint(&case, &scope),
        2,
        &rewind["checkpoint_cursor"],
    );
    let page = case
        .read(
            RESUME_SCAN,
            &resume(&filters, &rewind["checkpoint_cursor"], 20),
        )
        .await;
    assert_page(&page, &[second], second, second, true);

    reject_write(&case, &changed_scope, "CHECKPOINT_CONFLICT").await;
    changed_scope["expected_version"] = json!(2);
    let rebound = write(&case, Work, "put_checkpoint", &changed_scope);
    assert_write_receipt(&rebound, "scope");
    let mut rebound_scope = new_scope;
    rebound_scope["processor_version"] = new_processor["processor_version"].clone();
    let checkpoint = case
        .ok(EDITOR, &[Read], GET_CHECKPOINT, &rebound_scope)
        .await;
    assert_checkpoint(&checkpoint, 3, &filter_boundary["checkpoint_cursor"]);
    let page = case
        .read(
            RESUME_SCAN,
            &resume(&new_filters, &checkpoint["cursor"], 20),
        )
        .await;
    assert_page(&page, &[second], second, second, true);
    assert_eq!(filter_boundary["scanned_through"], first);
    assert_error(
        &case.call(&[Read], GET_CHECKPOINT, &scope).await,
        "DEFINITION_CHANGED",
    );
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_029_rejects_purpose_scope_and_vault_mismatches_without_advancing() {
    let case = initialized();
    let filters = json!({"kind": "observation"});
    let scope = checkpoint_scope(&filters);
    observation(&case, "first");
    observation(&case, "second");
    let first = direct_page(&case, &scan(&filters, 0, 1));
    let end = direct_page(&case, &scan(&filters, 0, 2));
    let initial = acknowledgement(&scope, 0, &first["checkpoint_cursor"], "bind");
    assert_write_receipt(&write(&case, Work, "put_checkpoint", &initial), "bind");
    let before = read_checkpoint(&case, &scope);
    let feed = case.events().await;

    let foreign = initialized();
    observation(&foreign, "foreign-first");
    observation(&foreign, "foreign-second");
    let foreign_page = direct_page(&foreign, &scan(&filters, 0, 2));

    let mut other_subscription = scan(&filters, 0, 2);
    other_subscription["subscription"] = json!("other-consumer");
    let other_page = direct_page(&case, &other_subscription);
    let other_filters = json!({"kind": "source"});
    let other_filter_page = direct_page(&case, &scan(&other_filters, 0, 2));
    let unfiltered = direct_page(&case, &scan(&json!({}), 0, 2));
    let list = direct(&case, ACTOR, &[Read], "list_items", &json!({"limit": 1}));
    let list_cursor = &success(&list)["next_cursor"];
    assert!(list_cursor.is_string());

    let attempt = acknowledgement(&scope, 1, &end["checkpoint_cursor"], "reject-then-advance");
    for cursor in [
        &first["next_cursor"],
        &foreign_page["checkpoint_cursor"],
        &other_page["checkpoint_cursor"],
        &other_filter_page["checkpoint_cursor"],
        &unfiltered["checkpoint_cursor"],
        list_cursor,
        &json!("provider/opaque-position"),
    ] {
        let mut invalid = attempt.clone();
        invalid["cursor"] = cursor.clone();
        reject_write(&case, &invalid, "VALIDATION_ERROR").await;
        assert_eq!(read_checkpoint(&case, &scope), before);
        if cursor != &first["next_cursor"] {
            assert_error(
                &case
                    .call(&[Read], RESUME_SCAN, &resume(&filters, cursor, 2))
                    .await,
                "VALIDATION_ERROR",
            );
        }
    }
    // Both token purposes are valid for reading yet still exclude explicit after_seq.
    for cursor in [&first["next_cursor"], &first["checkpoint_cursor"]] {
        let mut mixed = resume(&filters, cursor, 2);
        mixed["after_seq"] = json!(0);
        assert_error(
            &direct(&case, ACTOR, &[Read], "changes", &mixed),
            "VALIDATION_ERROR",
        );
    }

    let valid = case.call(&[Work], PUT_CHECKPOINT, &attempt).await;
    assert_write_receipt(&valid, "reject-then-advance");
    assert_checkpoint(
        &read_checkpoint(&case, &scope),
        2,
        &end["checkpoint_cursor"],
    );
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_029_checks_cursor_positions_and_epoch_and_accepts_legacy_checkpoints() {
    let case = initialized();
    let info = VaultStore::open(&case.vault).unwrap().info().unwrap();
    let first = commit_seq(&observation(&case, "legacy-first"));
    let second = commit_seq(&observation(&case, "legacy-second"));
    let filters = json!({});
    let scope = checkpoint_scope(&filters);

    // Use the previous public wire format independently of the new encoder.
    let legacy = |epoch: &str, position: Value, watermark: Value| {
        let claims = json!([info.vault_id, epoch, CONSUMER, {}, position, watermark]);
        let mut token = String::from("cv1.");
        for byte in claims.to_string().bytes() {
            write!(token, "{byte:02x}").unwrap();
        }
        json!(token)
    };
    let old_checkpoint = legacy(&info.instance_epoch, json!(first), Value::Null);
    let page = case
        .read(RESUME_SCAN, &resume(&filters, &old_checkpoint, 2))
        .await;
    assert_page(&page, &[second], second, second, true);
    let invalid_tokens = [
        legacy("another-epoch", json!(first), Value::Null),
        legacy(&info.instance_epoch, json!(-1), Value::Null),
        legacy(&info.instance_epoch, json!(second + 1), Value::Null),
        legacy(&info.instance_epoch, json!(first), json!(first)),
        legacy(&info.instance_epoch, json!(first), json!(second + 1)),
    ];
    for cursor in &invalid_tokens {
        assert_error(
            &direct(
                &case,
                ACTOR,
                &[Read],
                "changes",
                &resume(&filters, cursor, 2),
            ),
            "VALIDATION_ERROR",
        );
    }

    let args = acknowledgement(&scope, 0, &old_checkpoint, "accept-legacy");
    let feed = case.events().await;
    assert_write_receipt(
        &write(&case, Work, "put_checkpoint", &args),
        "accept-legacy",
    );
    let before = read_checkpoint(&case, &scope);
    assert_checkpoint(&before, 1, &old_checkpoint);
    for cursor in invalid_tokens {
        let invalid = acknowledgement(&scope, 1, &cursor, "invalid-legacy");
        reject_write(&case, &invalid, "VALIDATION_ERROR").await;
        assert_eq!(read_checkpoint(&case, &scope), before);
    }
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_029_validates_filter_arguments_and_independent_host_grants() {
    let case = initialized();
    let filter = json!({"kind": "observation"});
    let scope = checkpoint_scope(&filter);
    let scan_args = scan(&filter, 0, 2);
    let page = direct_page(&case, &scan_args);
    assert_page(&page, &[], 0, 0, true);
    let args = acknowledgement(&scope, 0, &page["checkpoint_cursor"], "checked-ack");
    for (operation, script, arguments, grants) in [
        ("changes", START_SCAN, &scan_args, &[Work, Policy][..]),
        (
            "get_checkpoint",
            GET_CHECKPOINT,
            &scope,
            &[Work, Policy][..],
        ),
        ("put_checkpoint", PUT_CHECKPOINT, &args, &[Read, Policy][..]),
    ] {
        assert_error(
            &direct(&case, ACTOR, grants, operation, arguments),
            "CAPABILITY_DENIED",
        );
        let denied = case.cli(ACTOR, grants, script, arguments).await;
        assert_error(&denied["value"], "CAPABILITY_DENIED");
        assert_eq!(denied["receipts"], json!([]));
    }

    for invalid in [
        json!({"subject_type": "item"}),
        json!({"kind": "guidance"}),
        json!({"kind": "observation", "state": "ready"}),
        json!({"tags_all": ["triage", true]}),
        json!({"source_id": "obs_wrong_kind"}),
        json!({"service": ""}),
        json!({"external_id": 42}),
    ] {
        let query = scan(&invalid, 0, 2);
        assert_error(
            &direct(&case, ACTOR, &[Read], "changes", &query),
            "VALIDATION_ERROR",
        );
        assert_error(
            &case.call(&[Read], START_SCAN, &query).await,
            "VALIDATION_ERROR",
        );
        assert_error(
            &direct(
                &case,
                ACTOR,
                &[Read],
                "get_checkpoint",
                &checkpoint_scope(&invalid),
            ),
            "VALIDATION_ERROR",
        );
    }
    for (key, value) in [
        ("consumer", json!("")),
        ("processor_version", json!("")),
        ("expected_version", json!(-1)),
        ("cursor", Value::Null),
        ("request_id", json!("")),
    ] {
        let mut invalid = args.clone();
        invalid[key] = value;
        assert_error(
            &write(&case, Work, "put_checkpoint", &invalid),
            "VALIDATION_ERROR",
        );
    }
    for mistyped in [
        "ctx.get_checkpoint(17, filters={}, processor_version='v1')",
        "ctx.put_checkpoint('name', expected_version='0', filters={}, processor_version='v1', cursor='cursor', request_id='bad')",
    ] {
        let program = format!("{PUT_CHECKPOINT}\n{mistyped}");
        let rejected = case.execution(ACTOR, &[Work, Read], &program, &args).await;
        assert_eq!(rejected["error"]["code"], "TYPING_ERROR", "{rejected}");
        assert_eq!(rejected["receipts"], json!([]));
    }
    assert_checkpoint(&read_checkpoint(&case, &scope), 0, &Value::Null);
    assert_error(&case.call(&[Read, Work], RECEIPT, &args).await, "NOT_FOUND");

    let acknowledged = case.call(&[Work], PUT_CHECKPOINT, &args).await;
    assert_write_receipt(&acknowledged, "checked-ack");
    assert_checkpoint(
        &read_checkpoint(&case, &scope),
        1,
        &page["checkpoint_cursor"],
    );
    assert_error(
        &case.call(&[Read], RECEIPT, &args).await,
        "CAPABILITY_DENIED",
    );
    assert_error(
        &case.cli(EDITOR, &[Read, Work], RECEIPT, &args).await["value"],
        "NOT_FOUND",
    );
    assert_eq!(case.events().await, json!([]));
}

fn initialized() -> VaultCase {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    case
}

fn write(case: &VaultCase, grant: VaultGrant, operation: &str, args: &Value) -> Value {
    direct(case, ACTOR, &[grant], operation, args)
}

fn source(case: &VaultCase, request: &str) -> Value {
    write(
        case,
        Policy,
        "create_item",
        &creation("source", request, source_fields(), json!({})),
    )
}

fn matched_observation(request: &str) -> Value {
    creation(
        "observation",
        request,
        json!({}),
        json!({"tags": ["café", "triage"]}),
    )
}

fn observation(case: &VaultCase, request: &str) -> Value {
    write(case, Work, "create_item", &matched_observation(request))
}

fn commit_seq(reply: &Value) -> u64 {
    success(reply);
    reply["receipt"]["commit_seq"]
        .as_u64()
        .expect("committed event sequence")
}

fn scan(filters: &Value, after_seq: u64, limit: u64) -> Value {
    json!({"subscription": CONSUMER, "filters": filters, "after_seq": after_seq, "limit": limit})
}

fn resume(filters: &Value, cursor: &Value, limit: u64) -> Value {
    json!({"subscription": CONSUMER, "filters": filters, "cursor": cursor, "limit": limit})
}

fn direct_page(case: &VaultCase, args: &Value) -> Value {
    let read = direct(case, ACTOR, &[Read], "changes", args);
    assert_eq!(read.get("receipt"), Some(&Value::Null));
    success(&read).clone()
}

fn assert_page(page: &Value, sequences: &[u64], high_water: u64, scanned: u64, complete: bool) {
    assert_eq!(page["subscription"], CONSUMER);
    assert_eq!(page["high_water"].as_u64(), Some(high_water));
    assert_eq!(page["scanned_through"].as_u64(), Some(scanned));
    assert_eq!(page["complete"].as_bool(), Some(complete));
    let actual = page["items"]
        .as_array()
        .expect("events")
        .iter()
        .map(|event| event["seq"].as_u64().expect("event sequence"));
    assert!(
        actual.eq(sequences.iter().copied()),
        "expected sequences {sequences:?}: {page}"
    );
    assert_token(&page["checkpoint_cursor"]);
    if complete {
        assert_eq!(page.get("next_cursor"), Some(&Value::Null));
    } else {
        assert_token(&page["next_cursor"]);
    }
}

fn assert_token(cursor: &Value) {
    assert!(
        cursor.as_str().is_some_and(|token| !token.is_empty()),
        "{cursor}"
    );
}

fn checkpoint_scope(filters: &Value) -> Value {
    json!({"consumer": CONSUMER, "filters": filters, "processor_version": PROCESSOR})
}

fn acknowledgement(scope: &Value, version: u64, cursor: &Value, request: &str) -> Value {
    let mut args = scope.clone();
    args["expected_version"] = json!(version);
    args["cursor"] = cursor.clone();
    args["request_id"] = json!(request);
    args
}

fn read_checkpoint(case: &VaultCase, args: &Value) -> Value {
    let reply = direct(case, ACTOR, &[Read], "get_checkpoint", args);
    assert_eq!(reply.get("receipt"), Some(&Value::Null));
    success(&reply).clone()
}

fn assert_checkpoint(checkpoint: &Value, version: u64, cursor: &Value) {
    assert_eq!(
        checkpoint["version"].as_u64(),
        Some(version),
        "{checkpoint}"
    );
    assert_eq!(checkpoint.get("cursor"), Some(cursor));
}

fn assert_write_receipt(reply: &Value, request_id: &str) {
    success(reply);
    assert_eq!(reply["receipt"]["operation"], "put_checkpoint");
    assert_eq!(reply["receipt"]["request_id"], request_id);
    assert_eq!(reply["receipt"]["replayed"], false);
    assert_eq!(reply["receipt"].get("commit_seq"), Some(&Value::Null));
}

async fn reject_write(case: &VaultCase, args: &Value, code: &str) {
    let rejected = case.cli(ACTOR, &[Work], PUT_CHECKPOINT, args).await;
    assert_error(&rejected["value"], code);
    assert_eq!(rejected["receipts"], json!([]));
    assert_error(&case.call(&[Read, Work], RECEIPT, args).await, "NOT_FOUND");
}
