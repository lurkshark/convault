use std::collections::BTreeSet;

use rusqlite::Connection;

use super::*;

const READ_TEXT: &str = r#"
if args.get("cursor") is None:
    reply = ctx.read_text(args["path"], start_line=args.get("start_line", 1),
                          max_lines=args.get("max_lines", 200), max_bytes=args.get("max_bytes", 32768))
else:
    reply = ctx.read_text(args["path"], cursor=args["cursor"],
                          max_lines=args.get("max_lines", 200), max_bytes=args.get("max_bytes", 32768))
reply
"#;
const LIST_PATHS: &str = r#"
ctx.list_paths(args["pattern"], limit=args.get("limit", 50), cursor=args.get("cursor"))
"#;
const SEARCH_TEXT: &str = r#"
ctx.search_text(args["query"], filters=args.get("filters"),
                limit=args.get("limit", 50), cursor=args.get("cursor"))
"#;
const PHRASE: &str = "café %_ [42]";

#[tokio::test]
async fn test_cv_032_renders_all_kinds_and_preserves_stable_and_exact_paths_after_edit() {
    let case = initialized();
    let Records {
        source,
        observation,
        concern,
        assessment,
        goal,
        task,
    } = records(&case).await;
    let original_path = item_path(&source);
    let shadow = case.vault.join(original_path.trim_start_matches('/'));
    fs::create_dir(shadow.parent().unwrap()).unwrap();
    fs::write(&shadow, "Conflicting text from the real filesystem").unwrap();

    for item in [&source, &observation, &concern, &assessment, &goal, &task] {
        let path = item_path(item);
        let reply = read_path(&case, &path);
        assert_document(read_value(&reply), &path, &item["item"]);
        assert_eq!(
            checked(&case, READ_TEXT, &json!({"path": path}), &[Read]).await,
            reply
        );
    }
    let edited_body = "---\r\n# Revised café\r\n\nTrailing spaces  ";
    let revised = case
        .ok(
            EDITOR,
            &[Policy],
            REVISE,
            &edit(
                &source,
                "file-view-edit",
                json!({"title": "Renamed recipe", "body": edited_body}),
            ),
        )
        .await;
    let guidance = case.read(READ_GUIDANCE, &json!({})).await;
    let guidance = case
        .ok(
            EDITOR,
            &[Policy],
            REVISE_GUIDANCE,
            &json!({"expected_revision": guidance["revision"], "body": edited_body,
                "request_id": "file-view-guidance"}),
        )
        .await;
    let feed = case.events().await;

    let historical = history_path(&source["ref"]);
    for (argument, path, item) in [
        (
            json!(original_path),
            original_path.as_str(),
            &revised["item"],
        ),
        (json!(historical), historical.as_str(), &source["item"]),
        (source["ref"].clone(), historical.as_str(), &source["item"]),
        (json!("/guidance.md"), "/guidance.md", &guidance),
    ] {
        let args = json!({"path": argument});
        let reply = dispatch_read(&case, "read_text", &args);
        assert_document(read_value(&reply), path, item);
        assert_eq!(checked(&case, READ_TEXT, &args, &[Read]).await, reply);
    }
    assert_eq!(case.events().await, feed);
    assert_eq!(
        fs::read_to_string(shadow).unwrap(),
        "Conflicting text from the real filesystem"
    );
}

#[tokio::test]
async fn test_cv_032_resumes_line_and_byte_slices_without_losing_markdown() {
    let case = initialized();
    let body = format!("## Evidence\r\n{}\r\nFinal line", "é🌿".repeat(60));
    let record = seed(
        &case,
        Work,
        "observation",
        "sliced-document",
        json!({}),
        json!({"body": body}),
    );
    let path = item_path(&record);
    let whole = read_path(&case, &path);
    let whole = read_value(&whole);
    assert_document(whole, &path, &record["item"]);
    let expected = whole["text"].as_str().unwrap();
    let feed = case.events().await;

    let lines: Vec<_> = expected.split_inclusive('\n').collect();
    let args = json!({"path": path, "start_line": 2, "max_lines": 1});
    let line = dispatch_read(&case, "read_text", &args);
    let slice = read_value(&line);
    assert_eq!(slice["text"], lines[1]);
    next_cursor(slice, true);

    // The continuation has to make progress even in the middle of a long UTF-8 line.
    let max_bytes = 127;
    let mut args = json!({"path": path, "max_bytes": max_bytes});
    let mut reconstructed = String::new();
    for page_number in 0..expected.len().div_ceil(max_bytes) + 4 {
        let reply = if page_number % 2 == 0 {
            dispatch_read(&case, "read_text", &args)
        } else {
            checked(&case, READ_TEXT, &args, &[Read]).await
        };
        let slice = read_value(&reply);
        assert_eq!(slice["path"], path);
        assert_eq!(slice["revision"], record["ref"]["revision"]);
        let text = slice["text"].as_str().expect("UTF-8 text slice");
        assert!(!text.is_empty() && text.len() <= max_bytes);
        reconstructed.push_str(text);
        assert!(expected.starts_with(&reconstructed));
        let cursor = next_cursor(slice, reconstructed.len() < expected.len());
        if cursor.is_null() {
            break;
        }
        args["cursor"] = cursor.clone();
    }
    assert_eq!(reconstructed.as_bytes(), expected.as_bytes());
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_032_pages_virtual_directories_and_rejects_out_of_scope_cursors() {
    let case = initialized();
    let records = records(&case).await;
    let additional = ["page-two", "page-three"]
        .map(|request| seed(&case, Work, "observation", request, json!({}), json!({})));
    let paths = [&records.observation, &additional[0], &additional[1]].map(item_path);
    let expected: BTreeSet<_> = paths.iter().map(String::as_str).collect();
    let feed = case.events().await;

    let pattern = "/observations/*";
    let initial = dispatch_read(
        &case,
        "list_paths",
        &json!({"pattern": pattern, "limit": 1}),
    );
    let first_cursor = next_cursor(read_value(&initial), true).clone();
    let mut args = json!({"pattern": pattern, "limit": 1});
    let mut seen = BTreeSet::new();
    let mut page = initial;
    for _ in 0..=paths.len() + 1 {
        let value = read_value(&page);
        let entries = value["paths"].as_array().expect("directory paths");
        assert_eq!(entries.len(), 1);
        let path = entries[0].as_str().expect("absolute virtual path");
        assert!(
            expected.contains(path) || path == "/observations/index.md",
            "{path}"
        );
        assert!(
            seen.insert(path.to_owned()),
            "duplicate virtual path {path}"
        );
        let more = value["truncated"].as_bool().expect("page truncation");
        let cursor = next_cursor(value, more);
        if !more {
            break;
        }
        args["cursor"] = cursor.clone();
        page = checked(&case, LIST_PATHS, &args, &[Read]).await;
    }
    assert_eq!(next_cursor(read_value(&page), false), &Value::Null);
    assert_eq!(
        seen.iter()
            .map(String::as_str)
            .filter(|path| *path != "/observations/index.md")
            .collect::<BTreeSet<_>>(),
        expected
    );

    let root = read_path(&case, "/index.md");
    let root = read_value(&root);
    assert_eq!(root["path"], "/index.md");
    let root_text = root["text"].as_str().expect("root index text");
    assert!(root_text.contains("/guidance.md"));
    let root_listing = checked(&case, "ctx.list_paths()", &Value::Null, &[Read]).await;
    let root_paths = read_value(&root_listing)["paths"].as_array().unwrap();
    for path in ["/index.md", "/guidance.md"] {
        assert!(
            root_paths.contains(&json!(path)),
            "root listing omits {path}"
        );
    }
    for record in [
        &records.source,
        &records.observation,
        &records.concern,
        &records.assessment,
        &records.goal,
        &records.task,
    ] {
        let path = item_path(record);
        let (directory, _) = path.rsplit_once('/').unwrap();
        let index = format!("{directory}/index.md");
        assert!(
            root_text.contains(&index),
            "{index} is absent from the root index"
        );
        let view = read_path(&case, &index);
        let view = read_value(&view);
        assert_eq!(view["path"], index);
        assert!(
            view["text"].as_str().unwrap().contains(&path),
            "{index} omits {path}"
        );
    }
    let index_args = json!({"path": "/observations/index.md", "max_bytes": 12});
    let short = checked(&case, READ_TEXT, &index_args, &[Read]).await;
    assert!(read_value(&short)["text"].as_str().unwrap().len() <= 12);
    next_cursor(read_value(&short), true);

    let resume = json!({"pattern": pattern, "limit": 1, "cursor": first_cursor});
    let foreign = initialized();
    let epoch = VaultStore::open(&case.vault)
        .unwrap()
        .info()
        .unwrap()
        .instance_epoch;
    // Restore is unavailable through the public API. Give the other vault the
    // same epoch so this rejection independently demonstrates the vault binding.
    set_epoch(&foreign, &epoch);
    let mut wrong_directory = resume.clone();
    wrong_directory["pattern"] = json!("/sources/*");
    let mut malformed = resume.clone();
    malformed["cursor"] = json!("invalid-continuation");
    for (vault, invalid) in [
        (&foreign, &resume),
        (&case, &wrong_directory),
        (&case, &malformed),
    ] {
        assert_error(
            &dispatch_read(vault, "list_paths", invalid),
            "VALIDATION_ERROR",
        );
        assert_error(
            &checked(vault, LIST_PATHS, invalid, &[Read]).await,
            "VALIDATION_ERROR",
        );
    }

    // The public API has no restore operation yet. Change only the epoch to
    // isolate that cursor binding while preserving the vault identity and data.
    set_epoch(&case, &format!("{epoch}-rotated"));
    assert_error(
        &dispatch_read(&case, "list_paths", &resume),
        "VALIDATION_ERROR",
    );
    let fresh = dispatch_read(
        &case,
        "list_paths",
        &json!({"pattern": pattern, "limit": 1}),
    );
    let fresh_resume =
        json!({"pattern": pattern, "limit": 1, "cursor": next_cursor(read_value(&fresh), true)});
    read_value(&dispatch_read(&case, "list_paths", &fresh_resume));
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_032_rejects_host_paths_and_foreign_refs_and_hides_live_claim_secrets() {
    let case = initialized();
    let goal = seed(
        &case,
        Work,
        "goal",
        "file-goal",
        json!({"basis": [], "concern_refs": []}),
        json!({"work_key": "file-goal"}),
    );
    let task = seed(
        &case,
        Work,
        "task",
        "file-task",
        json!({
            "goal_id": id(&goal), "dependencies": [], "basis": [], "required_capabilities": [], "priority": 0
        }),
        json!({"work_key": "file-task"}),
    );
    let claim_args = json!({"capabilities": [], "lease_seconds": 3600,
                            "request_id": "private-file-claim-receipt"});
    let claimed = direct(&case, ACTOR, &[Work], "claim_next_task", &claim_args);
    let claim = success(&claimed);
    assert_eq!(claim["task_ref"]["id"], id(&task));
    let claim_secret = claim["token"]
        .as_str()
        .filter(|token| !token.is_empty())
        .unwrap();
    let status_args = json!({"task_id": id(&task), "attempt_id": claim["attempt_id"]});
    assert_eq!(
        read_value(&direct(
            &case,
            ACTOR,
            &[Read],
            "get_claim_status",
            &status_args
        ))["status"],
        "current"
    );
    let feed = case.events().await;

    let host_file = case.root.join("host-only.md");
    let host_body = "This is real host data outside the vault";
    fs::write(&host_file, host_body).unwrap();
    let foreign = initialized();
    let other_vault = VaultStore::open(&foreign.vault)
        .unwrap()
        .info()
        .unwrap()
        .vault_id;
    let mut foreign_ref = claim["task_ref"].clone();
    foreign_ref["vault_id"] = json!(other_vault);
    let task_path = item_path(&task);
    for (argument, code) in [
        (json!(host_file.to_str().unwrap()), "NOT_FOUND"),
        (json!(format!("/tasks/..{task_path}")), "VALIDATION_ERROR"),
        (json!(task_path.trim_start_matches('/')), "VALIDATION_ERROR"),
        (
            json!(format!("/goals/{}.md", id(&task))),
            "VALIDATION_ERROR",
        ),
        (json!(format!("/history/{}/999.md", id(&task))), "NOT_FOUND"),
        (
            json!(format!("/history/{}/0.md", id(&task))),
            "VALIDATION_ERROR",
        ),
        (json!({"id": id(&task)}), "VALIDATION_ERROR"),
        (foreign_ref, "VALIDATION_ERROR"),
    ] {
        let args = json!({"path": argument});
        assert_error(&dispatch_read(&case, "read_text", &args), code);
        assert_error(&checked(&case, READ_TEXT, &args, &[Read]).await, code);
    }
    let host_list = json!({"pattern": format!("{}/*", case.root.display())});
    assert_error(&dispatch_read(&case, "list_paths", &host_list), "NOT_FOUND");
    assert_error(
        &checked(&case, LIST_PATHS, &host_list, &[Read]).await,
        "NOT_FOUND",
    );

    let mut public_views = vec![
        read_path(&case, "/index.md"),
        read_path(&case, "/tasks/index.md"),
    ];
    for (argument, path) in [
        (json!(task_path), task_path.clone()),
        (claim["task_ref"].clone(), history_path(&claim["task_ref"])),
    ] {
        let args = json!({"path": argument});
        let reply = checked(&case, READ_TEXT, &args, &[Read]).await;
        assert_document(read_value(&reply), &path, &claim["task"]);
        public_views.push(reply);
    }
    for reply in public_views {
        read_value(&reply);
        let encoded = reply.to_string();
        for private in [
            claim_secret,
            "private-file-claim-receipt",
            case.vault.to_str().unwrap(),
        ] {
            assert!(!encoded.contains(private), "file view exposed private data");
        }
    }
    assert_eq!(fs::read_to_string(host_file).unwrap(), host_body);
    assert_eq!(case.get(id(&task), None).await["ref"], claim["task_ref"]);
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_032_checks_read_grants_and_callback_signatures() {
    let case = initialized();
    for (operation, script, args) in [
        ("read_text", READ_TEXT, json!({"path": "/guidance.md"})),
        ("list_paths", LIST_PATHS, json!({"pattern": "/*"})),
    ] {
        let grants = &[Work, Policy];
        assert_error(
            &checked(&case, script, &args, grants).await,
            "CAPABILITY_DENIED",
        );
        assert_error(
            &direct(&case, EDITOR, grants, operation, &args),
            "CAPABILITY_DENIED",
        );
    }
    let feed = case.events().await;
    for call in ["ctx.read_text(17)", "ctx.list_paths('/*', limit='1')"] {
        assert_typing_failure(&case, call).await;
    }
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_033_searches_current_titles_and_bodies_literally_with_exact_paged_hits() {
    let case = initialized();
    let long_body = format!("{} {PHRASE} {}", "🌿é".repeat(1500), "tail ".repeat(1500));
    let body_hit = seed(
        &case,
        Work,
        "observation",
        "search-body",
        json!({}),
        json!({"body": long_body}),
    );
    let body_hit = case
        .ok(
            EDITOR,
            &[Work],
            REVISE,
            &edit(&body_hit, "tag-hit", json!({"tags": ["reviewed"]})),
        )
        .await;
    let title_hit = seed(
        &case,
        Policy,
        "source",
        "search-title",
        source_fields(),
        json!({"title": format!("Recipe {PHRASE}")}),
    );
    let historical = seed(
        &case,
        Work,
        "assessment",
        "search-history",
        json!({"basis": []}),
        json!({"body": PHRASE}),
    );
    case.ok(
        EDITOR,
        &[Work],
        REVISE,
        &edit(&historical, "replace-old-match", json!({"body": EDIT})),
    )
    .await;
    seed(
        &case,
        Work,
        "observation",
        "wildcard-decoy",
        json!({}),
        json!({"body": "café xyz [42]", "summary": PHRASE, "tags": [PHRASE]}),
    );
    let feed = case.events().await;

    let args = json!({"query": PHRASE, "limit": 1});
    let first = dispatch_read(&case, "search_text", &args);
    let first = read_value(&first);
    let cursor = next_cursor(first, true);
    let resume = json!({"query": PHRASE, "limit": 1, "cursor": cursor});
    let second = checked(&case, SEARCH_TEXT, &resume, &[Read]).await;
    let second = read_value(&second);
    next_cursor(second, false);
    let mut seen = BTreeSet::new();
    for page in [first, second] {
        let [hit] = page["items"].as_array().unwrap().as_slice() else {
            panic!("expected one search match per page: {page}");
        };
        let matched = [&body_hit, &title_hit]
            .into_iter()
            .find(|record| record["ref"] == hit["ref"])
            .expect("current matching exact reference");
        assert!(seen.insert(id(matched)));
        let is_long_match = id(matched) == id(&body_hit);
        assert_excerpt(hit, matched, is_long_match);
    }
    assert_eq!(seen.len(), 2);

    for (kind, record) in [("source", &title_hit), ("observation", &body_hit)] {
        let filter = json!({"query": PHRASE, "filters": {"kind": kind}, "limit": 1});
        let direct = dispatch_read(&case, "search_text", &filter);
        let page = read_value(&direct);
        next_cursor(page, false);
        let [hit] = page["items"].as_array().unwrap().as_slice() else {
            panic!("expected one {kind} hit: {page}");
        };
        assert_eq!(hit["ref"], record["ref"]);
        assert_eq!(checked(&case, SEARCH_TEXT, &filter, &[Read]).await, direct);
    }
    for invalid in [
        json!({"query": PHRASE, "filters": {"kind": "source"}, "cursor": cursor}),
        json!({"query": "unrelated phrase", "cursor": cursor}),
        json!({"query": PHRASE, "filters": {"kind": "guidance"}}),
    ] {
        assert_error(
            &dispatch_read(&case, "search_text", &invalid),
            "VALIDATION_ERROR",
        );
        assert_error(
            &checked(&case, SEARCH_TEXT, &invalid, &[Read]).await,
            "VALIDATION_ERROR",
        );
    }
    let absent = dispatch_read(
        &case,
        "search_text",
        &json!({"query": "no matching evidence"}),
    );
    let absent = read_value(&absent);
    assert_eq!(absent["items"], json!([]));
    next_cursor(absent, false);
    assert_eq!(case.events().await, feed);
}

#[tokio::test]
async fn test_cv_033_requires_read_authority_and_a_checked_string_query() {
    let case = initialized();
    let args = json!({"query": PHRASE});
    let grants = &[Work, Policy];
    assert_error(
        &checked(&case, SEARCH_TEXT, &args, grants).await,
        "CAPABILITY_DENIED",
    );
    assert_error(
        &direct(&case, EDITOR, grants, "search_text", &args),
        "CAPABILITY_DENIED",
    );
    assert_typing_failure(&case, "ctx.search_text(17)").await;
    assert_eq!(case.events().await, json!([]));
}

fn initialized() -> VaultCase {
    let case = VaultCase::new();
    VaultStore::initialize(&case.vault).unwrap();
    case
}

fn set_epoch(case: &VaultCase, epoch: &str) {
    let db = Connection::open(case.vault.join("vault.sqlite3")).unwrap();
    assert_eq!(
        db.execute("UPDATE vault_metadata SET instance_epoch = ?1", [epoch])
            .unwrap(),
        1
    );
}

fn seed(
    case: &VaultCase,
    grant: VaultGrant,
    kind: &str,
    request: &str,
    fields: Value,
    options: Value,
) -> Value {
    let args = creation(kind, request, fields, options);
    success(&direct(case, ACTOR, &[grant], "create_item", &args)).clone()
}

fn item_path(record: &Value) -> String {
    let kind = record["item"]["kind"].as_str().unwrap();
    format!("/{kind}s/{}.md", id(record))
}

fn history_path(reference: &Value) -> String {
    let id = reference["id"].as_str().unwrap();
    format!("/history/{id}/{}.md", reference["revision"])
}

fn dispatch_read(case: &VaultCase, operation: &str, args: &Value) -> Value {
    direct(case, EDITOR, &[Read], operation, args)
}

fn read_path(case: &VaultCase, path: &str) -> Value {
    dispatch_read(case, "read_text", &json!({"path": path}))
}

async fn checked(case: &VaultCase, script: &str, args: &Value, grants: &[VaultGrant]) -> Value {
    let report = case.cli(EDITOR, grants, script, args).await;
    assert_eq!(report["receipts"], json!([]));
    assert_eq!(report["unresolved_request_ids"], json!([]));
    report["value"].clone()
}

async fn assert_typing_failure(case: &VaultCase, call: &str) {
    let script = format!("{CREATE}\n{call}");
    let args = creation("observation", "must-not-run", json!({}), json!({}));
    let report = case.execution(EDITOR, &[Read, Work], &script, &args).await;
    assert_eq!(report["status"], "failed", "{report}");
    assert_eq!(report["error"]["code"], "TYPING_ERROR", "{report}");
    assert_eq!(report["receipts"], json!([]));
}

fn read_value(reply: &Value) -> &Value {
    let value = success(reply);
    assert_eq!(reply.get("receipt"), Some(&Value::Null));
    value
}

fn next_cursor(value: &Value, truncated: bool) -> &Value {
    assert_eq!(value["truncated"].as_bool(), Some(truncated), "{value}");
    let cursor = value.get("next_cursor").expect("continuation field");
    if truncated {
        assert!(cursor.as_str().is_some_and(|text| !text.is_empty()));
    } else {
        assert_eq!(cursor, &Value::Null);
    }
    cursor
}

fn assert_document(view: &Value, path: &str, record: &Value) {
    assert_eq!(view["path"], path);
    assert_eq!(view["revision"], record["revision"]);
    next_cursor(view, false);
    let text = view["text"].as_str().expect("rendered Markdown");
    let mut lines = text.split_inclusive('\n');
    assert_eq!(lines.next().unwrap().trim_end_matches(['\r', '\n']), "---");
    let mut header = String::new();
    loop {
        let line = lines.next().expect("closing frontmatter delimiter");
        if line.trim_end_matches(['\r', '\n']) == "---" {
            break;
        }
        header.push_str(line);
    }
    let metadata: Value = serde_json::from_str(&header).expect("JSON frontmatter");
    assert_eq!(metadata["revision"], record["revision"]);
    assert!(metadata.get("body").is_none());
    for key in [
        "id",
        "kind",
        "title",
        "state",
        "fields",
        "updated_by",
        "updated_at",
    ] {
        if let Some(expected) = record.get(key) {
            assert_eq!(&metadata[key], expected, "{path} frontmatter {key}");
        }
    }
    assert_eq!(
        lines.collect::<String>().as_bytes(),
        record["body"].as_str().unwrap().as_bytes()
    );
}

fn assert_excerpt(hit: &Value, record: &Value, truncated: bool) {
    let excerpt = hit["excerpt"].as_str().expect("search excerpt");
    assert!(excerpt.contains(PHRASE));
    assert!(
        ["title", "body"]
            .iter()
            .any(|key| record["item"][key].as_str().unwrap().contains(excerpt)),
        "excerpt must be an exact slice of the matching public title or body"
    );
    assert_eq!(hit["excerpt_truncated"].as_bool(), Some(truncated));
    assert!(
        excerpt.len() <= 1024,
        "excerpt grew to {} bytes",
        excerpt.len()
    );
}
