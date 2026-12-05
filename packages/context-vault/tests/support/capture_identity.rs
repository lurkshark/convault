use super::*;

#[tokio::test]
async fn test_cv_012_distinguishes_external_identity_components_and_unversioned_bodies() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let args = capture("capture", json!({"origin": origin()}));
    let original = case.call(&[Work], CREATE, &args).await;
    let stored = success(&original);
    assert_eq!(stored["created"], true);
    assert_eq!(stored["item"]["fields"]["origin"]["selector"], "whole");

    let mut equivalent = args.clone();
    equivalent["fields"]["origin"]["selector"] = json!("whole");
    equivalent["title"] = json!("A different retrieval title");
    equivalent["fields"]["observed_at"] = json!("2026-12-01T00:00:00Z");
    let reused = case.cli(EDITOR, &[Work], CREATE, &equivalent).await;
    assert_match(&reused["value"], stored, "observation_identity");
    assert_eq!(reused["value"]["receipt"]["changed"], false);
    assert_eq!(
        reused["value"]["receipt"].get("commit_seq"),
        Some(&Value::Null)
    );
    assert_replay(&case.call(&[Work], CREATE, &args).await, &original);

    let mut conflict = equivalent.clone();
    conflict["request_id"] = json!("conflicting-version");
    conflict["body"] = json!(EDIT);
    assert_error(
        &case.cli(EDITOR, &[Read, Policy], CREATE, &conflict).await["value"],
        "CAPABILITY_DENIED",
    );
    assert_conflict(
        &case.cli(EDITOR, &[Work], CREATE, &conflict).await["value"],
        "CAPTURE_CONFLICT",
        &stored["ref"],
    );
    assert_error(
        &case.cli(EDITOR, &[Read, Work], RECEIPT, &conflict).await["value"],
        "NOT_FOUND",
    );

    let mut distinct = vec![id(stored).to_owned()];
    for (field, replacement) in [
        ("service", "other-service"),
        ("namespace", "example/other"),
        ("object_type", "comment"),
        ("external_id", "TEST-43"),
        ("selector", "excerpt:1"),
        ("provider_version", "etag-2"),
    ] {
        let mut changed = conflict.clone();
        changed["request_id"] = json!(format!("new-{field}"));
        changed["fields"]["origin"][field] = json!(replacement);
        let result = case.ok(EDITOR, &[Work], CREATE, &changed).await;
        assert_eq!(result["created"], true, "{field}");
        assert_eq!(result["item"]["fields"]["origin"][field], replacement);
        assert_eq!(result["item"]["body"], EDIT);
        distinct.push(id(&result).into());
    }

    let mut unversioned = args.clone();
    unversioned["request_id"] = json!("unversioned");
    unversioned["fields"]["origin"]
        .as_object_mut()
        .unwrap()
        .remove("provider_version");
    let first = case.ok(ACTOR, &[Work], CREATE, &unversioned).await;
    assert_eq!(first["created"], true);
    distinct.push(id(&first).into());
    let mut again = unversioned.clone();
    again["fields"]["origin"]["selector"] = json!("whole");
    let reused = case.cli(EDITOR, &[Work], CREATE, &again).await;
    assert_match(&reused["value"], &first, "observation_identity");
    again["request_id"] = json!("unversioned-new-bytes");
    again["body"] = json!(EDIT);
    let next = case.ok(EDITOR, &[Work], CREATE, &again).await;
    assert_eq!(next["created"], true);
    assert_eq!(
        next["item"]["fields"]["body_sha256"],
        format!("{:x}", Sha256::digest(EDIT))
    );
    distinct.push(id(&next).into());
    assert_eq!(
        distinct
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        distinct.len()
    );
    let listed = case.list(json!({"kind": "observation"})).await;
    assert_ids(
        &listed,
        &distinct.iter().map(String::as_str).collect::<Vec<_>>(),
    );
}

#[tokio::test]
async fn test_cv_012_uses_a_local_capture_key_only_when_supplied() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let keyed = capture("local", json!({"capture_key": "sensor/read-42"}));
    let original = case.call(&[Work], CREATE, &keyed).await;
    let mut equivalent = keyed.clone();
    equivalent["request_id"] = json!("second-local");
    let match_result = case.cli(EDITOR, &[Work], CREATE, &equivalent).await;
    assert_match(
        &match_result["value"],
        success(&original),
        "observation_identity",
    );
    let mut conflicting = equivalent;
    conflicting["request_id"] = json!("conflicting-local");
    conflicting["body"] = json!(EDIT);
    assert_conflict(
        &case.call(&[Work], CREATE, &conflicting).await,
        "CAPTURE_CONFLICT",
        &success(&original)["ref"],
    );
    conflicting["fields"]["capture_key"] = json!("sensor/read-43");
    let next = case.call(&[Work], CREATE, &conflicting).await;
    assert_eq!(success(&next)["created"], true);
    assert_ne!(success(&next)["ref"], success(&original)["ref"]);

    let unkeyed = capture("ad-hoc", json!({}));
    let first = case.call(&[Work], CREATE, &unkeyed).await;
    let other_actor = case.cli(EDITOR, &[Work], CREATE, &unkeyed).await;
    let mut next_request = unkeyed.clone();
    next_request["request_id"] = json!("ad-hoc-again");
    let same_actor = case.call(&[Work], CREATE, &next_request).await;
    let fresh = [&first, &other_actor["value"], &same_actor].map(success);
    assert!(fresh.iter().all(|value| value["created"] == true));
    assert_ne!(id(fresh[0]), id(fresh[1]));
    assert_ne!(id(fresh[0]), id(fresh[2]));
    assert_ne!(id(fresh[1]), id(fresh[2]));
    assert_replay(&case.call(&[Work], CREATE, &unkeyed).await, &first);
}

#[tokio::test]
async fn test_cv_012_source_discovery_exposes_one_durable_event_per_association() {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    let first = case
        .create(Policy, "source", source_fields(), json!({}))
        .await;
    let second = case
        .create(
            Policy,
            "source",
            source_fields(),
            json!({"title": "A second acquisition recipe"}),
        )
        .await;
    let unrelated = case
        .create(Policy, "source", source_fields(), json!({}))
        .await;
    let original = capture(
        "get-original",
        json!({"origin": origin(), "source_ref": first["ref"]}),
    );
    let created = case.call(&[Work], CREATE, &original).await;
    let observation = success(&created);
    assert_eq!(observation["created"], true);
    let baseline = case.events().await;
    let mut acquire = capture(
        "get-again",
        json!({"origin": origin(), "source_ref": second["ref"], "observed_at": "2026-12-01T00:00:00Z"}),
    );
    acquire["title"] = json!("Different acquisition title");
    let source_filter = |source: &Value| json!({"kind": "observation", "source_id": id(source)});
    assert_ids(&case.list(source_filter(&second)).await, &[]);
    let mut invalid = acquire.clone();
    invalid["fields"]["source_ref"] = exact(&second, 99);
    assert_error(&case.call(&[Work], CREATE, &invalid).await, "NOT_FOUND");
    let mut conflicting = acquire.clone();
    conflicting["fields"]["source_ref"] = unrelated["ref"].clone();
    conflicting["body"] = json!(EDIT);
    assert_conflict(
        &case.call(&[Work], CREATE, &conflicting).await,
        "CAPTURE_CONFLICT",
        &observation["ref"],
    );
    assert_eq!(case.events().await, baseline);

    let acquired = case.cli(EDITOR, &[Work], CREATE, &acquire).await;
    assert_match(&acquired["value"], observation, "observation_identity");
    let events = case.events().await;
    assert_eq!(
        events.as_array().unwrap().len(),
        baseline.as_array().unwrap().len() + 1
    );
    let associations = association_events(&events);
    assert_eq!(associations.len(), 2);
    let discovery = association_for(&associations, id(&second));
    assert_eq!(acquired["value"]["receipt"]["changed"], true);
    assert_eq!(acquired["value"]["receipt"]["commit_seq"], discovery["seq"]);
    let after_seq = &baseline.as_array().unwrap().last().unwrap()["seq"];
    let page = case
        .read(
            "ctx.changes('source-discovery', filters={}, after_seq=args['after_seq'], limit=1)",
            &json!({"after_seq": after_seq}),
        )
        .await;
    assert_eq!(page["items"], json!([discovery]));
    for source in [&first, &second] {
        let event = association_for(&associations, id(source));
        assert_eq!(event["source_ref"], source["ref"]);
        assert_eq!(event["observation_ref"], observation["ref"]);
        assert_ids(&case.list(source_filter(source)).await, &[id(observation)]);
    }
    assert_ids(&case.list(source_filter(&unrelated)).await, &[]);
    assert_error(
        &case
            .call(
                &[Work, Policy],
                LIST,
                &json!({"filters": source_filter(&second)}),
            )
            .await,
        "CAPABILITY_DENIED",
    );
    assert_error(
        &case.call(&[Work, Policy], CHANGES, &Value::Null).await,
        "CAPABILITY_DENIED",
    );

    let revised_source = case
        .ok(
            ACTOR,
            &[Policy],
            REVISE,
            &edit(&second, "revise-source", json!({"body": EDIT})),
        )
        .await;
    let after_source_edit = case.events().await;
    let mut repeat = acquire.clone();
    repeat["request_id"] = json!("third-acquisition");
    repeat["fields"]["source_ref"] = revised_source["ref"].clone();
    let repeated = case.call(&[Work], CREATE, &repeat).await;
    assert_match(&repeated, observation, "observation_identity");
    assert_eq!(repeated["receipt"]["changed"], false);
    assert_eq!(case.events().await, after_source_edit);
    assert_eq!(
        case.get(id(observation), None).await,
        item_value(observation)
    );
    assert_replay(
        &case.cli(EDITOR, &[Work], CREATE, &acquire).await["value"],
        &acquired["value"],
    );
    assert_eq!(case.events().await, after_source_edit);

    let revised = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(
                observation,
                "tag-observation",
                json!({"tags": ["reviewed"]}),
            ),
        )
        .await;
    assert_eq!(revised["ref"], exact(observation, 2));
    assert_eq!(revised["item"]["fields"]["source_ref"], first["ref"]);
    let after_edit = case.events().await;
    assert_eq!(association_events(&after_edit), associations);
    let event = association_for(&association_events(&after_edit), id(&second));
    for (reference, expected) in [
        (&event["source_ref"], &second),
        (&event["observation_ref"], observation),
    ] {
        let historical = case
            .get(
                reference["id"].as_str().unwrap(),
                reference["revision"].as_u64(),
            )
            .await;
        assert_eq!(historical, item_value(expected));
    }
}

fn capture(request_id: &str, fields: Value) -> Value {
    creation("observation", request_id, fields, json!({}))
}

pub(super) fn association_events(events: &Value) -> Vec<&Value> {
    events
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["subject_type"] == "source_observation")
        .collect()
}

fn association_for<'a>(events: &[&'a Value], source_id: &str) -> &'a Value {
    let matched = events
        .iter()
        .copied()
        .filter(|event| event["source_id"] == source_id)
        .collect::<Vec<_>>();
    let [event] = matched.as_slice() else {
        panic!("expected one association for {source_id}, got {events:?}");
    };
    assert!(event["seq"].as_u64().is_some_and(|seq| seq > 0));
    event
}
