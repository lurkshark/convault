use runtime::{CommitStatus, ResolvedProcedure};
use vault::{CommitReceipt, Mode, ProcedureRevision, SaveProcedure};

use super::*;

const ALIAS: &str = "checkout.saved";
const CAPTURE: &str = r#"
import context
context.add_observation(title='Saved source evidence', body=args['text'],
    source={'service': 'test-runner', 'namespace': 'checkout',
            'object_type': 'trace', 'object_id': args['key']},
    request_id=args['key'])
"#;

fn save(
    session: &VaultSession<'_>,
    revision: u64,
    parameters: Value,
    code: &str,
    mode: Mode,
) -> ProcedureRevision {
    session
        .save_procedure(SaveProcedure {
            alias: ALIAS.into(),
            description: "Review the checkout trace".into(),
            parameters,
            code: code.into(),
            mode,
            expected_revision: revision,
            request_id: format!("save-{revision}"),
        })
        .unwrap()
}

fn resolved(procedure: &ProcedureRevision) -> ResolvedProcedure {
    ResolvedProcedure {
        alias: procedure.summary.alias.clone(),
        revision: procedure.summary.revision,
        source_hash: procedure.summary.source_hash.clone(),
    }
}

#[test]
fn test_run_007_resolves_the_selected_vault_and_injects_data_into_fresh_sessions() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let competing = root.vault("competing");
    let author = selected.session("author", Mode::Work);
    let reader = selected.session(ACTOR, Mode::Read);
    let schema = json!({
        "type": "object", "properties": {"text": {"type": "string"}},
        "required": ["text"], "additionalProperties": false
    });
    let version_one = save(
        &author,
        0,
        schema.clone(),
        r#"
try:
    previous
except NameError:
    fresh = True
else:
    fresh = False
previous = args['text']
{'text': previous, 'fresh': fresh, 'version': 1}
"#,
        Mode::Read,
    );
    save(
        &competing.session("author", Mode::Work),
        0,
        json!({"type": "object", "required": ["count"], "properties": {"count": {"type": "integer"}}}),
        "raise ValueError('wrong vault')",
        Mode::Read,
    );

    let mut runtime = Runtime::new().unwrap();
    let mut invocation_ids = Vec::new();
    for text in ["café", "'\nprint('must remain data') #"] {
        let first = runtime.run(
            &reader,
            ALIAS,
            object(json!({"text": text})),
            Some(1),
            Limits::default(),
        );
        let execution = first.execution.result.expect("run selected saved source");
        assert_eq!(
            execution.value,
            json!({"fresh": true, "text": text, "version": 1})
        );
        assert!(execution.stdout.is_empty());
        assert_eq!(first.metadata.procedures, [resolved(&version_one)]);
        assert_eq!(first.metadata.host_calls, 0);
        assert_eq!(first.metadata.returned_bytes, 0);
        assert_eq!(
            first.metadata.result_bytes,
            serde_json::to_vec(&execution.value).unwrap().len()
        );
        assert!(!first.metadata.invocation_id.is_empty());
        invocation_ids.push(first.metadata.invocation_id);
    }
    assert_ne!(invocation_ids[0], invocation_ids[1]);

    let version_two = save(
        &author,
        1,
        schema,
        "{'text': args['text'], 'version': 2}",
        Mode::Read,
    );
    let failed = runtime.run(
        &reader,
        ALIAS,
        object(json!({"text": "checkout"})),
        Some(1),
        Limits::default(),
    );
    let error = failed.execution.result.expect_err("stale revision guard");
    assert_eq!(error.code, "REVISION_CONFLICT");
    assert_eq!(error.details["item_id"], ALIAS);
    assert_eq!(error.details["expected_revision"], 1);
    assert_eq!(error.details["current_revision"], 2);
    assert!(failed.execution.receipts.is_empty());
    let latest = run(&mut runtime, &reader, ALIAS, json!({"text": "checkout"}));
    assert_eq!(latest.execution.result.unwrap().value["version"], 2);
    assert_eq!(latest.metadata.procedures, [resolved(&version_two)]);
    assert_ne!(
        version_one.summary.source_hash,
        version_two.summary.source_hash
    );
    assert_eq!(author.read_procedure(ALIAS, Some(1)).unwrap(), version_one);
}

#[test]
fn test_run_007_validates_the_schema_before_guest_execution_and_intersects_modes() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let author = selected.session("author", Mode::Policy);
    let work = selected.session(ACTOR, Mode::Work);
    let read = selected.session(ACTOR, Mode::Read);
    let schema = json!({
        "type": "object",
        "properties": {"key": {"type": "string"}, "text": {"type": "string"},
            "samples": {"type": "array", "items": {"type": "integer"}}},
        "required": ["key", "text", "samples"], "additionalProperties": false
    });
    let source = format!("print('started')\n{CAPTURE}");
    let version = save(&author, 0, schema.clone(), &source, Mode::Work);
    let mut runtime = Runtime::new().unwrap();

    for invalid in [
        json!({"key": "invalid", "text": "evidence"}),
        json!({"key": "invalid", "text": "evidence", "samples": ["1"]}),
        json!({"key": "invalid", "text": "evidence", "samples": [1], "mode": "policy"}),
    ] {
        let output = run(&mut runtime, &work, ALIAS, invalid);
        let error = output
            .execution
            .result
            .expect_err("saved schema rejects arguments");
        assert_eq!(error.code, "VALIDATION_ERROR");
        assert_eq!(error.details["field"], "args");
        assert!(error.stdout.is_empty());
        assert_eq!(output.metadata.host_calls, 0);
        assert!(output.execution.receipts.is_empty());
        assert!(work.get_request_receipt("invalid").unwrap().is_none());
    }
    let args = json!({"key": "saved", "text": "evidence", "samples": [1]});
    let denied = run(&mut runtime, &read, ALIAS, args.clone());
    assert_eq!(denied.metadata.procedures, [resolved(&version)]);
    let error = denied
        .execution
        .result
        .expect_err("the author cannot grant work permission");
    assert_eq!(error.code, "CAPABILITY_DENIED");
    assert_eq!(error.details["operation"], "add_observation");
    assert!(work.get_request_receipt("saved").unwrap().is_none());

    let allowed = run(&mut runtime, &work, ALIAS, args.clone());
    assert_eq!(allowed.execution.commit_status, CommitStatus::Committed);
    assert_eq!(
        allowed.execution.result.unwrap().value["item"]["created_by"],
        ACTOR
    );
    assert_eq!(
        allowed.execution.receipts,
        [CommitReceipt {
            operation: "add_observation",
            request_id: "saved".into(),
            replayed: false,
        }]
    );
    let read_version = save(&author, 1, schema, &source, Mode::Read);
    let denied = run(
        &mut runtime,
        &selected.session(ACTOR, Mode::Policy),
        ALIAS,
        json!({"key": "read-ceiling", "text": "evidence", "samples": [1]}),
    );
    assert_eq!(denied.metadata.procedures, [resolved(&read_version)]);
    let error = denied
        .execution
        .result
        .expect_err("the declared read ceiling still applies");
    assert_eq!(error.code, "CAPABILITY_DENIED");
    assert_eq!(error.details["operation"], "add_observation");
    assert!(work.get_request_receipt("read-ceiling").unwrap().is_none());
}

#[test]
fn test_run_007_top_level_calls_share_budgets_and_keep_commits_on_failure() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let child_source = format!(
        r#"{CAPTURE}
try:
    outer_only
except NameError:
    pass
else:
    raise ValueError('shared globals')
context.read_item(args['evidence'])
"#
    );
    let child = save(
        &work,
        0,
        json!({"type": "object"}),
        &child_source,
        Mode::Work,
    );
    let evidence = work
        .add_observation(observation("existing", "Previously captured evidence"))
        .unwrap()
        .item;
    let outer = format!(
        r#"{CAPTURE}
outer_only = 'private'
context.read_item(args['child']['evidence'])
context.run_procedure(args['alias'], args['child'], expected_revision=1)
"#
    );
    let evidence_bytes = serde_json::to_vec(&evidence).unwrap().len();
    let args = object(json!({
        "key": "outer", "text": "outer write", "alias": ALIAS,
        "child": {"key": "inner", "text": "inner write", "evidence": evidence.id}
    }));
    let mut runtime = Runtime::new().unwrap();
    let limited = runtime.execute_with_metadata(
        &work,
        &outer,
        args.clone(),
        Limits {
            max_host_calls: 4,
            ..Limits::default()
        },
    );
    let error = limited
        .execution
        .result
        .expect_err("the child read spends the same budget");
    assert_eq!(error.code, "LIMIT_EXCEEDED");
    assert_eq!(error.details["resource"], "host_calls");
    assert_eq!(limited.metadata.host_calls, 4);
    assert_eq!(limited.metadata.returned_bytes, evidence_bytes);
    assert_eq!(limited.metadata.result_bytes, 0);
    assert_eq!(limited.metadata.procedures, [resolved(&child)]);
    assert_eq!(limited.execution.commit_status, CommitStatus::Partial);
    let expected_receipts = ["outer", "inner"].map(|key| CommitReceipt {
        operation: "add_observation",
        request_id: key.into(),
        replayed: false,
    });
    assert_eq!(limited.execution.receipts, expected_receipts);
    for key in ["outer", "inner"] {
        assert!(work.get_request_receipt(key).unwrap().is_some());
    }

    let retry = runtime.execute_with_metadata(&work, &outer, args, Limits::default());
    assert_eq!(retry.execution.result.unwrap().value, json!(evidence));
    assert_eq!(retry.metadata.procedures, [resolved(&child)]);
    assert_eq!(retry.metadata.host_calls, 5);
    assert_eq!(retry.metadata.returned_bytes, 2 * evidence_bytes);
    assert_eq!(retry.execution.commit_status, CommitStatus::Committed);
    assert_eq!(
        retry.execution.receipts,
        expected_receipts.map(|entry| CommitReceipt {
            replayed: true,
            ..entry
        })
    );
    let materialized = work
        .materializations(&retry.metadata.invocation_id)
        .unwrap();
    assert_eq!(materialized.distinct_revisions, 1);
    assert_eq!(materialized.events.len(), 2);
    assert!(
        materialized
            .events
            .iter()
            .all(|event| event.content.item_id == evidence.id)
    );
}

#[test]
fn test_run_007_saved_procedures_cannot_call_another_procedure() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let child = "checkout.child";
    work.save_procedure(SaveProcedure {
        alias: child.into(),
        description: "Capture the child trace".into(),
        parameters: json!({"type": "object"}),
        code: CAPTURE.into(),
        mode: Mode::Work,
        expected_revision: 0,
        request_id: "seed-child".into(),
    })
    .unwrap();
    let source = format!(
        "{CAPTURE}\ncontext.run_procedure(args['child'], {{'key': 'nested', 'text': 'nested write'}})"
    );
    let parent = save(&work, 0, json!({"type": "object"}), &source, Mode::Work);
    let output = run(
        &mut Runtime::new().unwrap(),
        &work,
        ALIAS,
        json!({
            "key": "parent", "text": "parent write", "child": child,
        }),
    );
    let error = output
        .execution
        .result
        .expect_err("nested invocation is denied");
    assert_eq!(error.code, "CAPABILITY_DENIED");
    assert_eq!(error.details["operation"], "run_procedure");
    assert_eq!(output.metadata.procedures, [resolved(&parent)]);
    assert_eq!(output.execution.commit_status, CommitStatus::Partial);
    assert_eq!(
        output.execution.receipts,
        [CommitReceipt {
            operation: "add_observation",
            request_id: "parent".into(),
            replayed: false,
        }]
    );
    assert!(work.get_request_receipt("parent").unwrap().is_some());
    assert!(work.get_request_receipt("nested").unwrap().is_none());
}
