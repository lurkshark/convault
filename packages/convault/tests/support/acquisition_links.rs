use rusqlite::Connection;

use super::*;

const LINK_PAGE: &str = r#"
ctx.list_links(args["item_id"], direction=args["direction"],
               limit=args["limit"], cursor=args["cursor"])
"#;

#[tokio::test]
async fn test_cv_015_traverses_acquisitions_at_their_first_revisions() {
    let case = VaultCase::new();
    let Acquisitions {
        first,
        second,
        authored,
    } = acquisitions(&case);
    let unrelated = create_source(&case, "unrelated-source");
    let first_id = first["source_ref"]["id"].as_str().unwrap();
    let second_id = second["source_ref"]["id"].as_str().unwrap();
    let observation_id = first["target_ref"]["id"].as_str().unwrap();

    for (item_id, direction, expected) in [
        (second_id, "outbound", &[&second][..]),
        (second_id, "inbound", &[]),
        (second_id, "both", &[&second]),
        (first_id, "outbound", &[&first]),
        (first_id, "inbound", &[&authored]),
        (first_id, "both", &[&first, &authored]),
        (observation_id, "outbound", &[&authored]),
        (observation_id, "inbound", &[&first, &second]),
        (observation_id, "both", &[&first, &second, &authored]),
        (id(&unrelated), "both", &[]),
    ] {
        for reader in [LinkReader::Direct, LinkReader::CheckedCli] {
            assert_link_pages(&case, reader, item_id, direction, 50, expected).await;
        }
    }
}

#[tokio::test]
async fn test_cv_015_pages_authored_and_acquisition_links_by_record_count() {
    let case = VaultCase::new();
    let Acquisitions {
        first,
        second,
        authored,
    } = acquisitions(&case);
    let observation_id = first["target_ref"]["id"].as_str().unwrap();
    let expected = [&first, &second, &authored];

    for limit in [1, 2] {
        assert_link_pages(
            &case,
            LinkReader::CheckedCli,
            observation_id,
            "both",
            limit,
            &expected,
        )
        .await;
    }
}

#[tokio::test]
async fn test_cv_015_pages_authored_and_acquisition_links_by_reply_bytes() {
    let case = VaultCase::new();
    // New vaults have short generated IDs. Upgrade a v1 vault with a valid
    // longer ID so exact refs can exhaust the reply budget below the record cap.
    fs::create_dir(&case.vault).unwrap();
    let db = Connection::open(case.vault.join("vault.sqlite3")).unwrap();
    db.execute_batch(
        "PRAGMA application_id = 0x43564c54;
         PRAGMA user_version = 1;
         CREATE TABLE vault_metadata (
             singleton INTEGER PRIMARY KEY, vault_id TEXT NOT NULL, instance_epoch TEXT NOT NULL
         );",
    )
    .unwrap();
    let vault_id = "é".repeat(4096);
    db.execute(
        "INSERT INTO vault_metadata VALUES (1, ?1, 'legacy-epoch')",
        [&vault_id],
    )
    .unwrap();
    drop(db);
    assert_eq!(
        VaultStore::open(&case.vault)
            .unwrap()
            .info()
            .unwrap()
            .vault_id,
        vault_id
    );

    let source = create_source(&case, "source");
    let mut expected = Vec::new();
    for index in 0..36 {
        let key = format!("capture-{index}");
        let capture = capture(&case, &source, &key, &key);
        let observation = success(&capture);
        assert_eq!(observation["created"], true);
        expected.push(edge(
            "source_observation",
            &source["ref"],
            &observation["ref"],
        ));
        expected.push(edge("source_ref", &observation["ref"], &source["ref"]));
    }

    let limit = 200;
    assert!(expected.len() < limit);
    assert!(
        serde_json::to_vec(&expected).unwrap().len() > FixtureLimits::default().max_result_bytes
    );
    let expected = expected.iter().collect::<Vec<_>>();
    assert_link_pages(
        &case,
        LinkReader::Direct,
        id(&source),
        "both",
        limit,
        &expected,
    )
    .await;
}

struct Acquisitions {
    first: Value,
    second: Value,
    authored: Value,
}

fn acquisitions(case: &VaultCase) -> Acquisitions {
    VaultStore::initialize(&case.vault).unwrap();
    let first_source = create_source(case, "first-source");
    let second_source = create_source(case, "second-source");
    let created = capture(case, &first_source, "original-capture", "shared-capture");
    let original = success(&created);
    assert_eq!(original["created"], true);

    // Acquire the existing Observation after both endpoints have reached revision 2.
    let edited_observation = revise(
        case,
        Work,
        original,
        "tag-observation",
        json!({"tags": ["triage"]}),
    );
    let edited_second = revise(
        case,
        Policy,
        &second_source,
        "edit-second-source",
        json!({"body": EDIT}),
    );
    let acquired = capture(case, &edited_second, "second-acquisition", "shared-capture");
    assert_match(&acquired, &edited_observation, "observation_identity");
    assert_eq!(acquired["receipt"]["changed"], true);

    let current_first = revise(
        case,
        Policy,
        &first_source,
        "edit-first-source",
        json!({"body": EDIT}),
    );
    let current_second = revise(
        case,
        Policy,
        &edited_second,
        "edit-second-again",
        json!({"summary": "Updated"}),
    );
    let current_observation = revise(
        case,
        Work,
        &edited_observation,
        "review-observation",
        json!({"tags": ["reviewed"]}),
    );
    for (source, request) in [
        (&current_first, "repeat-first"),
        (&current_second, "repeat-second"),
    ] {
        let repeated = capture(case, source, request, "shared-capture");
        assert_match(&repeated, &current_observation, "observation_identity");
        assert_eq!(repeated["receipt"]["changed"], false);
    }

    Acquisitions {
        first: edge("source_observation", &first_source["ref"], &original["ref"]),
        second: edge(
            "source_observation",
            &edited_second["ref"],
            &edited_observation["ref"],
        ),
        authored: edge(
            "source_ref",
            &current_observation["ref"],
            &first_source["ref"],
        ),
    }
}

fn create_source(case: &VaultCase, request: &str) -> Value {
    let args = creation("source", request, source_fields(), json!({}));
    success(&direct(case, ACTOR, &[Policy], "create_item", &args)).clone()
}

fn capture(case: &VaultCase, source: &Value, request: &str, key: &str) -> Value {
    let args = creation(
        "observation",
        request,
        json!({"source_ref": source["ref"], "capture_key": key}),
        json!({}),
    );
    direct(case, ACTOR, &[Work], "create_item", &args)
}

fn revise(
    case: &VaultCase,
    grant: VaultGrant,
    record: &Value,
    request: &str,
    changes: Value,
) -> Value {
    let args = edit(record, request, changes);
    let revised = direct(case, EDITOR, &[grant], "revise_item", &args);
    let value = success(&revised);
    assert_eq!(
        value["ref"],
        exact(record, record["ref"]["revision"].as_u64().unwrap() + 1)
    );
    value.clone()
}

fn edge(relation: &str, source: &Value, target: &Value) -> Value {
    json!({"relation": relation, "source_ref": source, "target_ref": target})
}

#[derive(Clone, Copy, Debug)]
enum LinkReader {
    Direct,
    CheckedCli,
}

async fn assert_link_pages(
    case: &VaultCase,
    reader: LinkReader,
    item_id: &str,
    direction: &str,
    limit: usize,
    expected: &[&Value],
) {
    let query = format!("{reader:?} {direction} links for {item_id} (limit {limit})");
    let mut cursor = None;
    let mut actual = Vec::new();
    loop {
        let args = json!({
            "item_id": item_id, "direction": direction, "limit": limit, "cursor": cursor,
        });
        let reply = match reader {
            LinkReader::Direct => direct(case, ACTOR, &[Read], "list_links", &args),
            LinkReader::CheckedCli => case.call(&[Read], LINK_PAGE, &args).await,
        };
        let page = success(&reply);
        assert_eq!(reply.get("receipt"), Some(&Value::Null));
        assert!(
            serde_json::to_vec(&reply).unwrap().len() <= FixtureLimits::default().max_result_bytes,
            "{query}: reply exceeds the byte limit"
        );
        let items = page["items"].as_array().expect("list_links items");
        assert!(
            items.len() <= limit,
            "{query}: page exceeds the record limit"
        );
        for link in items {
            let observed = edge(
                link["relation"].as_str().expect("link relation"),
                &link["source_ref"],
                &link["target_ref"],
            );
            assert!(
                expected.contains(&&observed),
                "{query}: unexpected link {:?} from {}@{} to {}@{}",
                link["relation"],
                link["source_ref"]["id"],
                link["source_ref"]["revision"],
                link["target_ref"]["id"],
                link["target_ref"]["revision"]
            );
            assert!(
                !actual.contains(&observed),
                "{query}: repeated a link across the results"
            );
            actual.push(observed);
        }

        let next = page.get("next_cursor").expect("list_links continuation");
        assert_eq!(
            page["truncated"].as_bool(),
            Some(!next.is_null()),
            "{query}"
        );
        if next.is_null() {
            assert_eq!(
                actual.len(),
                expected.len(),
                "{query}: ended before returning all links"
            );
            break;
        }
        let next = next
            .as_str()
            .filter(|next| !next.is_empty())
            .expect("nonempty continuation");
        assert!(
            !items.is_empty(),
            "{query}: continuation page made no progress"
        );
        assert_ne!(
            cursor.as_deref(),
            Some(next),
            "{query}: repeated a continuation"
        );
        assert!(
            actual.len() < expected.len(),
            "{query}: continued after returning all links"
        );
        cursor = Some(next.to_owned());
    }
}
