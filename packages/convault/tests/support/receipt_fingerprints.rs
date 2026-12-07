use rusqlite::{Connection, OpenFlags, params, types::Value as SqlValue};

use super::*;

#[tokio::test]
async fn test_cv_014_persists_canonical_fingerprints_and_replays_across_entry_points() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let body = format!("{BODY}{}", "Café e\u{301}\r\n".repeat(2048));
    let args = creation(
        "source",
        "author-source",
        json!({
            "scope": {"nested": {"enabled": true, "tags": ["b", "a", "b"]}, "queue": 1},
            "capability_hints": ["reader", "\n", "\"", "reader"]
        }),
        json!({"body": body, "tags": ["review", "alpha", "review"]}),
    );
    let original = direct(&case, ACTOR, &[Policy], "create_item", &args);
    let source = success(&original);
    assert_eq!(source["item"]["body"], body);
    let revise = edit(
        source,
        "edit-source",
        json!({"body": EDIT, "summary": "Updated"}),
    );
    let revised = case.call(&[Policy], REVISE, &revise).await;
    assert_eq!(success(&revised)["ref"], exact(source, 2));
    assert_eq!(success(&revised)["item"]["body"], EDIT);

    let state = transition(success(&revised), "active", "keep-source-active");
    let noop = direct(&case, ACTOR, &[Policy], "set_state", &state);
    assert_eq!(success(&noop), success(&revised));
    assert_eq!(noop["receipt"]["changed"], false);
    assert_eq!(noop["receipt"].get("commit_seq"), Some(&Value::Null));
    let explicit_state = r#"
ctx.set_state(item_id=args["item_id"], state=args["state"], expected_revision=args["expected_revision"],
              request_id=args["request_id"], note="", replacement_ref=None, revoke_claim=False,
              reconcile=False)
"#;
    assert_replay(&case.call(&[Policy], explicit_state, &state).await, &noop);
    let mut different_note = state.clone();
    different_note["note"] = json!("Keep active during triage");
    assert_error(
        &direct(&case, ACTOR, &[Policy], "set_state", &different_note),
        "IDEMPOTENCY_CONFLICT",
    );

    let guidance = case.read(READ_GUIDANCE, &json!({})).await;
    let revise_guidance = json!({
        "expected_revision": guidance["revision"], "body": BODY, "request_id": "guidance"
    });
    let revised_guidance = case
        .call(&[Policy], REVISE_GUIDANCE, &revise_guidance)
        .await;
    assert_eq!(success(&revised_guidance)["body"], BODY);
    assert_replay(
        &direct(&case, ACTOR, &[Policy], "revise_guidance", &revise_guidance),
        &revised_guidance,
    );

    // Construct the reordered maps inside the guest to bypass the CLI JSON parser's key ordering.
    let reordered = r#"
ctx.create_item(request_id=args["request_id"], title=args["title"], body=args["body"], kind="source",
                fields={"scope": {"queue": 1, "nested": {"tags": ["b", "a", "b"], "enabled": True}},
                        "capability_hints": ["\"", "reader", "\n"]},
                related_to=[], tags=["alpha", "review"], state="active", summary=None, work_key=None)
"#;
    let events = case.events().await;
    let retry = case.cli(ACTOR, &[Policy], reordered, &args).await;
    assert_replay(&retry["value"], &original);
    assert_eq!(retry["receipts"], json!([retry["value"]["receipt"]]));
    assert_eq!(
        success(&case.call(&[Read, Policy], RECEIPT, &args).await),
        &json!({"value": source, "receipt": original["receipt"]}),
    );
    assert_eq!(case.get(id(source), None).await, *success(&revised));

    let mut reordered_array = args.clone();
    reordered_array["fields"]["scope"]["nested"]["tags"] = json!(["a", "b", "b"]);
    assert_error(
        &direct(&case, ACTOR, &[Policy], "create_item", &reordered_array),
        "IDEMPOTENCY_CONFLICT",
    );
    let mut another_operation = revise.clone();
    another_operation["request_id"] = args["request_id"].clone();
    let conflict = case.cli(ACTOR, &[Policy], REVISE, &another_operation).await;
    assert_error(&conflict["value"], "IDEMPOTENCY_CONFLICT");
    assert_eq!(conflict["receipts"], json!([]));
    assert_eq!(case.events().await, events);

    let db = database(&case);
    assert_fingerprint(
        &db,
        ACTOR,
        "author-source",
        "create_item",
        &json!({
            "kind": "source", "title": args["title"], "body": body, "summary": null, "work_key": null,
            "fields": {
                "scope": {"nested": {"enabled": true, "tags": ["b", "a", "b"]}, "queue": 1},
                "capability_hints": ["\"", "\n", "reader"]
            },
            "tags": ["alpha", "review"], "related_to": [], "state": "active"
        }),
    );
    assert_fingerprint(
        &db,
        ACTOR,
        "edit-source",
        "revise_item",
        &json!({
            "item_id": id(source), "expected_revision": 1, "changes": {"body": EDIT, "summary": "Updated"}
        }),
    );
    assert_fingerprint(
        &db,
        ACTOR,
        "keep-source-active",
        "set_state",
        &json!({
            "item_id": id(source), "expected_revision": 2, "state": "active", "note": "",
            "replacement_ref": null, "revoke_claim": false, "reconcile": false
        }),
    );
    assert_fingerprint(
        &db,
        ACTOR,
        "guidance",
        "revise_guidance",
        &json!({
            "expected_revision": guidance["revision"], "body": BODY
        }),
    );
}

fn database(case: &VaultCase) -> Connection {
    Connection::open_with_flags(
        case.vault.join("vault.sqlite3"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap()
}

async fn assert_receipt(case: &VaultCase, actor: &str, grant: VaultGrant, original: &Value) {
    let args = json!({"request_id": original["receipt"]["request_id"]});
    let report = case.cli(actor, &[Read, grant], RECEIPT, &args).await;
    assert_eq!(
        success(&report["value"]),
        &json!({"value": original["value"], "receipt": original["receipt"]}),
    );
    assert_eq!(report["receipts"], json!([]));
}

fn assert_fingerprint(db: &Connection, actor: &str, request: &str, op: &str, arguments: &Value) {
    let mut query = db
        .prepare("SELECT * FROM mutation_receipts WHERE actor = ?1 AND request_id = ?2")
        .unwrap();
    let metadata = query
        .column_names()
        .enumerate()
        .filter(|(_, name)| {
            !matches!(
                *name,
                "actor" | "request_id" | "operation" | "value" | "commit_seq" | "grant"
            )
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let (operation, identity): (String, Vec<SqlValue>) = query
        .query_row(params![actor, request], |row| {
            let identity = metadata
                .iter()
                .map(|index| row.get(*index))
                .collect::<rusqlite::Result<_>>()?;
            Ok((row.get("operation")?, identity))
        })
        .unwrap();
    assert_eq!(operation, op);
    assert!(
        matches!(identity.as_slice(), [SqlValue::Blob(digest)] if digest.len() == 32),
        "{actor}/{request} must retain only a 32-byte BLOB as argument replay metadata"
    );
    let frame = serde_json::to_vec(&(op, arguments)).unwrap();
    assert_eq!(
        identity,
        [SqlValue::Blob(Sha256::digest(frame).to_vec())],
        "{actor}/{request}"
    );
}
