use std::collections::BTreeSet;

use super::*;

const SAVE: &str = r#"
ctx.save_script(args["alias"], expected_revision=args["expected_revision"],
                description=args["description"], code=args["code"],
                max_capabilities=args["max_capabilities"], request_id=args["request_id"],
                args_schema=args.get("args_schema"))
"#;
const READ_SCRIPT: &str = "ctx.read_script(args['alias'], revision=args.get('revision'))";
const LIST_SCRIPTS: &str =
    "ctx.list_scripts(limit=args.get('limit', 50), cursor=args.get('cursor'))";
const LIST_PATHS: &str =
    "ctx.list_paths(args['pattern'], limit=args.get('limit', 50), cursor=args.get('cursor'))";
const READ_TEXT: &str = "ctx.read_text(args['path'], cursor=args.get('cursor'))";
const ALL: &[VaultGrant] = &[Read, Work, Policy];
const BUILTINS: [&str; 3] = ["worker.next", "planner.inbox", "coordinator.brief"];

#[tokio::test]
async fn test_cv_034_keeps_exact_definitions_and_receipts_across_cas_edits() {
    let case = initialized();
    let first = definition(
        "summarize.cafe",
        "save-first",
        0,
        "# Café\r\n'first'\r\n",
        &["read"],
    );
    let original = save(&case, &[Read, Work], &first);
    assert_definition(success(&original), &first, 1);
    let original_receipt = &original["receipt"];
    assert_eq!(original_receipt["operation"], "save_script");
    assert_eq!(original_receipt["request_id"], first["request_id"]);
    assert_eq!(original_receipt["commit_seq"], Value::Null);

    let mut second = definition(
        "summarize.cafe",
        "save-second",
        1,
        "# e\u{301}\n'second'",
        &["work"],
    );
    second["args_schema"] = args_schema();
    let report = case.cli(EDITOR, &[Work], SAVE, &second).await;
    let current = success(&report["value"]);
    assert_definition(current, &second, 2);
    assert_eq!(report["receipts"], json!([report["value"]["receipt"]]));

    let query = json!({"alias": first["alias"]});
    assert_eq!(read(&case, "read_script", &query), *current);
    let historical = json!({"alias": first["alias"], "revision": 1});
    assert_eq!(
        case.read(READ_SCRIPT, &historical).await,
        *success(&original)
    );
    for (revision, request) in [(0, "create-again"), (1, "stale-edit")] {
        let mut stale = second.clone();
        stale["expected_revision"] = json!(revision);
        stale["request_id"] = json!(request);
        let conflict = save(&case, &[Work], &stale);
        assert_error(&conflict, "REVISION_CONFLICT");
        assert_eq!(
            conflict["error"]["details"]["current_revision"].as_i64(),
            Some(2)
        );
    }
    assert_error(
        &case
            .call(
                &[Read],
                READ_SCRIPT,
                &json!({"alias": first["alias"], "revision": 3}),
            )
            .await,
        "NOT_FOUND",
    );

    let mut equivalent = first.clone();
    equivalent["max_capabilities"] = json!(["read", "read"]);
    equivalent["args_schema"] = Value::Null;
    assert_replay(
        &case.call(&[Read, Work], SAVE, &equivalent).await,
        &original,
    );
    assert_eq!(
        case.ok(ACTOR, &[Read, Work], RECEIPT, &first).await,
        json!({"value": original["value"], "receipt": original_receipt})
    );
    equivalent["code"] = json!("'different source'");
    assert_error(
        &save(&case, &[Read, Work], &equivalent),
        "IDEMPOTENCY_CONFLICT",
    );
    assert_eq!(read(&case, "read_script", &query), *current);
    assert_eq!(case.events().await, json!([]));
}

#[tokio::test]
async fn test_cv_034_competing_edits_commit_one_revision() {
    let case = initialized();
    let alias = "review-current";
    let initial = definition(alias, "create", 0, "'original'\n", &[]);
    assert_definition(success(&save(&case, &[Work], &initial)), &initial, 1);
    let one = definition(alias, "edit-one", 1, "'one'\n", &[]);
    let two = definition(alias, "edit-two", 1, "'two'\n", &[]);
    let (a, b) = tokio::join!(
        case.cli(ACTOR, &[Work], SAVE, &one),
        case.cli(EDITOR, &[Work], SAVE, &two),
    );
    let (accepted, accepted_args, rejected) = if a["value"]["ok"] == true {
        (&a, &one, &b)
    } else {
        (&b, &two, &a)
    };
    let winner = success(&accepted["value"]);
    assert_definition(winner, accepted_args, 2);
    assert_error(&rejected["value"], "REVISION_CONFLICT");
    assert_eq!(rejected["value"]["error"]["details"]["current_revision"], 2);
    assert_eq!(rejected["receipts"], json!([]));
    assert_eq!(
        read(&case, "read_script", &json!({"alias": alias})),
        *winner
    );
    let original = read(
        &case,
        "read_script",
        &json!({"alias": alias, "revision": 1}),
    );
    assert_definition(&original, &initial, 1);
    assert_eq!(case.events().await, json!([]));
}

#[tokio::test]
async fn test_cv_034_checks_work_authority_ceiling_and_reserved_names_in_both_paths() {
    let case = initialized();
    let args = definition(
        "read-guidance",
        "authorize",
        0,
        "import ctx\nctx.read_guidance()",
        &["read"],
    );
    for grants in [&[Read, Policy][..], &[Work][..]] {
        assert_error(&save(&case, grants, &args), "CAPABILITY_DENIED");
        assert_error(&case.call(grants, SAVE, &args).await, "CAPABILITY_DENIED");
    }
    assert_definition(
        success(&case.call(&[Read, Work], SAVE, &args).await),
        &args,
        1,
    );
    let query = json!({"alias": args["alias"]});
    for (operation, source, input) in [
        ("read_script", READ_SCRIPT, query),
        ("list_scripts", LIST_SCRIPTS, json!({})),
        ("list_paths", LIST_PATHS, json!({"pattern": "/scripts/*"})),
        (
            "read_text",
            READ_TEXT,
            json!({"path": "/scripts/read-guidance.py"}),
        ),
    ] {
        let grants = &[Work, Policy];
        assert_error(
            &direct(&case, ACTOR, grants, operation, &input),
            "CAPABILITY_DENIED",
        );
        assert_error(
            &case.call(grants, source, &input).await,
            "CAPABILITY_DENIED",
        );
    }

    for (alias, ceiling) in [
        ("worker.next", json!(["read", "work"])),
        ("planner.inbox", json!(["read"])),
    ] {
        let query = json!({"alias": alias, "revision": 1});
        let original = read(&case, "read_script", &query);
        assert_eq!(original["alias"], alias);
        assert_eq!(original["revision"], 1);
        assert_eq!(original["max_capabilities"], ceiling);
        assert!(
            original["code"]
                .as_str()
                .is_some_and(|code| !code.is_empty())
        );
        for expected in [0, 1] {
            let proposed = definition(alias, "reserved", expected, "'shadow builtin'", &[]);
            assert_error(&save(&case, ALL, &proposed), "VALIDATION_ERROR");
            assert_error(&case.call(ALL, SAVE, &proposed).await, "VALIDATION_ERROR");
        }
        assert_eq!(case.read(READ_SCRIPT, &query).await, original);
    }
    assert_error(
        &save(
            &case,
            ALL,
            &definition("bad-grant", "invalid-grant", 0, "None", &["network"]),
        ),
        "VALIDATION_ERROR",
    );

    let type_error = case
        .execution(
            ACTOR,
            ALL,
            &format!("{CREATE}\nctx.read_script(17)"),
            &creation(
                "observation",
                "before-catalog-type-error",
                json!({}),
                json!({}),
            ),
        )
        .await;
    assert_eq!(type_error["error"]["code"], "TYPING_ERROR");
    assert_eq!(type_error["receipts"], json!([]));
    assert_eq!(case.events().await, json!([]));
}

#[tokio::test]
async fn test_cv_034_rejects_unsupported_and_oversized_schema_before_saving() {
    let case = initialized();
    let mut args = definition("schema-check", "save-schema", 0, "args", &[]);
    let mut nested = json!({"type": "string"});
    for _ in 0..9 {
        nested = json!({"type": "array", "items": nested});
    }
    let oversized_name = "é".repeat(4096);
    for schema in [
        json!({"type": "array", "items": {"type": "string"}}),
        json!({"type": ["object", "null"]}),
        json!({"type": "object", "properties": []}),
        json!({"type": "object", "$ref": "#/other"}),
        json!({"type": "object", "required": ["undeclared"]}),
        json!({"type": "object", "additionalProperties": {"type": "string"}}),
        json!({"type": "object", "properties": {"x": {"type": "number"}}}),
        json!({"type": "object", "properties": {"x": {"type": "string", "pattern": ".*"}}}),
        json!({"type": "object", "properties": {"x": {"type": "array", "items": [{"type": "string"}]}}}),
        json!({"type": "object", "properties": {"x": {"type": "boolean"}}, "required": ["x", "x"]}),
        json!({"type": "object", "properties": {"x": nested}}),
        json!({"type": "object", "properties": {oversized_name: {"type": "string"}}}),
    ] {
        args["args_schema"] = schema;
        assert_error(&save(&case, &[Work], &args), "VALIDATION_ERROR");
    }
    args["args_schema"] = json!({"type": "object", "properties": {"x": {"enum": [1, 2]}}});
    assert_error(&case.call(&[Work], SAVE, &args).await, "VALIDATION_ERROR");
    assert_error(&case.call(&[Read], READ_SCRIPT, &args).await, "NOT_FOUND");

    args["args_schema"] = args_schema();
    let accepted = case.call(&[Work], SAVE, &args).await;
    assert_definition(success(&accepted), &args, 1);
}

#[tokio::test]
async fn test_cv_034_bounds_catalog_by_record_count_and_encoded_bytes() {
    let case = initialized();
    let source = format!("# Café {}\r\n42\n", "\\\"".repeat(30_000));
    let mut expected = BTreeSet::from(BUILTINS.map(str::to_owned));
    let mut source_bytes = 0;
    for index in 0..10 {
        let alias = format!("catalog-{index}");
        let args = definition(&alias, &alias, 0, &source, &[]);
        let reply = save(&case, &[Work], &args);
        let saved = success(&reply);
        source_bytes += saved["code"].to_string().len();
        expected.insert(alias);
    }
    let budget = FixtureLimits::default().max_result_bytes;
    assert!(source_bytes > budget);
    let worker_revision = read(&case, "read_script", &json!({"alias": "worker.next"}))["revision"]
        .as_i64()
        .unwrap();

    for limit in [1, 200] {
        let mut args = json!({"limit": limit});
        let mut seen = BTreeSet::new();
        for page_index in 0..expected.len() {
            let reply = if page_index == 0 {
                case.call(&[Read], LIST_SCRIPTS, &args).await
            } else {
                direct(&case, EDITOR, &[Read], "list_scripts", &args)
            };
            let page = read_value(&reply);
            assert!(reply.to_string().len() <= budget);
            let entries = page["items"].as_array().expect("script page entries");
            assert!(!entries.is_empty() && entries.len() <= limit);
            for entry in entries {
                let alias = entry["alias"].as_str().unwrap();
                assert!(seen.insert(alias.to_owned()), "duplicate alias {alias}");
                let revision = if alias == "worker.next" {
                    worker_revision
                } else {
                    1
                };
                assert_eq!(entry["revision"].as_i64(), Some(revision));
                if alias.starts_with("catalog-") {
                    assert!(entry["code"] == source, "source changed for {alias}");
                }
            }
            let cursor = page.get("next_cursor").expect("catalog continuation");
            assert_eq!(page["truncated"].as_bool(), Some(!cursor.is_null()));
            if cursor.is_null() {
                break;
            }
            assert!(cursor.as_str().is_some_and(|token| !token.is_empty()));
            assert_ne!(cursor, &args["cursor"]);
            args["cursor"] = cursor.clone();
        }
        assert_eq!(seen, expected);
    }
    for args in [
        json!({"limit": 0}),
        json!({"limit": 201}),
        json!({"cursor": "invalid"}),
    ] {
        assert_error(
            &direct(&case, ACTOR, &[Read], "list_scripts", &args),
            "VALIDATION_ERROR",
        );
    }
}

#[tokio::test]
async fn test_cv_034_discovers_exact_python_through_read_only_virtual_paths() {
    let case = initialized();
    let source = "# café\r\n'keeps trailing spaces'  ";
    let args = definition("text-view", "file-source", 0, source, &[]);
    assert_definition(success(&save(&case, &[Work], &args)), &args, 1);
    let path = "/scripts/text-view.py";
    let shadow = case.vault.join("scripts/text-view.py");
    fs::create_dir(shadow.parent().unwrap()).unwrap();
    fs::write(&shadow, "conflicting host source").unwrap();

    let mut query = json!({"pattern": "/scripts/*", "limit": 1});
    let mut seen = BTreeSet::new();
    for _ in 0..4 {
        let page = case.read(LIST_PATHS, &query).await;
        let [entry] = page["paths"].as_array().unwrap().as_slice() else {
            panic!("expected one virtual path per page: {page}");
        };
        assert!(seen.insert(entry.as_str().unwrap().to_owned()));
        if page["next_cursor"].is_null() {
            assert_eq!(page["truncated"], false);
            break;
        }
        assert_eq!(page["truncated"], true);
        query["cursor"] = page["next_cursor"].clone();
    }
    assert!(seen.contains(path));
    assert!(seen.contains("/scripts/index.md"));
    for (index, link) in [
        ("/index.md", "/scripts/index.md"),
        ("/scripts/index.md", path),
    ] {
        let view = read(&case, "read_text", &json!({"path": index}));
        assert!(view["text"].as_str().unwrap().contains(link));
    }

    let query = json!({"path": path});
    let view = case.read(READ_TEXT, &query).await;
    assert_eq!(view, read(&case, "read_text", &query));
    assert_eq!(view["revision"].as_i64(), Some(1));
    assert_eq!(view["text"].as_str().unwrap().as_bytes(), source.as_bytes());
    assert_eq!(
        fs::read_to_string(shadow).unwrap(),
        "conflicting host source"
    );
    assert_error(
        &case
            .call(
                &[Read],
                READ_TEXT,
                &json!({"path": "/scripts/../text-view.py"}),
            )
            .await,
        "VALIDATION_ERROR",
    );
    assert_eq!(case.events().await, json!([]));
}

#[tokio::test]
async fn test_cv_035_binds_data_and_runs_latest_or_pinned_source_in_fresh_sessions() {
    let case = initialized();
    let alias = "compose";
    let first_source = "session_marker = 'prior'\n{'version': 'first', 'bound': args}";
    let latest_source = r#"
session_was_fresh = False
try:
    session_marker  # type: ignore
except NameError:
    session_was_fresh = True
session_marker = "latest"
{"version": "latest", "fresh": session_was_fresh, "bound": args}
"#;
    for (revision, code, request_id) in [
        (0, first_source, "save-first"),
        (1, latest_source, "save-latest"),
    ] {
        let mut script = definition(alias, request_id, revision, code, &[]);
        script["args_schema"] = args_schema();
        success(&save(&case, &[Work], &script));
    }
    let args = json!({
        "body": "Café \"quotes\" and \\slashes\\\r\nprint('text that stays data')",
        "payload": {"enabled": true, "values": [i64::MIN, i64::MAX], "marker": null}
    });
    let mut pinned = named_command(&case, alias, "", &args);
    pinned
        .env("MONTY_BINARY", case.root.join("missing-worker"))
        .arg("--worker")
        .arg(worker())
        .args(["--revision", "1"]);
    let first = named_report(&mut pinned).await;
    assert_resolved(&first, alias, 1, "completed");
    assert_eq!(first["value"], json!({"version": "first", "bound": args}));
    assert_eq!(first["prints"], "");

    let inline = case.cli(EDITOR, &[], latest_source, &args).await;
    for _ in 0..2 {
        let latest = named(&case, alias, "", &args).await;
        assert_resolved(&latest, alias, 2, "completed");
        assert_ne!(latest["execution_id"], first["execution_id"]);
        assert_eq!(latest["value"], inline["value"]);
        assert_eq!(
            latest["value"],
            json!({"version": "latest", "fresh": true, "bound": args})
        );
        assert_eq!(latest["prints"], "");
    }

    for (alias, revision) in [(alias, "3"), ("missing-compose", "1")] {
        let mut unresolved = named_command(&case, alias, "", &args);
        unresolved.args(["--revision", revision]);
        let report = named_report(&mut unresolved).await;
        assert_eq!(report["status"], "failed");
        assert_eq!(report["error"]["code"], "NOT_FOUND");
        assert!(report["revision"].is_null());
    }
}

#[cfg(unix)]
#[tokio::test]
async fn test_cv_035_keeps_the_resolved_definition_during_a_concurrent_edit() {
    use std::{
        os::unix::fs::{PermissionsExt, symlink},
        process::Stdio,
    };
    use tokio::time::sleep;

    let case = initialized();
    let alias = "stable-resolution";
    let initial = definition(alias, "first", 0, "'resolved first'", &[]);
    success(&save(&case, &[Work], &initial));
    let gated_worker = case.root.join("gated-worker");
    symlink(worker(), gated_worker.with_extension("real")).unwrap();
    fs::write(
        &gated_worker,
        r#"#!/bin/sh
if [ "$1" = --version ]; then
    touch "$0.ready"
    while [ -d "${0%/*}" ] && [ ! -f "$0.release" ]; do
        sleep 0.01
    done
fi
exec "$0.real" "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(&gated_worker, fs::Permissions::from_mode(0o700)).unwrap();

    let mut command = named_command(&case, alias, "", &json!({}));
    command
        .arg("--worker")
        .arg(&gated_worker)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let running = command.spawn().unwrap().wait_with_output();
    tokio::pin!(running);
    let at_version_probe = async {
        while !gated_worker.with_extension("ready").try_exists().unwrap() {
            sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::select! {
        () = at_version_probe => {}
        output = &mut running => panic!("named run ended before worker selection: {}", execution_report(output.unwrap())),
        () = sleep(Duration::from_secs(4)) => panic!("named run did not reach worker selection"),
    }

    let mut edited = definition(alias, "second", 1, "args['body']", &[]);
    edited["args_schema"] = args_schema();
    assert_definition(success(&save(&case, &[Work], &edited)), &edited, 2);
    fs::write(gated_worker.with_extension("release"), "").unwrap();
    let first = execution_report(timeout(PROCESS_BUDGET, running).await.unwrap().unwrap());
    assert_resolved(&first, alias, 1, "completed");
    assert_eq!(first["value"], "resolved first");
    let later = named(&case, alias, "", &json!({"body": "resolved second"})).await;
    assert_resolved(&later, alias, 2, "completed");
    assert_eq!(later["value"], "resolved second");
}

#[tokio::test]
async fn test_cv_035_intersects_both_authority_sources_and_uses_the_invoking_actor() {
    let case = initialized();
    let code = r#"
import ctx
read = ctx.read_guidance()
work = ctx.create_item(kind="observation", title="Named capture", body=args["body"],
                       fields={}, request_id=args["request_id"])
policy = ctx.revise_guidance(expected_revision=1, body=args["body"], request_id="change-guidance")
{"read": read, "work": work, "policy": policy}
"#;
    let read_only = definition("read-ceiling", "save-read", 0, code, &["read"]);
    let work_only = definition("work-ceiling", "save-work", 0, code, &["work"]);
    for script in [&read_only, &work_only] {
        success(&save(&case, ALL, script));
    }

    let args = json!({"body": "Caller evidence", "request_id": "named-capture"});
    let denied_by_ceiling = named(&case, "read-ceiling", "read,work,policy", &args).await;
    assert_resolved(&denied_by_ceiling, "read-ceiling", 1, "completed");
    assert_eq!(
        read_value(&denied_by_ceiling["value"]["read"])["revision"],
        1
    );
    for key in ["work", "policy"] {
        assert_error(&denied_by_ceiling["value"][key], "CAPABILITY_DENIED");
    }

    let denied_by_caller = named(&case, "work-ceiling", "read,policy", &args).await;
    assert_resolved(&denied_by_caller, "work-ceiling", 1, "completed");
    for key in ["read", "work", "policy"] {
        assert_error(&denied_by_caller["value"][key], "CAPABILITY_DENIED");
    }
    assert_eq!(denied_by_ceiling["receipts"], json!([]));
    assert_eq!(denied_by_caller["receipts"], json!([]));
    assert_eq!(case.events().await, json!([]));

    let allowed = named(&case, "work-ceiling", "read,work,policy", &args).await;
    assert_resolved(&allowed, "work-ceiling", 1, "completed");
    let result = &allowed["value"];
    let item = &success(&result["work"])["item"];
    assert_eq!(item["body"], args["body"]);
    assert_eq!(item["created_by"], EDITOR);
    assert_eq!(allowed["receipts"], json!([result["work"]["receipt"]]));
    for key in ["read", "policy"] {
        assert_error(&result[key], "CAPABILITY_DENIED");
    }
    let events = case.events().await;
    let [event] = events.as_array().unwrap().as_slice() else {
        panic!("expected only the authorized Observation creation: {events}");
    };
    assert_eq!(event["id"], item["id"]);
    assert_eq!(event["seq"], result["work"]["receipt"]["commit_seq"]);
}

#[tokio::test]
async fn test_cv_035_rejects_schema_mismatches_before_prints_and_writes() {
    let case = initialized();
    let alias = "validate-first";
    let program = r#"
import ctx
print("guest started")
ctx.create_item(kind="observation", title="Schema check", body="Created after validation",
                fields={}, request_id="guest-write")
"#;
    let mut script = definition(alias, "save-validated", 0, program, &["work"]);
    script["args_schema"] = args_schema();
    success(&save(&case, &[Work], &script));

    for args in [
        json!([]),
        json!({"payload": {"enabled": true, "values": []}}),
        json!({"body": 42}),
        json!({"body": "valid", "unexpected": true}),
        json!({"body": "valid", "payload": {"enabled": true}}),
        json!({"body": "valid", "payload": {"enabled": 1, "values": []}}),
        json!({"body": "valid", "payload": {"enabled": true, "values": [false]}}),
        json!({"body": "valid", "payload": {"enabled": true, "values": [1.0]}}),
        json!({"body": "valid", "payload": {"enabled": true, "values": [9223372036854775808_u64]}}),
        json!({"body": "valid", "payload": {"enabled": true, "values": [], "marker": "not null"}}),
    ] {
        let report = named(&case, alias, "work", &args).await;
        assert_resolved(&report, alias, 1, "failed");
        assert_eq!(report["error"]["code"], "VALIDATION_ERROR", "args: {args}");
        assert_eq!(report["prints"], "");
        assert_eq!(report["receipts"], json!([]));
        assert_eq!(report["unresolved_request_ids"], json!([]));
    }
    assert_eq!(case.events().await, json!([]));
    assert_error(
        &direct(
            &case,
            EDITOR,
            &[Read, Work],
            "get_receipt",
            &json!({"request_id": "guest-write"}),
        ),
        "NOT_FOUND",
    );

    let valid = named(&case, alias, "work", &json!({"body": "valid"})).await;
    assert_resolved(&valid, alias, 1, "completed");
    assert_eq!(valid["prints"], "guest started\n");
    success(&valid["value"]);
}

#[tokio::test]
async fn test_cv_035_catalog_is_inert_and_resolved_failures_keep_revision_and_receipts() {
    let case = initialized();
    let alias = "fail-after-capture";
    let program = r#"
import ctx
print("source ran")
ctx.create_item(kind="observation", title="Explicit execution", body="saved program",
                fields={}, request_id="before-failure")
raise ValueError("guest failure")
"#;
    let script = definition(alias, "save-with-effects", 0, program, &["work"]);
    let saved = case.cli(ACTOR, &[Work], SAVE, &script).await;
    assert_definition(success(&saved["value"]), &script, 1);
    assert_eq!(saved["prints"], "");
    assert_eq!(saved["receipts"], json!([saved["value"]["receipt"]]));
    let inspected = case
        .cli(EDITOR, &[Read], READ_SCRIPT, &json!({"alias": alias}))
        .await;
    assert_definition(read_value(&inspected["value"]), &script, 1);
    assert_eq!(inspected["prints"], "");
    assert_eq!(inspected["receipts"], json!([]));
    read(&case, "list_scripts", &json!({}));
    read(
        &case,
        "read_text",
        &json!({"path": "/scripts/fail-after-capture.py"}),
    );
    assert_eq!(case.events().await, json!([]));

    let mut invalid_worker = named_command(&case, alias, "work", &json!({}));
    invalid_worker
        .arg("--worker")
        .arg(case.root.join("missing-worker"));
    let failure = named_report(&mut invalid_worker).await;
    assert_resolved(&failure, alias, 1, "failed");
    assert_eq!(failure["error"]["code"], "WORKER_ERROR");
    assert_eq!(failure["prints"], "");
    assert_eq!(failure["receipts"], json!([]));
    assert_eq!(case.events().await, json!([]));

    let failure = named(&case, alias, "work", &json!(["plain data", null])).await;
    assert_resolved(&failure, alias, 1, "failed");
    assert_eq!(failure["error"]["code"], "EXECUTION_ERROR");
    assert_eq!(failure["prints"], "source ran\n");
    let confirmed = read_value(&direct(
        &case,
        EDITOR,
        &[Read, Work],
        "get_receipt",
        &json!({"request_id": "before-failure"}),
    ))
    .clone();
    assert_eq!(failure["receipts"], json!([confirmed["receipt"]]));
    assert_eq!(confirmed["value"]["item"]["body"], "saved program");

    let nested = definition(
        "cannot-nest",
        "save-caller",
        0,
        "import ctx\nctx.run_script('fail-after-capture')",
        &["read", "work"],
    );
    assert_definition(success(&save(&case, &[Read, Work], &nested)), &nested, 1);
    let feed = case.events().await;
    let rejected = named(&case, "cannot-nest", "read,work", &json!({})).await;
    assert_resolved(&rejected, "cannot-nest", 1, "failed");
    assert_eq!(rejected["error"]["code"], "TYPING_ERROR");
    assert_eq!(rejected["prints"], "");
    assert_eq!(rejected["receipts"], json!([]));
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_035_builtin_runs_keep_revisions_argument_rules_and_caller_grants() {
    let case = initialized();
    let worker_revision = read(&case, "read_script", &json!({"alias": "worker.next"}))["revision"]
        .as_i64()
        .unwrap();
    let worker_args = json!({"capabilities": [], "request_id": "empty-poll"});
    let mut extra_worker_arg = worker_args.clone();
    extra_worker_arg["lease_seconds"] = json!(60);
    let planner_args = json!({
        "consumer": "planner-script", "processor_version": "v1", "filters": {}, "concern_id": "con_missing"
    });
    let mut missing_planner_arg = planner_args.clone();
    missing_planner_arg
        .as_object_mut()
        .unwrap()
        .remove("concern_id");
    for (alias, args) in [
        ("worker.next", extra_worker_arg),
        ("planner.inbox", missing_planner_arg),
    ] {
        let failed = named(&case, alias, "read,work,policy", &args).await;
        let revision = if alias == "worker.next" {
            worker_revision
        } else {
            1
        };
        assert_resolved(&failed, alias, revision, "failed");
        assert_eq!(failed["error"]["code"], "VALIDATION_ERROR");
        assert_eq!(failed["receipts"], json!([]));
    }

    let denied = named(&case, "worker.next", "read,policy", &worker_args).await;
    assert_resolved(&denied, "worker.next", worker_revision, "completed");
    assert_error(&denied["value"]["claim"], "CAPABILITY_DENIED");
    let mut pinned = named_command(&case, "worker.next", "work", &worker_args);
    pinned.args(["--revision", "1"]);
    let empty = named_report(&mut pinned).await;
    assert_resolved(&empty, "worker.next", 1, "completed");
    assert_eq!(success(&empty["value"]["claim"]), &Value::Null);
    assert_eq!(empty["value"]["executable"], false);
    assert_eq!(
        empty["receipts"],
        json!([empty["value"]["claim"]["receipt"]])
    );

    let denied = named(&case, "planner.inbox", "work,policy", &planner_args).await;
    assert_resolved(&denied, "planner.inbox", 1, "completed");
    assert_error(&denied["value"]["checkpoint"], "CAPABILITY_DENIED");
    let allowed = named(&case, "planner.inbox", "read,work,policy", &planner_args).await;
    assert_resolved(&allowed, "planner.inbox", 1, "completed");
    assert_eq!(read_value(&allowed["value"]["checkpoint"])["version"], 0);
    assert_eq!(read_value(&allowed["value"]["changes"])["items"], json!([]));
    assert_eq!(allowed["receipts"], json!([]));
    assert_eq!(case.events().await, json!([]));
}

#[tokio::test]
async fn test_cv_049_worker_next_scopes_claims_and_replays_legacy_empty_polls() {
    let case = initialized();
    let old_args = json!({"capabilities": [], "request_id": "legacy-empty"});
    let mut pinned = named_command(&case, "worker.next", "read,work", &old_args);
    pinned.args(["--revision", "1"]);
    let old = named_report(&mut pinned).await;
    assert_resolved(&old, "worker.next", 1, "completed");
    assert_eq!(success(&old["value"]["claim"]), &Value::Null);

    let goal = case
        .create(
            Work,
            "goal",
            json!({"basis": [], "concern_refs": []}),
            json!({"work_key": "allocated"}),
        )
        .await;
    let fields = json!({"goal_id": goal["ref"]["id"], "basis": [], "dependencies": [],
                        "required_capabilities": [], "priority": 0});
    case.create(Work, "task", fields.clone(), json!({"work_key":"other"}))
        .await;
    let selected = case
        .create(Work, "task", fields, json!({"work_key":"selected"}))
        .await;

    let replay = named(&case, "worker.next", "read,work", &old_args).await;
    assert_resolved(&replay, "worker.next", 2, "completed");
    assert_eq!(success(&replay["value"]["claim"]), &Value::Null);
    assert_eq!(replay["value"]["claim"]["receipt"]["replayed"], true);

    let args = json!({"capabilities": [], "request_id": "scoped", "task_ref": selected["ref"]});
    let mut legacy_with_scope = named_command(&case, "worker.next", "read,work", &args);
    legacy_with_scope.args(["--revision", "1"]);
    let rejected = named_report(&mut legacy_with_scope).await;
    assert_resolved(&rejected, "worker.next", 1, "failed");
    assert_eq!(rejected["error"]["code"], "VALIDATION_ERROR");
    assert_eq!(rejected["receipts"], json!([]));

    let current = named(&case, "worker.next", "read,work", &args).await;
    assert_resolved(&current, "worker.next", 2, "completed");
    let value = &current["value"];
    assert_eq!(value["executable"], true);
    let claim = success(&value["claim"]);
    assert_eq!(claim["task_ref"]["id"], selected["ref"]["id"]);
    assert_eq!(value["status"]["value"]["owned_by_caller"], true);
    assert_eq!(value["status"]["value"]["status"], "current");
    assert_eq!(success(&value["context"])["subject_ref"], claim["task_ref"]);
}

#[tokio::test]
async fn test_cv_035_planner_inbox_retains_its_combined_result_budget() {
    let case = initialized();
    let concern = success(&direct(
        &case,
        ACTOR,
        &[Policy],
        "create_item",
        &creation(
            "concern",
            "inbox-concern",
            json!({"source_ids": [], "scope": {}}),
            json!({"body": "Café policy.\n".repeat(3500)}),
        ),
    ))
    .clone();
    let rationale = "x\u{1}".repeat(3250);
    for index in 0..50 {
        let review = direct(
            &case,
            ACTOR,
            &[Work],
            "record_review",
            &json!({
                "request_id": format!("review-{index}"), "review": {
                    "concern_ref": concern["ref"], "input_refs": [], "goal_refs": [],
                    "decision": "no_action", "rationale": rationale, "supersedes_review_ids": []
                }
            }),
        );
        success(&review);
    }
    let args = json!({
        "consumer": "large-inbox", "processor_version": "v1", "filters": {},
        "concern_id": id(&concern)
    });
    let reviews = direct(
        &case,
        EDITOR,
        &[Read],
        "list_reviews",
        &json!({"concern_id": id(&concern), "limit": 50}),
    );
    let context = direct(
        &case,
        EDITOR,
        &[Read],
        "get_context",
        &json!({"item_id": id(&concern), "max_bytes": 65536}),
    );
    let budget = FixtureLimits::default().max_result_bytes;
    assert!(reviews.to_string().len() <= budget);
    assert_eq!(read_value(&reviews)["truncated"], true);
    read_value(&context);
    assert!(reviews.to_string().len() + context.to_string().len() > budget);

    let report = named(&case, "planner.inbox", "read", &args).await;
    assert!(report["value"]["prior_reviews"] == reviews);
    assert!(report["value"]["context"] == context);
    assert_eq!(report["receipts"], json!([]));
    assert_resolved(&report, "planner.inbox", 1, "completed");
}

fn initialized() -> VaultCase {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    case
}

fn definition(
    alias: &str,
    request_id: &str,
    expected_revision: i64,
    code: &str,
    ceiling: &[&str],
) -> Value {
    json!({
        "alias": alias, "description": format!("Saved composition {alias}"), "code": code,
        "expected_revision": expected_revision, "max_capabilities": ceiling, "request_id": request_id,
    })
}

fn args_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "body": {"type": "string"},
            "payload": {
                "type": "object",
                "properties": {
                    "enabled": {"type": "boolean"},
                    "values": {"type": "array", "items": {"type": "integer"}},
                    "marker": {"type": "null"}
                },
                "required": ["enabled", "values"]
            }
        },
        "required": ["body"],
        "additionalProperties": false
    })
}

fn save(case: &VaultCase, grants: &[VaultGrant], args: &Value) -> Value {
    direct(case, ACTOR, grants, "save_script", args)
}

fn read(case: &VaultCase, operation: &str, args: &Value) -> Value {
    read_value(&direct(case, EDITOR, &[Read], operation, args)).clone()
}

fn read_value(reply: &Value) -> &Value {
    assert_eq!(reply.get("receipt"), Some(&Value::Null));
    success(reply)
}

fn assert_definition(saved: &Value, args: &Value, revision: i64) {
    assert_eq!(saved["revision"].as_i64(), Some(revision));
    for field in [
        "alias",
        "description",
        "code",
        "max_capabilities",
        "args_schema",
    ] {
        assert_eq!(saved.get(field), Some(&args[field]), "script field {field}");
    }
}

fn named_command(case: &VaultCase, alias: &str, allow: &str, args: &Value) -> Command {
    let sequence = case.next_file.fetch_add(1, Ordering::Relaxed);
    let args_file = case.root.join(format!("run-{sequence}.json"));
    fs::write(&args_file, serde_json::to_vec(args).unwrap()).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_cv"));
    command
        .env("MONTY_BINARY", worker())
        .args(["run", "--vault"])
        .arg(&case.vault)
        .args(["--actor", EDITOR, "--allow", allow, alias, "--args"])
        .arg(args_file)
        .kill_on_drop(true);
    command
}

async fn named(case: &VaultCase, alias: &str, allow: &str, args: &Value) -> Value {
    named_report(&mut named_command(case, alias, allow, args)).await
}

async fn named_report(command: &mut Command) -> Value {
    execution_report(
        timeout(PROCESS_BUDGET, command.output())
            .await
            .expect("bounded cv run")
            .expect("start cv run"),
    )
}

fn assert_resolved(report: &Value, alias: &str, revision: i64, status: &str) {
    assert_eq!(report["status"], status, "{alias}: {}", report["error"]);
    assert_eq!(report["alias"], alias);
    assert_eq!(report["revision"].as_i64(), Some(revision), "{alias}");
}
