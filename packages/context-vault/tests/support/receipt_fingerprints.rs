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
                "capability_hints": ["reader", "\"", "\n"]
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

#[tokio::test]
async fn test_cv_014_migrates_v3_exact_bytes_and_legacy_set_order() {
    let case = VaultCase::new();
    let old_tags = ["\n", "\"", "A"];
    let [intent, created, archived] = version_three::seed_v3_with_tags(&case.vault, &old_tags);
    let source = success(&created);
    assert_eq!(source["item"]["tags"], json!(old_tags));
    let mut retry = intent.clone();
    retry["request_id"] = created["receipt"]["request_id"].clone();
    retry["tags"] = json!(["A", "\n", "\"", "A"]);
    retry["fields"]["origin"]
        .as_object_mut()
        .unwrap()
        .remove("selector");
    retry.as_object_mut().unwrap().remove("state");

    // The first cv exec opens and upgrades v3. Each later call reopens independently.
    assert_receipt(&case, ACTOR, Work, &created).await;
    assert_replay(&case.call(&[Work], CREATE, &retry).await, &created);
    let archive = transition(
        source,
        "archived",
        archived["receipt"]["request_id"].as_str().unwrap(),
    );
    assert_replay(
        &direct(&case, ACTOR, &[Work], "set_state", &archive),
        &archived,
    );
    assert_receipt(&case, ACTOR, Work, &archived).await;
    assert_eq!(case.get(id(source), None).await, *success(&archived));
    assert_eq!(case.get(id(source), Some(1)).await, item_value(source));

    retry["body"] = json!(BODY.replace("\r\n", "\n"));
    let conflict = case.cli(ACTOR, &[Work], CREATE, &retry).await;
    assert_error(&conflict["value"], "IDEMPOTENCY_CONFLICT");
    assert_eq!(conflict["receipts"], json!([]));
    let mut canonical = intent;
    canonical["tags"] = json!(["A", "\"", "\n"]);
    canonical["work_key"] = Value::Null;
    let db = database(&case);
    assert_fingerprint(
        &db,
        ACTOR,
        retry["request_id"].as_str().unwrap(),
        "create_item",
        &canonical,
    );
    assert_fingerprint(
        &db,
        ACTOR,
        archive["request_id"].as_str().unwrap(),
        "set_state",
        &json!({
            "item_id": id(source), "expected_revision": 1, "state": "archived", "note": "",
            "replacement_ref": null, "revoke_claim": false, "reconcile": false
        }),
    );
}

#[tokio::test]
async fn test_cv_014_upgrades_v5_actor_receipts_and_keeps_original_work_intent() {
    let case = vault_at_version_five();
    let first = legacy_receipt(&case, ACTOR, "legacy-plan");
    let second = legacy_receipt(&case, EDITOR, "legacy-plan");
    let edit_receipt = legacy_receipt(&case, ACTOR, "legacy-edit");
    let noop = legacy_receipt(&case, ACTOR, "legacy-noop");
    let guidance = legacy_receipt(&case, EDITOR, "legacy-guidance");
    assert_ne!(success(&first)["ref"], success(&second)["ref"]);
    assert_eq!(success(&edit_receipt)["ref"], exact(success(&first), 2));
    assert_eq!(success(&noop), success(&edit_receipt));
    assert_eq!(noop["receipt"]["changed"], false);
    assert_eq!(noop["receipt"].get("commit_seq"), Some(&Value::Null));

    let mut fingerprints = Vec::new();
    for (actor, original) in [(ACTOR, &first), (EDITOR, &second)] {
        let item = &success(original)["item"];
        let args = creation(
            "goal",
            "legacy-plan",
            json!({"basis": [], "concern_refs": []}),
            json!({"title": format!("Plan by {actor}"), "work_key": item["work_key"]}),
        );
        assert_receipt(&case, actor, Work, original).await;
        assert_replay(
            &case.cli(actor, &[Work], CREATE, &args).await["value"],
            original,
        );
        let mut distinct = args.clone();
        distinct["title"] = json!("Different plan");
        assert_error(
            &direct(&case, actor, &[Work], "create_item", &distinct),
            "IDEMPOTENCY_CONFLICT",
        );

        if actor == ACTOR {
            // A new request for the same original work intent returns the current Goal.
            let mut reuse = args.clone();
            reuse["request_id"] = json!("fresh-planning");
            let result = case.cli(actor, &[Work], CREATE, &reuse).await;
            assert_match(&result["value"], success(&edit_receipt), "work_key");
        }
        let mut canonical = args;
        canonical.as_object_mut().unwrap().remove("request_id");
        canonical["state"] = json!("active");
        canonical["tags"] = json!([]);
        canonical["related_to"] = json!([]);
        canonical["summary"] = Value::Null;
        fingerprints.push((actor, canonical));
    }

    assert_receipt(&case, ACTOR, Work, &edit_receipt).await;
    assert_receipt(&case, ACTOR, Work, &noop).await;
    let original = success(&first);
    let revise = edit(original, "legacy-edit", json!({"body": EDIT}));
    assert_replay(&case.call(&[Work], REVISE, &revise).await, &edit_receipt);
    let state = transition(success(&edit_receipt), "active", "legacy-noop");
    assert_replay(&case.call(&[Work], STATE, &state).await, &noop);
    let guidance_args =
        json!({"request_id": "legacy-guidance", "expected_revision": 1, "body": BODY});
    assert_error(
        &case
            .cli(EDITOR, &[Read, Work], RECEIPT, &guidance_args)
            .await["value"],
        "CAPABILITY_DENIED",
    );
    assert_receipt(&case, EDITOR, Policy, &guidance).await;
    assert_replay(
        &direct(&case, EDITOR, &[Policy], "revise_guidance", &guidance_args),
        &guidance,
    );
    let db = database(&case);
    for (actor, canonical) in fingerprints {
        assert_fingerprint(&db, actor, "legacy-plan", "create_item", &canonical);
    }
    assert_fingerprint(
        &db,
        ACTOR,
        "legacy-edit",
        "revise_item",
        &json!({
            "item_id": id(original), "expected_revision": 1, "changes": {"body": EDIT}
        }),
    );
    assert_fingerprint(
        &db,
        ACTOR,
        "legacy-noop",
        "set_state",
        &json!({
            "item_id": id(original), "expected_revision": 2, "state": "active", "note": "",
            "replacement_ref": null, "revoke_claim": false, "reconcile": false
        }),
    );
    assert_fingerprint(
        &db,
        EDITOR,
        "legacy-guidance",
        "revise_guidance",
        &json!({"expected_revision": 1, "body": BODY}),
    );
}

#[tokio::test]
async fn test_cv_014_failed_receipt_migration_rolls_back_schema_and_data() {
    let case = vault_at_version_five();
    let db = Connection::open(case.vault.join("vault.sqlite3")).unwrap();
    let original = legacy_receipt(&case, EDITOR, "legacy-plan");
    // Fault at the SQLite boundary. A public operation cannot store a malformed argument document.
    let original_args: String = db.query_row(
        "SELECT arguments FROM mutation_receipts WHERE actor = ?1 AND request_id = 'legacy-plan'",
        [EDITOR],
        |row| row.get(0),
    ).unwrap();
    db.execute(
        "UPDATE mutation_receipts SET arguments = '[' WHERE actor = ?1 AND request_id = 'legacy-plan'",
        [EDITOR],
    ).unwrap();
    let before = schema_and_receipts(&db);
    drop(db);
    let failed = case
        .execution(
            EDITOR,
            &[Read, Work],
            RECEIPT,
            &json!({"request_id": "legacy-plan"}),
        )
        .await;
    assert_eq!(failed["status"], "failed", "{failed}");
    assert_eq!(failed["receipts"], json!([]));

    let db = Connection::open(case.vault.join("vault.sqlite3")).unwrap();
    assert_eq!(schema_and_receipts(&db), before);
    db.execute(
        "UPDATE mutation_receipts SET arguments = ?1 WHERE actor = ?2 AND request_id = 'legacy-plan'",
        params![original_args, EDITOR],
    ).unwrap();
    drop(db);
    assert_receipt(&case, EDITOR, Work, &original).await;
}

fn database(case: &VaultCase) -> Connection {
    Connection::open_with_flags(
        case.vault.join("vault.sqlite3"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap()
}

fn vault_at_version_five() -> VaultCase {
    let case = VaultCase::new();
    fs::create_dir(&case.vault).unwrap();
    let db = Connection::open(case.vault.join("vault.sqlite3")).unwrap();
    db.execute_batch(include_str!("receipts_schema_five.sql"))
        .unwrap();
    case
}

fn legacy_receipt(case: &VaultCase, actor: &str, request_id: &str) -> Value {
    database(case).query_row(
        "SELECT operation, value, commit_seq FROM mutation_receipts WHERE actor = ?1 AND request_id = ?2",
        params![actor, request_id],
        |row| {
            let sequence: Option<i64> = row.get(2)?;
            let value: Value = serde_json::from_str(row.get_ref(1)?.as_str()?).unwrap();
            Ok(json!({"ok": true, "value": value, "receipt": {
                "request_id": request_id, "operation": row.get::<_, String>(0)?,
                "replayed": false, "changed": sequence.is_some(), "commit_seq": sequence
            }}))
        },
    ).unwrap()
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

fn schema_and_receipts(db: &Connection) -> (i64, Vec<Option<String>>, Vec<String>) {
    let version = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    let schema = db
        .prepare("SELECT sql FROM sqlite_schema ORDER BY name")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let rows = db.prepare(
        "SELECT json_array(actor, request_id, operation, arguments, value, commit_seq, grant, legacy)
         FROM mutation_receipts ORDER BY actor, request_id",
    ).unwrap().query_map([], |row| row.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
    (version, schema, rows)
}
