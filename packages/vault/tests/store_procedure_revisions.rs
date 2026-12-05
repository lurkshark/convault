use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use vault::{
    AddObservation, BatchResult, ClaimNextTask, CommitReceipt, CreatePolicyItem, ListItems, Mode,
    ObservationResult, PolicyKind, ProcedureRevision, SaveProcedure, Vault, VaultError,
    VaultSession, validate_procedure_args,
};

mod support;
use support::TestDirectory;

const AUTHOR: &str = "procedure-author";
const EDITOR: &str = "procedure-editor";
const ALIAS: &str = "checkout.review";
const SOURCE: &str = "# café\r\nargs['target']\n";

fn parameters() -> Value {
    json!({
        "type": "object",
        "properties": {
            "target": {"type": "string", "description": "Checkout run label"},
            "attempts": {"type": "array", "items": {"type": "integer"}},
            "options": {
                "type": "object",
                "properties": {"include_trace": {"type": "boolean"}},
                "required": ["include_trace"],
                "additionalProperties": false
            }
        },
        "required": ["target"],
        "additionalProperties": false
    })
}

fn draft(alias: &str, request_id: &str) -> SaveProcedure {
    SaveProcedure {
        alias: alias.into(),
        description: "Return the checkout run label.".into(),
        parameters: parameters(),
        code: SOURCE.into(),
        mode: Mode::Work,
        expected_revision: 0,
        request_id: request_id.into(),
    }
}

fn assert_field<T: std::fmt::Debug>(result: Result<T, VaultError>, expected: &str) {
    assert!(
        matches!(&result, Err(VaultError::ValidationError { field }) if *field == expected),
        "expected invalid {expected}, got {result:?}"
    );
}

fn assert_denied<T: std::fmt::Debug>(result: Result<T, VaultError>, expected: &str) {
    assert!(
        matches!(&result, Err(VaultError::CapabilityDenied { operation }) if *operation == expected),
        "expected denial of {expected}, got {result:?}"
    );
}

fn assert_no_receipt(session: &VaultSession<'_>, request_id: &str) {
    assert!(
        session.get_request_receipt(request_id).unwrap().is_none(),
        "unexpected receipt for {request_id}"
    );
}

fn assert_saved(
    session: &VaultSession<'_>,
    revision: &ProcedureRevision,
    args: &SaveProcedure,
    actor: &str,
) {
    let summary = &revision.summary;
    assert_eq!(summary.alias, args.alias);
    assert_eq!(summary.description, args.description);
    assert_eq!(summary.parameters, args.parameters);
    assert_eq!(summary.mode, args.mode);
    assert_eq!(summary.api_version, "context-vault/0.2");
    assert_eq!(summary.revision, args.expected_revision + 1);
    assert_eq!(revision.code.as_bytes(), args.code.as_bytes());
    assert_eq!(
        summary.source_hash,
        format!("{:x}", Sha256::digest(args.code.as_bytes()))
    );
    assert_eq!(summary.updated_by, actor);
    assert!(summary.updated_at.contains('T') && summary.updated_at.ends_with('Z'));

    let receipt = session
        .get_request_receipt(&args.request_id)
        .unwrap()
        .unwrap();
    assert_eq!(receipt.request_id, args.request_id);
    assert_eq!(receipt.operation, "save_procedure");
    assert_eq!(receipt.actor, actor);
    assert_eq!(receipt.committed_at, summary.updated_at);
    assert_eq!(
        serde_json::from_value::<ProcedureRevision>(receipt.result).unwrap(),
        *revision
    );
}

#[test]
fn test_vlt_026_replays_immutable_revisions_and_discovers_only_local_heads() {
    let root = TestDirectory::new();
    let path = root.create_subdirectory("selected");
    let vault = Vault::initialize(&path).unwrap();
    let author = vault.session(AUTHOR, Mode::Work);
    let competing = Vault::initialize(&root.create_subdirectory("competing")).unwrap();
    let other = competing.session(AUTHOR, Mode::Work);
    let initial = draft(ALIAS, "save-review");
    let foreign = other
        .save_procedure(SaveProcedure {
            code: "'other vault'\n".into(),
            ..initial.clone()
        })
        .unwrap();
    let outside = other
        .save_procedure(draft("checkout.external", "outside"))
        .unwrap();

    let first = author.save_procedure(initial.clone()).unwrap();
    assert_saved(&author, &first, &initial, AUTHOR);
    assert_eq!(first.summary.created_by, AUTHOR);
    assert_eq!(first.summary.created_at, first.summary.updated_at);
    assert_ne!(first.summary.source_hash, foreign.summary.source_hash);

    let reopened = Vault::open(&path).unwrap();
    let reader = reopened.session("reader", Mode::Read);
    let pinned = reader.read_procedure(ALIAS, None).unwrap();
    assert_eq!(pinned, first);
    assert!(matches!(
        reader.read_procedure(&outside.summary.alias, None),
        Err(VaultError::MissingItem { item_id }) if item_id == outside.summary.alias
    ));
    assert_no_receipt(&reopened.session(EDITOR, Mode::Read), &initial.request_id);

    let editor = reopened.session(EDITOR, Mode::Work);
    let edit = SaveProcedure {
        description: "Return the current run label.".into(),
        parameters: json!({
            "type": "object",
            "properties": {"label": {"type": "string"}},
            "required": ["label"]
        }),
        code: "args['label']\n".into(),
        mode: Mode::Read,
        expected_revision: pinned.summary.revision,
        request_id: "revise-review".into(),
        ..initial.clone()
    };
    let latest = editor.save_procedure(edit.clone()).unwrap();
    assert_saved(&editor, &latest, &edit, EDITOR);
    assert_eq!(latest.summary.created_by, first.summary.created_by);
    assert_eq!(latest.summary.created_at, first.summary.created_at);
    assert_ne!(latest.summary.source_hash, first.summary.source_hash);
    assert_eq!(reader.read_procedure(ALIAS, None).unwrap(), latest);
    assert_eq!(reader.read_procedure(ALIAS, Some(1)).unwrap(), pinned);
    assert_eq!(reader.read_procedure(ALIAS, Some(2)).unwrap(), latest);
    let original_args = json!({"target": "run-42"});
    validate_procedure_args(&pinned.summary.parameters, &original_args).unwrap();
    assert_field(
        validate_procedure_args(&latest.summary.parameters, &original_args),
        "args",
    );
    assert!(matches!(
        reader.read_procedure(ALIAS, Some(3)),
        Err(VaultError::MissingRevision { item_id, revision: 3 }) if item_id == ALIAS
    ));
    assert_eq!(other.read_procedure(ALIAS, None).unwrap(), foreign);

    let retry = reopened.session(AUTHOR, Mode::Work);
    assert_eq!(retry.save_procedure(initial.clone()).unwrap(), first);
    assert!(matches!(
        retry.save_procedure(SaveProcedure { code: "0\n".into(), ..initial.clone() }),
        Err(VaultError::IdempotencyConflict { request_id }) if request_id == initial.request_id
    ));
    for (expected_revision, request_id) in [(0, "duplicate-create"), (1, "stale-update")] {
        assert!(matches!(
            retry.save_procedure(SaveProcedure {
                expected_revision, request_id: request_id.into(), ..initial.clone()
            }),
            Err(VaultError::RevisionConflict {
                item_id, expected_revision: expected, current_revision: 2
            }) if item_id == ALIAS && expected == expected_revision
        ));
        assert_no_receipt(&retry, request_id);
    }
    assert_eq!(reader.read_procedure(ALIAS, None).unwrap(), latest);
    assert_eq!(reader.read_procedure(ALIAS, Some(1)).unwrap(), first);
    let summaries = reader.list_procedures().unwrap();
    assert_eq!(summaries, [latest.summary]);
    let discovery = serde_json::to_value(&summaries[0]).unwrap();
    assert!(discovery.get("code").is_none());
    assert!(!discovery.to_string().contains(latest.code.trim()));
    let foreign_summaries = other.list_procedures().unwrap();
    assert_eq!(foreign_summaries.len(), 2);
    assert!(foreign_summaries.contains(&foreign.summary));
    assert!(foreign_summaries.contains(&outside.summary));
}

#[test]
fn test_vlt_026_rejects_invalid_fields_and_bounds_source_in_utf8_bytes() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let policy = vault.session(AUTHOR, Mode::Policy);
    let original = draft(ALIAS, "retry-validation");
    let max_code = format!("#{}", "é".repeat(128 * 1024 - 1)) + "\n";
    for alias in [
        String::new(),
        "Checkout.review".into(),
        "checkout..review".into(),
        "../checkout".into(),
        "builtin.worker.next".into(),
        "a".repeat(129),
    ] {
        assert_field(
            policy.save_procedure(SaveProcedure {
                alias,
                ..original.clone()
            }),
            "alias",
        );
    }
    for code in [" \t\n".into(), format!("{max_code}x")] {
        assert_field(
            policy.save_procedure(SaveProcedure {
                code,
                ..original.clone()
            }),
            "code",
        );
    }
    assert_field(
        policy.save_procedure(SaveProcedure {
            description: " \n ".into(),
            ..original.clone()
        }),
        "description",
    );
    let mut input = serde_json::to_value(&original).unwrap();
    input["mode"] = json!("admin");
    assert!(serde_json::from_value::<SaveProcedure>(input).is_err());

    let mut unknown_nested_keyword = parameters();
    unknown_nested_keyword["properties"]["attempts"]["items"]["minimum"] = json!(1);
    for invalid in [
        json!([]),
        json!({"type": "array"}),
        json!({"type": "object", "required": "target"}),
        json!({"type": "object", "additionalProperties": "false"}),
        json!({"type": "object", "properties": {"target": {"type": "unknown"}}}),
        json!({"type": "object", "patternProperties": {}}),
        unknown_nested_keyword,
    ] {
        assert_field(
            policy.save_procedure(SaveProcedure {
                parameters: invalid.clone(),
                ..original.clone()
            }),
            "parameters",
        );
        assert_field(validate_procedure_args(&invalid, &json!({})), "parameters");
    }
    assert_no_receipt(&policy, &original.request_id);
    assert!(policy.list_procedures().unwrap().is_empty());
    let allowed = SaveProcedure {
        alias: format!("checkout.run-{}", "a".repeat(115)),
        code: max_code,
        ..original
    };
    let saved = policy.save_procedure(allowed.clone()).unwrap();
    assert_saved(&policy, &saved, &allowed, AUTHOR);
}

#[test]
fn test_vlt_026_validates_args_against_resolved_stored_and_bundled_schemas() {
    // The runtime can supply a schema directly without registering its bundled source.
    validate_procedure_args(&json!({"type": "object"}), &json!({"extra": [true]})).unwrap();
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let work = vault.session(AUTHOR, Mode::Work);
    work.save_procedure(draft(ALIAS, "save")).unwrap();
    let stored = work.read_procedure(ALIAS, None).unwrap();

    let bundled_schema: Value = serde_json::from_str(
        r#"{
            "additionalProperties": false, "required": ["target"],
            "properties": {
                "target": {"description": "Checkout run label", "type": "string"},
                "options": {
                    "required": ["include_trace"], "additionalProperties": false,
                    "properties": {"include_trace": {"type": "boolean"}}, "type": "object"
                },
                "attempts": {"items": {"type": "integer"}, "type": "array"}
            },
            "type": "object"
        }"#,
    )
    .unwrap();
    let nullable = json!({"type": "object", "properties": {
        "cursor": {"type": ["string", "null"]},
        "kinds": {"type": ["null", "array"], "items": {"type": "string"}}
    }, "additionalProperties": false});
    let copy = work
        .save_procedure(SaveProcedure {
            parameters: nullable.clone(),
            ..draft("team.inbox", "copy")
        })
        .unwrap();
    assert_eq!(copy.summary.parameters, nullable);
    for args in [
        json!({"cursor": null, "kinds": null}),
        json!({"cursor": "next", "kinds": ["goal"]}),
    ] {
        validate_procedure_args(&copy.summary.parameters, &args).unwrap();
    }
    for args in [json!({"cursor": 3}), json!({"kinds": [false]})] {
        assert_field(
            validate_procedure_args(&copy.summary.parameters, &args),
            "args",
        );
    }
    for schema in [&stored.summary.parameters, &bundled_schema] {
        for accepted in [
            json!({"target": "run-42"}),
            json!({"target": "run-'42'\n", "attempts": [1, 2], "options": {"include_trace": false}}),
        ] {
            validate_procedure_args(schema, &accepted).unwrap();
        }
        for rejected in [
            json!(["run-42"]),
            json!({"attempts": [1]}),
            json!({"target": 42}),
            json!({"target": "run-42", "attempts": [1, "2"]}),
            json!({"target": "run-42", "attempts": [1, 2.5]}),
            json!({"target": "run-42", "options": {}}),
            json!({"target": "run-42", "options": {"include_trace": "true"}}),
            json!({"target": "run-42", "unknown": true}),
        ] {
            assert_field(validate_procedure_args(schema, &rejected), "args");
        }
    }
}

#[test]
fn test_vlt_026_work_cannot_create_replace_downgrade_or_replay_policy_saves() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let read = vault.session(AUTHOR, Mode::Read);
    let work = vault.session(AUTHOR, Mode::Work);
    let policy = vault.session(AUTHOR, Mode::Policy);
    let ordinary = draft("checkout.summary", "save-work");
    assert_denied(read.save_procedure(ordinary.clone()), "save_procedure");
    assert_no_receipt(&read, &ordinary.request_id);
    work.save_procedure(ordinary.clone()).unwrap();
    assert_denied(read.save_procedure(ordinary), "save_procedure");

    let protected = SaveProcedure {
        mode: Mode::Policy,
        ..draft(ALIAS, "save-policy")
    };
    assert_denied(work.save_procedure(protected.clone()), "save_procedure");
    assert_no_receipt(&work, &protected.request_id);
    let first = policy.save_procedure(protected.clone()).unwrap();
    assert_denied(work.save_procedure(protected.clone()), "save_procedure");
    let replacement = SaveProcedure {
        code: "'updated guidance'\n".into(),
        expected_revision: first.summary.revision,
        request_id: "revise-policy".into(),
        ..protected
    };
    for mode in [Mode::Policy, Mode::Work, Mode::Read] {
        assert_denied(
            work.save_procedure(SaveProcedure {
                mode,
                ..replacement.clone()
            }),
            "save_procedure",
        );
        assert_no_receipt(&work, &replacement.request_id);
        assert_eq!(read.read_procedure(ALIAS, None).unwrap(), first);
    }
    let revised = policy.save_procedure(replacement).unwrap();
    assert_eq!(revised.summary.mode, Mode::Policy);
    assert_eq!(revised.summary.revision, 2);
    assert_eq!(read.read_procedure(ALIAS, Some(1)).unwrap(), first);
}

fn capture_fields(key: &str) -> Value {
    json!({
        "title": "Checkout verification",
        "body": "The synthetic regression passed.",
        "source": {
            "service": "local-tool", "namespace": "example/checkout",
            "object_type": "test-run", "object_id": key
        }
    })
}

fn capture(key: &str) -> AddObservation {
    let mut args = capture_fields(key);
    args["request_id"] = json!(key);
    serde_json::from_value(args).unwrap()
}

fn policy_item(request_id: &str) -> CreatePolicyItem {
    CreatePolicyItem {
        kind: PolicyKind::Guardrail,
        title: "Checkout evidence".into(),
        instruction: "Retain the checkout trace.".into(),
        scope: None,
        request_id: request_id.into(),
    }
}

fn batch(key: &str) -> Value {
    json!({
        "request_id": key,
        "commands": [{"op": "add_observation", "args": capture_fields(key)}]
    })
}

#[test]
fn test_vlt_027_enforces_both_modes_for_direct_writes_and_batches() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let inspect = vault.session(AUTHOR, Mode::Read);
    let no_commit = |_| {};
    for (caller, declared, effective) in [
        (Mode::Read, Mode::Read, Mode::Read),
        (Mode::Read, Mode::Work, Mode::Read),
        (Mode::Read, Mode::Policy, Mode::Read),
        (Mode::Work, Mode::Read, Mode::Read),
        (Mode::Work, Mode::Work, Mode::Work),
        (Mode::Work, Mode::Policy, Mode::Work),
        (Mode::Policy, Mode::Read, Mode::Read),
        (Mode::Policy, Mode::Work, Mode::Work),
        (Mode::Policy, Mode::Policy, Mode::Policy),
    ] {
        let key = format!("{caller:?}-{declared:?}");
        let direct_key = format!("{key}-direct");
        let batch_key = format!("{key}-batch");
        let policy_key = format!("{key}-policy");
        let selected = vault.session(AUTHOR, caller);
        let bound = selected.with_invocation(Instant::now() + Duration::from_secs(5), &no_commit);
        let narrowed = bound.with_procedure_mode(declared);
        let before = inspect.list_items(ListItems::default()).unwrap();
        let direct = narrowed.add_observation(capture(&direct_key));
        let batched = narrowed.apply_batch(batch(&batch_key));
        let policy = narrowed.create_policy_item(policy_item(&policy_key));

        if effective == Mode::Read {
            assert_denied(direct, "add_observation");
            assert_denied(batched, "apply_batch");
            assert_eq!(inspect.list_items(ListItems::default()).unwrap(), before);
            for key in [&direct_key, &batch_key] {
                assert_no_receipt(&inspect, key);
            }
        } else {
            assert!(direct.unwrap().created, "{key}");
            assert_eq!(batched.unwrap().results.len(), 1, "{key}");
        }
        if effective == Mode::Policy {
            assert!(policy.unwrap().created, "{key}");
        } else {
            assert_denied(policy, "create_policy_item");
            assert_no_receipt(&inspect, &policy_key);
        }
    }
}

#[test]
fn test_vlt_027_narrowing_retains_selected_vault_actor_and_outer_commit_observer() {
    let root = TestDirectory::new();
    let path = root.create_subdirectory("selected");
    let vault = Vault::initialize(&path).unwrap();
    let foreign = Vault::initialize(&root.create_subdirectory("competing")).unwrap();
    let envelope = batch("narrowed-batch");
    let foreign_item = foreign
        .session(AUTHOR, Mode::Work)
        .add_observation(AddObservation {
            body: "Another vault's trace.".into(),
            ..capture("narrowed-batch")
        })
        .unwrap()
        .item;
    let independent = Vault::open(&path).unwrap();
    let inspect = independent.session(AUTHOR, Mode::Read);
    let observed = Mutex::new(Vec::new());
    let observe = |entry: CommitReceipt| {
        let durable = inspect
            .get_request_receipt(&entry.request_id)
            .unwrap()
            .unwrap();
        assert_eq!(durable.actor, AUTHOR);
        assert_eq!(durable.operation, entry.operation);
        observed.lock().unwrap().push(entry);
    };

    let original = vault.session(AUTHOR, Mode::Policy);
    let bound = original.with_invocation(Instant::now() + Duration::from_secs(5), &observe);
    let work = bound.with_procedure_mode(Mode::Work);
    let read = work.with_procedure_mode(Mode::Read);
    let attempted_raise = read.with_procedure_mode(Mode::Policy);
    assert_denied(
        attempted_raise.claim_next_task(ClaimNextTask {
            capabilities: None,
            lease_seconds: 60,
            request_id: "denied-claim".into(),
        }),
        "claim_next_task",
    );

    let direct = work.add_observation(capture("narrowed-direct")).unwrap();
    assert_eq!(direct.item.created_by, AUTHOR);
    let result = work.apply_batch(envelope.clone()).unwrap();
    let captured: ObservationResult = serde_json::from_value(result.results[0].clone()).unwrap();
    assert_eq!(captured.item.created_by, AUTHOR);
    assert_ne!(captured.item.id, foreign_item.id);
    assert_eq!(
        read.read_item(&captured.item.id, None).unwrap(),
        captured.item
    );
    assert!(matches!(
        read.read_item(&foreign_item.id, None),
        Err(VaultError::MissingItem { item_id }) if item_id == foreign_item.id
    ));
    assert_denied(read.apply_batch(envelope.clone()), "apply_batch");
    assert_eq!(work.apply_batch(envelope).unwrap(), result);
    let receipt = inspect
        .get_request_receipt("narrowed-batch")
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_value::<BatchResult>(receipt.result).unwrap(),
        result
    );
    assert_no_receipt(&inspect, "denied-claim");
    let foreign_read = foreign.session(AUTHOR, Mode::Read);
    assert_no_receipt(&foreign_read, "narrowed-direct");
    assert_eq!(
        foreign_read
            .get_receipt("narrowed-batch")
            .unwrap()
            .unwrap()
            .result
            .item,
        foreign_item
    );
    assert_eq!(
        observed.into_inner().unwrap(),
        [
            ("add_observation", "narrowed-direct", false),
            ("apply_batch", "narrowed-batch", false),
            ("apply_batch", "narrowed-batch", true),
        ]
        .map(|(operation, request_id, replayed)| CommitReceipt {
            operation,
            request_id: request_id.into(),
            replayed,
        })
    );
}

#[test]
fn test_vlt_027_narrowing_retains_deadlines_for_reads_and_writes() {
    let root = TestDirectory::new();
    let vault = Vault::initialize(&root.0).unwrap();
    let policy = vault.session(AUTHOR, Mode::Policy);
    let saved = policy.add_observation(capture("before-expiry")).unwrap();
    let bound = policy.with_invocation(Instant::now(), &|_| panic!("expired commit"));
    let work = bound.with_procedure_mode(Mode::Work);
    let read = bound.with_procedure_mode(Mode::Read);
    assert!(matches!(
        read.read_item(&saved.item.id, None),
        Err(VaultError::DeadlineExceeded)
    ));
    assert!(matches!(
        work.add_observation(capture("expired-direct")),
        Err(VaultError::DeadlineExceeded)
    ));
    assert!(matches!(
        work.apply_batch(batch("expired-batch")),
        Err(VaultError::DeadlineExceeded)
    ));
    assert_no_receipt(&policy, "expired-direct");
    assert_no_receipt(&policy, "expired-batch");
    assert_eq!(policy.read_item(&saved.item.id, None).unwrap(), saved.item);
}
