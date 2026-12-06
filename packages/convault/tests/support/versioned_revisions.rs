use super::*;

#[tokio::test]
async fn test_cv_010_guidance_history_is_atomic_and_vault_local() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let other = VaultCase::new();
    VaultStore::initialize(&other.vault).unwrap();
    let other_initial = other.ok(ACTOR, &[Read], READ_GUIDANCE, &json!({})).await;
    let initial = case.ok(ACTOR, &[Read], READ_GUIDANCE, &json!({})).await;
    let revision = initial["revision"]
        .as_u64()
        .expect("initial guidance revision");
    let first = case
        .ok(
            ACTOR,
            &[Policy],
            REVISE_GUIDANCE,
            &json!({"expected_revision": revision, "body": BODY, "request_id": "guidance-1"}),
        )
        .await;
    assert_guidance(&first, revision + 1, BODY, ACTOR);

    let args = json!({"expected_revision": revision + 1, "body": EDIT, "request_id": "guidance-2"});
    let events = case.events().await;
    let report = case
        .execute(
            EDITOR,
            &[Policy],
            REVISE_GUIDANCE,
            &args,
            Some(ExecutionFault::BeforeCommit {
                request_id: "guidance-2",
            }),
        )
        .await;
    let failure = report
        .outcome
        .expect_err("fault must roll back the guidance edit");
    assert_eq!(failure.status, ExecutionFailureStatus::NotCommitted);
    assert!(report.receipts.is_empty());
    assert!(report.unresolved_request_ids.is_empty());
    assert_eq!(case.events().await, events);
    assert_eq!(
        case.ok(ACTOR, &[Read], READ_GUIDANCE, &json!({})).await,
        first
    );
    let absent = case.cli(EDITOR, &[Read, Policy], RECEIPT, &args).await;
    assert_error(&absent["value"], "NOT_FOUND");

    let report = case.cli(EDITOR, &[Policy], REVISE_GUIDANCE, &args).await;
    let latest = success(&report["value"]);
    assert_guidance(latest, revision + 2, EDIT, EDITOR);
    let events_after = case.events().await;
    assert_eq!(
        events_after.as_array().unwrap().len(),
        events.as_array().unwrap().len() + 1
    );
    let event = events_after.as_array().unwrap().last().unwrap();
    assert_eq!(event["subject_type"], "guidance");
    assert_eq!(event["revision"], revision + 2);
    assert_eq!(event["seq"], report["value"]["receipt"]["commit_seq"]);
    assert_eq!(
        case.ok(ACTOR, &[Read], READ_GUIDANCE, &json!({})).await,
        *latest
    );
    for (at, expected) in [(revision, &initial), (revision + 1, &first)] {
        assert_eq!(
            case.ok(ACTOR, &[Read], READ_GUIDANCE, &json!({"revision": at}))
                .await,
            *expected
        );
    }
    assert_error(
        &case
            .call(&[Read], READ_GUIDANCE, &json!({"revision": revision + 3}))
            .await,
        "NOT_FOUND",
    );
    assert_eq!(
        other.ok(ACTOR, &[Read], READ_GUIDANCE, &json!({})).await,
        other_initial
    );
    let mut same_body = json!({
        "expected_revision": revision + 1, "body": EDIT, "request_id": "guidance-noop"
    });
    assert_error(
        &case.call(&[Policy], REVISE_GUIDANCE, &same_body).await,
        "REVISION_CONFLICT",
    );
    same_body["expected_revision"] = json!(revision + 2);
    let no_op = case.call(&[Policy], REVISE_GUIDANCE, &same_body).await;
    assert_eq!(success(&no_op), latest);
    assert_eq!(no_op["receipt"]["changed"], false);
    assert_eq!(no_op["receipt"].get("commit_seq"), Some(&Value::Null));
    assert_eq!(case.read(READ_GUIDANCE, &json!({})).await, *latest);
    assert_eq!(case.events().await, events_after);
    assert_ids(&case.list(json!({})).await, &[]);
}

#[tokio::test]
async fn test_cv_011_checks_independent_grants_in_checked_cli() {
    assert_grants(Entry::Cli).await;
}

#[tokio::test]
async fn test_cv_011_checks_independent_grants_in_direct_rust_dispatch() {
    assert_grants(Entry::Direct).await;
}

#[derive(Clone, Copy)]
enum Entry {
    Cli,
    Direct,
}

impl Entry {
    async fn call(
        self,
        case: &VaultCase,
        grants: &[VaultGrant],
        operation: (&str, &str),
        args: &Value,
    ) -> Value {
        match self {
            Self::Cli => case.call(grants, operation.1, args).await,
            Self::Direct => VaultStore::open(&case.vault)
                .unwrap()
                .dispatch(operation.0, args, ACTOR, grants)
                .expect("direct vault dispatch"),
        }
    }
}

async fn assert_grants(entry: Entry) {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let create = ("create_item", CREATE);
    let revise = ("revise_item", REVISE);
    let set_state = ("set_state", STATE);
    let get_receipt = ("get_receipt", RECEIPT);
    for (kind, fields, needed, other, edit_fields, state) in [
        (
            "source",
            source_fields(),
            Policy,
            Work,
            json!({"body": EDIT}),
            "paused",
        ),
        (
            "concern",
            json!({"source_ids": [], "scope": {}}),
            Policy,
            Work,
            json!({"body": EDIT}),
            "paused",
        ),
        (
            "observation",
            json!({}),
            Work,
            Policy,
            json!({"tags": ["reviewed"]}),
            "archived",
        ),
    ] {
        let create_args = creation(kind, &format!("create-{kind}"), fields, json!({}));
        let created = assert_only_grant(entry, &case, create, &create_args, needed, other).await;
        let revise_args = edit(&created, &format!("revise-{kind}"), edit_fields);
        let revised = assert_only_grant(entry, &case, revise, &revise_args, needed, other).await;
        let state_args = transition(&revised, state, &format!("state-{kind}"));
        let updated = assert_only_grant(entry, &case, set_state, &state_args, needed, other).await;
        assert_eq!(updated["item"]["state"], state);
        assert_eq!(updated["item"]["updated_by"], ACTOR);
        let read_args = json!({"item_id": id(&created)});
        for grants in [&[Work][..], &[Policy][..], &[Work, Policy][..]] {
            let denied = entry
                .call(&case, grants, ("get_item", GET), &read_args)
                .await;
            assert_error(&denied, "CAPABILITY_DENIED");
        }
        let read = entry
            .call(&case, &[Read], ("get_item", GET), &read_args)
            .await;
        assert_eq!(success(&read), &updated);
        let link_args = json!({"item_id": id(&created), "direction": "both"});
        let denied = entry
            .call(&case, &[Work, Policy], ("list_links", LINKS), &link_args)
            .await;
        assert_error(&denied, "CAPABILITY_DENIED");
        let links = entry
            .call(&case, &[Read], ("list_links", LINKS), &link_args)
            .await;
        assert_eq!(success(&links)["items"], json!([]));

        let read_receipt = json!({"request_id": create_args["request_id"]});
        for grants in [&[needed][..], &[Read, other][..]] {
            let denied = entry.call(&case, grants, get_receipt, &read_receipt).await;
            assert_error(&denied, "CAPABILITY_DENIED");
        }
        let receipt = entry
            .call(&case, &[Read, needed], get_receipt, &read_receipt)
            .await;
        assert_eq!(success(&receipt)["value"], created);
    }

    for (operation, args) in [
        (("list_items", LIST), json!({})),
        (("read_guidance", READ_GUIDANCE), json!({})),
    ] {
        let denied = entry.call(&case, &[Work, Policy], operation, &args).await;
        assert_error(&denied, "CAPABILITY_DENIED");
        success(&entry.call(&case, &[Read], operation, &args).await);
    }
    let guidance = entry
        .call(&case, &[Read], ("read_guidance", READ_GUIDANCE), &json!({}))
        .await;
    let revised = assert_only_grant(entry, &case, ("revise_guidance", REVISE_GUIDANCE),
        &json!({"expected_revision": success(&guidance)["revision"], "body": BODY, "request_id": "policy-only"}),
        Policy, Work).await;
    assert_eq!(revised["body"], BODY);
}

async fn assert_only_grant(
    entry: Entry,
    case: &VaultCase,
    operation: (&str, &str),
    args: &Value,
    needed: VaultGrant,
    other: VaultGrant,
) -> Value {
    for grants in [&[Read][..], &[other][..], &[Read, other][..]] {
        assert_error(
            &entry.call(case, grants, operation, args).await,
            "CAPABILITY_DENIED",
        );
    }
    let allowed = entry.call(case, &[needed], operation, args).await;
    let value = success(&allowed);
    assert_eq!(allowed["receipt"]["changed"], true);
    assert_eq!(allowed["receipt"]["replayed"], false);
    assert_eq!(allowed["receipt"]["operation"], operation.0);
    assert_eq!(allowed["receipt"]["request_id"], args["request_id"]);
    assert_error(
        &entry.call(case, &[Read, other], operation, args).await,
        "CAPABILITY_DENIED",
    );
    value.clone()
}

#[tokio::test]
async fn test_cv_011_conflicting_cli_writers_and_noop_receipts() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let original = case
        .create(Work, "observation", json!({}), json!({"tags": ["R", "é"]}))
        .await;
    let first = edit(
        &original,
        "writer-first",
        json!({"tags": ["R", "first", "é"]}),
    );
    let second = edit(
        &original,
        "writer-second",
        json!({"tags": ["R", "second", "é"]}),
    );
    // Each call opens its own CLI process and SQLite connection before either is awaited.
    let (one, two) = tokio::join!(
        case.cli(ACTOR, &[Work], REVISE, &first),
        case.cli(ACTOR, &[Work], REVISE, &second)
    );
    let (winner, loser, winning_args, losing_args) = if one["value"]["ok"] == true {
        (&one, &two, &first, &second)
    } else {
        (&two, &one, &second, &first)
    };
    let current = success(&winner["value"]);
    assert_eq!(current["ref"], exact(&original, 2));
    assert_eq!(current["item"]["tags"], winning_args["changes"]["tags"]);
    assert_eq!(current["item"]["body"], BODY);
    assert_eq!(winner["receipts"], json!([winner["value"]["receipt"]]));
    assert_eq!(winner["value"]["receipt"]["changed"], true);
    assert_error(&loser["value"], "REVISION_CONFLICT");
    assert_eq!(
        loser["value"]["error"]["details"]["current_ref"],
        current["ref"]
    );
    assert_eq!(loser["receipts"], json!([]));
    assert_error(
        &case.call(&[Read, Work], RECEIPT, losing_args).await,
        "NOT_FOUND",
    );
    assert_eq!(case.get(id(&original), None).await, *current);
    assert_eq!(
        case.get(id(&original), Some(1)).await,
        item_value(&original)
    );
    assert_error(
        &case
            .call(
                &[Read],
                GET,
                &json!({"item_id": id(&original), "revision": 3}),
            )
            .await,
        "NOT_FOUND",
    );
    let events = case.events().await;
    assert_eq!(events.as_array().unwrap().len(), 2);
    assert_eq!(events[1]["change"], "update");
    assert_eq!(events[1]["revision"], 2);
    assert_eq!(events[1]["seq"], winner["value"]["receipt"]["commit_seq"]);

    let mut tags = current["item"]["tags"].as_array().unwrap().clone();
    tags.reverse();
    tags.push(tags[0].clone());
    let changes = json!({"tags": tags});
    let stale_args = edit(&original, "noop", changes.clone());
    let stale = case.call(&[Work], REVISE, &stale_args).await;
    assert_error(&stale, "REVISION_CONFLICT");
    assert_eq!(stale["error"]["details"]["current_ref"], current["ref"]);

    let args = edit(current, "noop", changes);
    let report = case.execute(ACTOR, &[Work], REVISE, &args, None).await;
    let outcome = report.outcome.expect("checked no-op");
    assert_eq!(success(&outcome), current);
    let [receipt] = report.receipts.as_slice() else {
        panic!(
            "expected one typed no-op receipt, got {:?}",
            report.receipts
        );
    };
    assert_eq!(receipt.request_id, "noop");
    assert_eq!(receipt.operation, "revise_item");
    assert!(!receipt.changed);
    assert!(!receipt.replayed);
    assert_eq!(receipt.commit_seq, None);
    assert_eq!(outcome["receipt"]["changed"], false);
    assert_eq!(outcome["receipt"]["commit_seq"], Value::Null);
    assert_eq!(case.get(id(&original), None).await, *current);
    assert_error(
        &case
            .call(
                &[Read],
                GET,
                &json!({"item_id": id(&original), "revision": 3}),
            )
            .await,
        "NOT_FOUND",
    );
    assert_eq!(case.events().await, events);

    let stored = case.call(&[Read, Work], RECEIPT, &args).await;
    assert_eq!(
        success(&stored),
        &json!({"value": current, "receipt": outcome["receipt"]})
    );
    let replay = case.call(&[Work], REVISE, &args).await;
    assert_replay(&replay, &outcome);
}
