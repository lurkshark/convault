use rusqlite::{Connection, params};

use super::*;

const VAULT_ID: &str = "legacy-v3-vault";
const EPOCH: &str = "legacy-v3-epoch";
const ITEM_ID: &str = "obs_v3_capture";
const CREATE_ID: &str = "legacy-create";
const ARCHIVE_ID: &str = "legacy-archive";
const CREATED_AT: &str = "2026-11-30T13:14:15.123Z";
const ARCHIVED_AT: &str = "2026-12-01T01:02:03.456Z";

#[tokio::test]
async fn test_cv_012_applies_capture_identity_to_observations_written_in_schema_three() {
    let case = VaultCase::new();
    let [_, created, archived] = seed_v3(&case.vault);
    let args = creation(
        "observation",
        "capture-v3-again",
        json!({"origin": origin()}),
        json!({}),
    );
    let response = case.cli(EDITOR, &[Work], CREATE, &args).await;
    let capture = success(&response["value"]);
    assert_eq!(capture["created"], false, "{}", response["value"]);
    assert_eq!(capture["matched_by"], "observation_identity");
    assert_eq!(id(capture), ITEM_ID);
    assert_eq!(capture["item"]["body"], BODY);
    assert_eq!(capture["item"]["created_by"], ACTOR);
    assert_eq!(
        case.get(ITEM_ID, Some(1)).await,
        item_value(success(&created))
    );
    assert_eq!(
        case.get(ITEM_ID, None).await,
        item_value(success(&archived))
    );
}

#[tokio::test]
async fn test_cv_010_upgrades_v3_history_events_and_validated_requests() {
    let case = VaultCase::new();
    let [intent, created, archived] = seed_v3(&case.vault);

    // The first independent exec opens the legacy database and applies the upgrade.
    assert_eq!(
        case.get(ITEM_ID, None).await,
        item_value(success(&archived))
    );
    assert_eq!(
        case.get(ITEM_ID, Some(1)).await,
        item_value(success(&created))
    );
    let events = case.events().await;
    assert_eq!(
        events,
        json!([
            {"seq": 1, "subject_type": "item", "kind": "observation", "id": ITEM_ID, "revision": 1, "change": "create"},
            {"seq": 2, "subject_type": "item", "kind": "observation", "id": ITEM_ID, "revision": 2, "change": "state_change"}
        ])
    );
    for (request_id, original) in [(CREATE_ID, &created), (ARCHIVE_ID, &archived)] {
        let stored = case
            .call(&[Read, Work], RECEIPT, &json!({"request_id": request_id}))
            .await;
        assert_eq!(
            success(&stored),
            &json!({"value": original["value"], "receipt": original["receipt"]})
        );
    }

    // V3 normalized selector, state and tags, and accepted syntactically valid
    // related_to IDs without resolving them. Replay must match that original intent.
    let mut retry = intent;
    retry["request_id"] = json!(CREATE_ID);
    retry["tags"] = json!(["zeta", "alpha", "zeta"]);
    retry["fields"]["origin"]
        .as_object_mut()
        .unwrap()
        .remove("selector");
    retry.as_object_mut().unwrap().remove("state");
    let replay = case.call(&[Work], CREATE, &retry).await;
    assert_replay(&replay, &created);

    let archive_args = json!({
        "item_id": ITEM_ID, "expected_revision": 1, "state": "archived", "request_id": ARCHIVE_ID
    });
    assert_replay(&case.call(&[Work], STATE, &archive_args).await, &archived);

    retry["body"] = json!(EDIT);
    assert_error(
        &case.call(&[Work], CREATE, &retry).await,
        "IDEMPOTENCY_CONFLICT",
    );
    assert_eq!(case.events().await, events);
    let info = VaultStore::open(&case.vault).unwrap().info().unwrap();
    assert_eq!(info.vault_id, VAULT_ID);
    assert_eq!(info.instance_epoch, EPOCH);
    assert!(info.schema_version >= 4);
    let fresh = VaultCase::new();
    let fresh_info = VaultStore::initialize(&fresh.vault)
        .unwrap()
        .info()
        .unwrap();
    assert_eq!(fresh_info.schema_version, info.schema_version);

    let revised = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(
                success(&archived),
                "first-v4-edit",
                json!({"tags": ["retained"], "related_to": []}),
            ),
        )
        .await;
    assert_eq!(
        revised["ref"],
        json!({"id": ITEM_ID, "revision": 3, "vault_id": VAULT_ID})
    );
    assert_eq!(revised["item"]["body"], BODY);
    assert_eq!(
        case.get(ITEM_ID, Some(2)).await,
        item_value(success(&archived))
    );
    assert_replay(&case.call(&[Work], STATE, &archive_args).await, &archived);
    let after = case.events().await;
    assert_eq!(after.as_array().unwrap().len(), 3);
    assert_eq!(&after.as_array().unwrap()[..2], events.as_array().unwrap());
    assert!(after[2]["seq"].as_u64().unwrap() > 2);
}

fn seed_v3(vault: &Path) -> [Value; 3] {
    seed_v3_with_tags(vault, &["alpha", "zeta"])
}

pub(super) fn seed_v3_with_tags(vault: &Path, tags: &[&str]) -> [Value; 3] {
    // A golden pre-upgrade fixture. The current public API can only create the newest schema.
    fs::create_dir(vault).unwrap();
    let mut db = Connection::open(vault.join("vault.sqlite3")).unwrap();
    db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
        .unwrap();
    let tx = db.transaction().unwrap();
    tx.execute_batch(include_str!("version_three.sql")).unwrap();
    tx.execute(
        "INSERT INTO vault_metadata VALUES (1, ?1, ?2)",
        params![VAULT_ID, EPOCH],
    )
    .unwrap();

    let mut external = origin();
    external["selector"] = json!("whole");
    let intent = json!({
        "kind": "observation", "state": "active", "title": "Legacy title", "body": BODY,
        "fields": {"origin": external, "observed_at": "2026-11-29T00:00:00Z"},
        "tags": tags, "related_to": ["obs_v3_missing"], "summary": "Legacy preview"
    });
    let mut item = intent.clone();
    item.as_object_mut().unwrap().extend(json!({
        "schema_version": "0.4", "id": ITEM_ID, "vault_id": VAULT_ID, "revision": 1,
        "created_at": CREATED_AT, "updated_at": CREATED_AT, "created_by": ACTOR, "updated_by": ACTOR
    }).as_object().unwrap().clone());
    item["fields"]["body_sha256"] = json!(format!("{:x}", Sha256::digest(BODY)));
    let ref_at = |revision| json!({"id": ITEM_ID, "vault_id": VAULT_ID, "revision": revision});
    let created = json!({
        "item": item, "ref": ref_at(1), "created": true, "matched_by": "new"
    });
    item["state"] = json!("archived");
    item["revision"] = json!(2);
    item["updated_at"] = json!(ARCHIVED_AT);
    let archived = json!({"item": item, "ref": ref_at(2)});
    let archive_intent = json!({"item_id": ITEM_ID, "expected_revision": 1, "state": "archived"});

    let mut envelopes = Vec::new();
    for (rev, request_id, operation, change, arguments, value) in [
        (1, CREATE_ID, "create_item", "create", &intent, &created),
        (
            2,
            ARCHIVE_ID,
            "set_state",
            "state_change",
            &archive_intent,
            &archived,
        ),
    ] {
        tx.execute(
            "INSERT INTO item_history VALUES (?1, ?2, ?3)",
            params![ITEM_ID, rev, value["item"].to_string()],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO item_events VALUES (?1, 'observation', ?2, ?1, ?3)",
            params![rev, ITEM_ID, change],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO mutation_receipts VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                ACTOR,
                request_id,
                operation,
                arguments.to_string(),
                value.to_string(),
                rev
            ],
        )
        .unwrap();
        envelopes.push(json!({"ok": true, "value": value, "receipt": {
            "request_id": request_id, "operation": operation, "replayed": false, "changed": true, "commit_seq": rev
        }}));
    }
    tx.execute("INSERT INTO current_items VALUES (?1, 2)", [ITEM_ID])
        .unwrap();
    tx.commit().unwrap();
    let [create_envelope, archive_envelope] = envelopes.try_into().unwrap();
    [intent, create_envelope, archive_envelope]
}
