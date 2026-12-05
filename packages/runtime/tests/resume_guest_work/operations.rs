use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use runtime::CommitStatus;
use vault::{
    AttemptOutcome, Changes, ClaimNextTask, CommitReceipt, IngestTrigger, ListItems, Mode,
    ReadItem, RecordKind, RecordTriage, TriageDisposition, Vault,
};

use super::*;

#[test]
fn test_run_005_lease_replay_and_late_evidence_use_the_bound_actor() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let other = root.vault("other");
    let work = selected.session(ACTOR, Mode::Work);
    let competitor = selected.session("worker:replacement", Mode::Work);
    let reader = selected.session("viewer", Mode::Read);
    let planned = task(&work, &goal(&work));
    let foreign_work = other.session(ACTOR, Mode::Work);
    let foreign_task = task(&foreign_work, &goal(&foreign_work));
    let claim_request = ClaimNextTask {
        capabilities: None,
        lease_seconds: 60,
        request_id: "claim".into(),
    };
    let initial = work
        .claim_next_task_with_clock(claim_request.clone(), &|| {
            UNIX_EPOCH + Duration::from_secs(1_700_000_000)
        })
        .unwrap()
        .unwrap();
    let foreign_claim = foreign_work
        .claim_next_task(claim_request)
        .unwrap()
        .unwrap();
    assert_eq!(foreign_claim.task.id, foreign_task.id);
    let mut runtime = Runtime::new().unwrap();
    let args = json!({
        "task": planned.id, "attempt": initial.claim.attempt_id, "token": initial.claim.token,
        "observation": capture_fields("late-trace"), "vault": root.0.join("other"),
        "actor": "worker:replacement", "mode": "policy",
    });

    let renew = r#"
import context
context.renew_claim(args['task'], args['token'], lease_seconds=120, request_id='renew')
"#;
    let expired =
        run(&mut runtime, &work, renew, args.clone()).expect_err("expired original token");
    assert_eq!(expired.code, "LEASE_EXPIRED");
    assert_eq!(expired.details["task_id"], planned.id);
    assert!(work.get_request_receipt("renew").unwrap().is_none());

    let replaced = run(
        &mut runtime,
        &competitor,
        r#"
import context
acquired = context.claim_next_task(lease_seconds=60, request_id='replacement')
{'claim': acquired, 'replayed': context.was_replayed()}
"#,
        json!({}),
    )
    .expect("claim expired work through Monty")
    .value;
    let replacement = &replaced["claim"];
    assert_eq!(replaced["replayed"], false);
    assert_eq!(
        replacement["previous_attempts"][0]["id"],
        initial.claim.attempt_id
    );
    assert_eq!(replacement["previous_attempts"][0]["outcome"], "expired");
    assert_eq!(replacement["task"]["updated_by"], "worker:replacement");
    let expected_live = competitor.read_live_claim(&planned.id).unwrap().unwrap();

    let feed_before_renewal = reader.changes(Changes::default()).unwrap();
    let mut replacement_args = args.clone();
    replacement_args["token"] = replacement["claim"]["token"].clone();
    let renewed = run(&mut runtime, &competitor, renew, replacement_args.clone())
        .expect("current owner renews")
        .value;
    assert_eq!(renewed["attempt_id"], expected_live.attempt_id);
    assert_eq!(renewed["owner"], expected_live.owner);
    assert_ne!(renewed["expires_at"], expected_live.expires_at);
    assert_eq!(
        reader.changes(Changes::default()).unwrap(),
        feed_before_renewal
    );

    let late = r#"
import context
context.report_attempt_evidence(args['task'], args['attempt'],
                                observation=args['observation'], request_id='report')
"#;
    let denied = run(&mut runtime, &competitor, late, args.clone())
        .expect_err("another worker owns the old attempt");
    assert_eq!(denied.code, "CLAIM_REPLACED");
    assert_eq!(denied.details["task_id"], planned.id);
    assert!(competitor.get_request_receipt("report").unwrap().is_none());
    let report = run(&mut runtime, &work, late, args.clone())
        .expect("record late evidence")
        .value;
    assert_eq!(report["late"], true);
    assert_eq!(report["observation"]["created_by"], ACTOR);
    let attempts = reader.list_task_attempts(&planned.id).unwrap();
    let old = attempts
        .iter()
        .find(|attempt| attempt.id == initial.claim.attempt_id)
        .unwrap();
    assert_eq!(old.outcome, Some(AttemptOutcome::Expired));
    assert!(old.links.iter().any(|link| {
        link.relation == "late_evidence" && report["observation"]["id"] == link.target_id
    }));

    let replay = run(
        &mut runtime,
        &work,
        r#"
import context
before = context.was_replayed()
original = context.claim_next_task(lease_seconds=60, request_id='claim')
replayed = context.was_replayed()
{'original': original, 'before': before, 'replayed': replayed,
 'receipt': context.get_receipt('claim'), 'live': context.read_live_claim(task_id=args['task'])}
"#,
        args,
    )
    .expect("recover the original claim beside current ownership")
    .value;
    assert!(replay["before"].is_null());
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["original"], replay["receipt"]["result"]);
    assert_eq!(replay["receipt"]["actor"], ACTOR);
    assert_eq!(replay["original"]["task"]["id"], planned.id);
    assert_eq!(replay["original"]["claim"], json!(initial.claim));
    assert_eq!(
        replay["original"]["task"]["revision"],
        initial.task.revision
    );
    assert_eq!(replay["live"], renewed);
    assert!(replay["live"].get("token").is_none());
    assert!(replay["live"].get("token_hash").is_none());
    assert_eq!(foreign_work.get_request_receipt("report").unwrap(), None);

    let released = run(
        &mut runtime,
        &competitor,
        r#"
import context
released = context.release_claim(args['task'], claim_token=args['token'],
    next_state='blocked', reason='Waiting for the fixture', request_id='release')
{'item': released['item'], 'live': context.read_live_claim(args['task']),
 'reason': context.read_state_reason(args['task'], released['item']['revision'])}
"#,
        replacement_args,
    )
    .expect("release the current owner's claim")
    .value;
    assert_eq!(released["item"]["state"], "blocked");
    assert_eq!(released["reason"], "Waiting for the fixture");
    assert!(released["live"].is_null());

    let replanned = run(
        &mut runtime,
        &work,
        r#"
import context
ready = context.set_task_state(args['task'], expected_revision=args['revision'],
    state='ready', reason='Fixture is ready', request_id='unblock')['item']
acquired = context.claim_next_task(request_id='claim-after-release')
cancelled = context.set_task_state(args['task'], expected_revision=acquired['task']['revision'],
    state='cancelled', reason='The follow-up is no longer needed', revoke_claim=True,
    request_id='revoke')['item']
{'ready': ready, 'claim': acquired, 'cancelled': cancelled,
 'live': context.read_live_claim(args['task'])}
"#,
        json!({"task": planned.id, "revision": released["item"]["revision"]}),
    )
    .expect("replan a blocked task and explicitly revoke its later claim")
    .value;
    assert_eq!(replanned["ready"]["state"], "ready");
    assert_eq!(replanned["cancelled"]["state"], "cancelled");
    assert!(replanned["live"].is_null());
    let attempts = reader.list_task_attempts(&planned.id).unwrap();
    let latest = attempts
        .iter()
        .find(|attempt| replanned["claim"]["claim"]["attempt_id"] == attempt.id)
        .unwrap();
    assert_eq!(latest.outcome, Some(AttemptOutcome::Revoked));
}

#[test]
fn test_run_005_assessment_and_observation_history_preserve_pins_and_review_signals() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let work = selected.session(ACTOR, Mode::Work);
    let read = selected.session("viewer", Mode::Read);
    let basis = work.add_observation(capture("basis")).unwrap().item;
    let second_basis = work.add_observation(capture("second-basis")).unwrap().item;
    let mut runtime = Runtime::new().unwrap();
    let setup = run(&mut runtime, &work, r#"
import context
basis = args['basis']
original = context.create_assessment(title='Retry hypothesis', body='One retry',
    conclusion='The gateway retried', basis=[basis], request_id='original')['item']
replacement = context.create_assessment(title='Revised hypothesis', body='Two retries',
    conclusion='The client also retried', basis=[basis], request_id='replacement')['item']
updated = context.update_item(original['id'], expected_revision=original['revision'],
    patch={'basis': [args['alternate']]}, request_id='replace-basis')['item']
archived = context.set_observation_state(basis['item_id'], expected_revision=basis['revision'],
    state='archived', request_id='archive')['item']
linked = context.link_items(updated['id'], 'based_on', basis['item_id'],
    expected_revision=updated['revision'], target_revision=basis['revision'], request_id='link')['item']
{'original': original, 'replacement': replacement, 'linked': linked, 'archived': archived}
"#, json!({
        "basis": {"item_id": basis.id, "revision": basis.revision},
        "alternate": {"item_id": second_basis.id, "revision": second_basis.revision},
    })).expect("change basis and archive pinned evidence through guest signatures").value;
    let original = &setup["original"];
    let linked = &setup["linked"];
    let replacement = &setup["replacement"];
    assert_eq!(setup["archived"]["state"], "archived");
    assert_eq!(
        setup["archived"]["content_revision"],
        basis.content_revision
    );
    assert_eq!(linked["links"].as_array().unwrap().len(), 2);
    let args = json!({
        "item": linked["id"], "revision": linked["revision"],
        "replacement": replacement["id"], "replacement_revision": replacement["revision"],
    });
    let transition = r#"
import context
context.set_assessment_state(args['item'], expected_revision=args['revision'],
    state='superseded', reason='The second reproduction isolates client retries',
    replacement_id=args['replacement'], expected_replacement_revision=args['replacement_revision'],
    request_id='supersede')
"#;
    let denied = run(&mut runtime, &read, transition, args.clone())
        .expect_err("read-only caller cannot supersede");
    assert_eq!(denied.code, "CAPABILITY_DENIED");
    assert_eq!(denied.details["operation"], "set_assessment_state");
    let mut stale = args.clone();
    stale["replacement_revision"] = json!(replacement["revision"].as_u64().unwrap() + 1);
    let conflict = run(&mut runtime, &work, transition, stale.clone())
        .expect_err("stale replacement revision");
    assert_eq!(conflict.code, "REVISION_CONFLICT");
    assert_eq!(conflict.details["item_id"], replacement["id"]);
    assert_eq!(
        conflict.details["expected_revision"],
        stale["replacement_revision"]
    );
    assert_eq!(
        conflict.details["current_revision"],
        replacement["revision"]
    );
    assert!(work.get_request_receipt("supersede").unwrap().is_none());

    let retired = run(&mut runtime, &work, transition, args.clone())
        .unwrap()
        .value;
    assert_eq!(retired["item"]["state"], "superseded");
    assert!(retired["replacement"]["links"].as_array().unwrap().contains(&json!({
        "relation": "supersedes", "target_id": linked["id"], "target_revision": retired["item"]["revision"]
    })));
    let recovered = run(
        &mut runtime,
        &work,
        r#"
import context
first = context.list_revisions(args['item'], limit=1)
second = context.list_revisions(item_id=args['item'], cursor=first['next_cursor'], limit=20)
{'first': first, 'second': second, 'receipt': context.get_receipt('supersede'),
 'reason': context.read_state_reason(args['item']),
 'original': context.read_item(args['item'], revision=1),
 'brief': context.get_assessment_context(args['replacement'])}
"#,
        args.clone(),
    )
    .expect("read pinned history and direct-basis review through the runtime")
    .value;
    assert_eq!(
        recovered["first"]["items"][0]["revision"],
        retired["item"]["revision"]
    );
    assert_eq!(recovered["first"]["has_more"], true);
    assert_eq!(
        recovered["second"]["items"][0]["revision"],
        linked["revision"]
    );
    assert_eq!(
        recovered["second"]["items"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["revision"],
        original["revision"]
    );
    assert_eq!(recovered["original"], *original);
    assert_eq!(recovered["receipt"]["result"], retired);
    assert_eq!(
        recovered["reason"],
        "The second reproduction isolates client retries"
    );
    let basis_entry = &recovered["brief"]["basis"][0];
    assert_eq!(basis_entry["record"], json!(basis));
    assert_eq!(basis_entry["review"], json!({"state": "archived"}));
    let retracted = run(
        &mut runtime,
        &work,
        r#"
import context
retracted = context.set_assessment_state(args['assessment_id'],
    expected_revision=args['assessment_revision'], state='retracted',
    reason='Further testing contradicted the hypothesis', request_id='retract')['item']
restored = context.set_observation_state(args['basis_id'],
    expected_revision=args['archived_revision'], state='recorded', request_id='restore')['item']
{'assessment': retracted, 'basis': restored, 'receipt': context.get_receipt('supersede')}
"#,
        json!({
            "assessment_id": retired["replacement"]["id"],
            "assessment_revision": retired["replacement"]["revision"],
            "basis_id": basis.id,
            "archived_revision": setup["archived"]["revision"],
        }),
    )
    .expect("retract the successor and restore the evidence")
    .value;
    assert_eq!(retracted["assessment"]["state"], "retracted");
    assert_eq!(retracted["basis"]["state"], "recorded");
    assert_eq!(
        retracted["basis"]["content_revision"],
        basis.content_revision
    );
    assert_eq!(retracted["receipt"]["result"], retired);
    assert_eq!(
        run(&mut runtime, &work, transition, args).unwrap().value,
        retired
    );
}

#[test]
fn test_run_005_completion_batch_is_atomic_and_its_replay_is_pinned() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let work = selected.session(ACTOR, Mode::Work);
    let reader = selected.session(ACTOR, Mode::Read);
    let planned = task(&work, &goal(&work));
    let claim = work
        .claim_next_task(ClaimNextTask {
            capabilities: None,
            lease_seconds: 600,
            request_id: "seed-claim".into(),
        })
        .unwrap()
        .unwrap();
    let fixture = Path::new("../../handoff/examples/complete_with_evidence.json");
    let mut envelope: Value = serde_json::from_slice(&std::fs::read(fixture).unwrap()).unwrap();
    envelope["commands"][1]["args"]["task_id"] = json!(planned.id);
    envelope["commands"][1]["args"]["claim_token"] = json!("stale");
    let source = r#"
import context
context.apply_batch(args['commands'], request_id=args['request_id'])
"#;
    let before = reader.changes(Changes::default()).unwrap();
    let owner = reader.read_live_claim(&planned.id).unwrap();
    let mut runtime = Runtime::new().unwrap();
    let failed =
        runtime.execute_with_receipts(&work, source, object(envelope.clone()), Limits::default());
    assert_eq!(failed.commit_status, CommitStatus::None);
    assert!(failed.receipts.is_empty());
    let failed = failed
        .result
        .expect_err("the stale token aborts the whole guest batch");
    assert_eq!(failed.code, "CLAIM_REPLACED");
    assert_eq!(failed.details["task_id"], planned.id);
    assert_eq!(reader.changes(Changes::default()).unwrap(), before);
    assert_eq!(reader.read_live_claim(&planned.id).unwrap(), owner);
    let key = envelope["request_id"].as_str().unwrap().to_owned();
    assert!(reader.get_request_receipt(&key).unwrap().is_none());
    assert!(
        reader
            .list_items(ListItems {
                kind: Some(RecordKind::Observation),
                ..ListItems::default()
            })
            .unwrap()
            .items
            .is_empty()
    );

    envelope["commands"][1]["args"]["claim_token"] = json!(claim.claim.token);
    let completed =
        runtime.execute_with_receipts(&work, source, object(envelope.clone()), Limits::default());
    let reference = CommitReceipt {
        operation: "apply_batch",
        request_id: key.clone(),
        replayed: false,
    };
    let batch = completed.result.expect("commit the completion batch").value;
    assert_eq!(completed.commit_status, CommitStatus::Committed);
    assert_eq!(completed.receipts, [reference.clone()]);
    assert_eq!(batch["results"].as_array().unwrap().len(), 2);
    assert_eq!(batch["aliases"]["evidence"], batch["results"][0]);
    assert_eq!(batch["aliases"]["completion"], batch["results"][1]);
    let evidence = &batch["results"][0]["item"];
    assert_eq!(evidence["created_by"], ACTOR);
    let done = &batch["results"][1]["task"];
    assert_eq!(done["state"], "done");
    assert!(done["links"].as_array().unwrap().contains(&json!({
        "relation": "evidenced_by", "target_id": evidence["id"], "target_revision": evidence["revision"]
    })));
    let execution = reader
        .read_task_execution(ReadItem {
            item_id: planned.id.clone(),
            revision: None,
        })
        .unwrap();
    assert_eq!(
        json!(execution.result),
        envelope["commands"][1]["args"]["result"]
    );
    assert!(reader.read_live_claim(&planned.id).unwrap().is_none());
    work.set_observation_state(vault::SetObservationState {
        item_id: evidence["id"].as_str().unwrap().into(),
        expected_revision: evidence["revision"].as_u64().unwrap(),
        state: vault::ObservationState::Archived,
        request_id: "archive-batch-evidence".into(),
    })
    .unwrap();
    let reopened = Vault::open(&root.0.join("selected")).unwrap();
    let mut fresh = Runtime::new().unwrap();
    let replay = fresh.execute_with_receipts(
        &reopened.session(ACTOR, Mode::Work),
        source,
        object(envelope),
        Limits::default(),
    );
    assert_eq!(replay.result.unwrap().value, batch);
    assert_eq!(replay.commit_status, CommitStatus::Committed);
    assert_eq!(
        replay.receipts,
        [CommitReceipt {
            replayed: true,
            ..reference
        }]
    );
    let receipt = run(
        &mut fresh,
        &reopened.session(ACTOR, Mode::Read),
        "import context\ncontext.get_receipt(args['key'])",
        json!({"key": key}),
    )
    .unwrap()
    .value;
    assert_eq!(receipt["result"], batch);
}

#[test]
fn test_run_005_filtered_changes_resume_from_an_explicit_checkpoint() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let competing = root.vault("competing");
    let work = selected.session(ACTOR, Mode::Work);
    let read = selected.session(ACTOR, Mode::Read);
    let foreign = competing.session(ACTOR, Mode::Work);
    let start = read.changes(Changes::default()).unwrap().through;
    let foreign_position = foreign.changes(Changes::default()).unwrap().through;
    goal(&work);
    let first = work.add_observation(capture("first")).unwrap().item;
    let second = work.add_observation(capture("second")).unwrap().item;
    let mut runtime = Runtime::new().unwrap();

    let empty = run(
        &mut runtime,
        &read,
        r#"
import context
context.changes(after=args['start'], kinds=['observation'], limit=1)
"#,
        json!({"start": start}),
    )
    .unwrap()
    .value;
    assert_eq!(empty["changes"], json!([]));
    assert_eq!(empty["has_more"], true);
    assert_ne!(empty["next_cursor"], start);
    let later = work.add_observation(capture("later")).unwrap().item;
    let pages = run(&mut runtime, &read, r#"
import context
first = context.changes(after=args['after'], through=args['through'], kinds=['observation'], limit=1)
second = context.changes(after=first['next_cursor'], through=first['through'], kinds=['observation'], limit=1)
{'first': first, 'second': second, 'checkpoint': context.get_consumer_checkpoint('planner')}
"#, json!({"after": empty["next_cursor"], "through": empty["through"]})).expect("walk the fixed window without acknowledging").value;
    assert_eq!(pages["first"]["changes"][0]["item_id"], first.id);
    assert_eq!(pages["second"]["changes"][0]["item_id"], second.id);
    assert_eq!(pages["second"]["next_cursor"], empty["through"]);
    assert_eq!(pages["second"]["has_more"], false);
    assert!(pages["checkpoint"].is_null());

    let ack = r#"
import context
context.checkpoint_consumer('planner', cursor=args['cursor'], expected_cursor=None, request_id=args['key'])
"#;
    let position = &pages["second"]["next_cursor"];
    let args = json!({"cursor": position, "key": "ack"});
    let denied = run(&mut runtime, &read, ack, args.clone())
        .expect_err("read-only calls cannot acknowledge");
    assert_eq!(denied.code, "CAPABILITY_DENIED");
    assert_eq!(denied.details["operation"], "checkpoint_consumer");
    let invalid = run(
        &mut runtime,
        &work,
        ack,
        json!({"cursor": foreign_position, "key": "foreign"}),
    )
    .expect_err("a different vault's checkpoint cursor is invalid");
    assert_eq!(invalid.code, "VALIDATION_ERROR");
    assert_eq!(invalid.details["field"], "cursor");
    let before_ack = read.changes(Changes::default()).unwrap();
    assert_eq!(
        run(&mut runtime, &work, ack, args).unwrap().value["cursor"],
        *position
    );

    let reopened = Vault::open(&root.0.join("selected")).unwrap();
    let new_reader = reopened.session("planner:next-invocation", Mode::Read);
    let mut fresh = Runtime::new().unwrap();
    let resume = run(
        &mut fresh,
        &new_reader,
        r#"
import context
cursor = context.get_consumer_checkpoint(consumer_id='planner')
{'cursor': cursor, 'page': context.changes(after=cursor, kinds=['observation'])}
"#,
        json!({}),
    )
    .unwrap()
    .value;
    assert_eq!(resume["cursor"], *position);
    assert_eq!(
        resume["page"]["changes"],
        json!([{"item_id": later.id, "revision": later.revision, "kind": "observation"}])
    );
    assert_eq!(before_ack, new_reader.changes(Changes::default()).unwrap());
    assert_eq!(foreign.get_consumer_checkpoint("planner").unwrap(), None);

    let expected =
        json!({"consumer_id": "planner", "expected_cursor": null, "current_cursor": position});
    let stale = json!({"cursor": resume["page"]["next_cursor"], "key": "stale-ack"});
    let error = run(&mut fresh, &work, ack, stale.clone())
        .expect_err("stale acknowledgement is a domain failure");
    assert_eq!(error.code, "CHECKPOINT_CONFLICT");
    assert_eq!(json!(error.details), expected);
    let caught = run(
        &mut fresh,
        &work,
        r#"
import context
try:
    context.checkpoint_consumer('planner', cursor=args['cursor'], expected_cursor=None,
                                request_id=args['key'])
except RuntimeError as exc:
    diagnostic = str(exc)
diagnostic
"#,
        stale,
    )
    .unwrap()
    .value;
    let diagnostic: Value = serde_json::from_str(caught.as_str().unwrap()).unwrap();
    assert_eq!(diagnostic["code"], error.code);
    assert_eq!(diagnostic["details"], expected);
    assert!(
        diagnostic["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty())
    );
    assert!(work.get_request_receipt("stale-ack").unwrap().is_none());
}

#[test]
fn test_run_005_deferred_review_pagination_keeps_the_first_cutoff() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let other = root.vault("other");
    let work = selected.session(ACTOR, Mode::Work);
    let make_deferred = |key: &str, due: &str| {
        let ingested: IngestTrigger = serde_json::from_value({
            let mut fields = capture_fields(key);
            fields["episode_key"] = json!(key);
            fields["request_id"] = json!(key);
            fields
        })
        .unwrap();
        let seed = work.ingest_trigger(ingested).unwrap();
        work.record_triage(RecordTriage {
            trigger_id: seed.trigger.id,
            expected_revision: seed.trigger.revision,
            disposition: TriageDisposition::Deferred,
            reviewed_observation_ids: vec![seed.observation.id],
            rationale: "Wait for the retry window to close".into(),
            goal_ids: None,
            review_after: Some(due.into()),
            request_id: format!("{key}-triage"),
        })
        .unwrap()
        .item
    };
    let first = make_deferred("first-due", "2000-01-01T00:00:00Z");
    let second = make_deferred("second-due", "2000-01-01T00:00:01Z");
    let later = make_deferred("later-due", "2000-01-01T00:00:02Z");
    let read = selected.session("planner", Mode::Read);
    let mut runtime = Runtime::new().unwrap();
    let first_page = run(
        &mut runtime,
        &read,
        r#"
import context
context.list_deferred_triggers(due_at='2000-01-01T00:00:01Z', limit=1)
"#,
        json!({}),
    )
    .expect("read due reviews through an inclusive cutoff")
    .value;
    let next = r#"
import context
context.list_deferred_triggers(cursor=args['cursor'], limit=20)
"#;
    let args = json!({"cursor": first_page["next_cursor"]});
    let remaining = run(&mut runtime, &read, next, args.clone())
        .expect("the next invocation uses the cursor's original cutoff")
        .value;
    assert_eq!(first_page["has_more"], true);
    assert_eq!(remaining["has_more"], false);
    let mut ids = [&first_page, &remaining]
        .into_iter()
        .flat_map(|page| page["items"].as_array().unwrap())
        .map(|entry| entry["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    ids.sort_unstable();
    let mut expected = [first.id.as_str(), second.id.as_str()];
    expected.sort_unstable();
    assert_eq!(ids, expected);
    let wider = run(
        &mut runtime,
        &read,
        "import context\ncontext.list_deferred_triggers(due_at='2000-01-01T00:00:02Z')",
        json!({}),
    )
    .unwrap()
    .value;
    assert!(
        wider["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["id"] == later.id)
    );
    let error = run(
        &mut runtime,
        &other.session("planner", Mode::Read),
        next,
        args,
    )
    .expect_err("a review cursor is bound to its selected vault");
    assert_eq!(error.code, "VALIDATION_ERROR");
    assert_eq!(error.details["field"], "cursor");
}
