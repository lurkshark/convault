use std::{collections::BTreeMap, fs};

use vault::{Changes, CheckOutcome, CommitReceipt, Mode, SearchText};

use super::*;

#[test]
fn test_run_008_search_pages_in_the_bound_vault_without_materializing_records() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let competing = root.vault("competing");
    let work = selected.session(ACTOR, Mode::Work);
    let read = selected.session(ACTOR, Mode::Read);
    let mut expected = [
        work.add_observation(observation("first", "The retry fingerprint was captured"))
            .unwrap()
            .item
            .id,
        work.add_observation(observation("second", "A retry fingerprint appeared again"))
            .unwrap()
            .item
            .id,
    ];
    expected.sort();
    work.add_observation(observation("unrelated", "A different incident"))
        .unwrap();
    competing
        .session(ACTOR, Mode::Work)
        .add_observation(observation(
            "foreign",
            "The retry fingerprint was captured elsewhere",
        ))
        .unwrap();
    let mut runtime = Runtime::new().unwrap();
    let output = exec(
        &mut runtime,
        &read,
        r#"
import context
first = context.search_text('retry fingerprint', kind='observation', limit=1)
second = context.search_text(query='retry fingerprint', kind='observation',
                             cursor=first['next_cursor'], limit=1)
[first, second]
"#,
        json!({}),
    );
    let pages = output
        .execution
        .result
        .expect("bounded search across two pages")
        .value;
    let mut found = std::array::from_fn::<_, 2, _>(|index| {
        assert_eq!(pages[index]["items"].as_array().unwrap().len(), 1);
        let summary = &pages[index]["items"][0];
        assert!(summary.get("body").is_none());
        summary["id"].as_str().unwrap().to_owned()
    });
    found.sort();
    assert_eq!(found, expected);
    assert_eq!(pages[0]["has_more"], true);
    assert!(pages[0]["next_cursor"].is_string());
    assert_eq!(pages[1]["has_more"], false);
    assert_eq!(output.metadata.host_calls, 2);
    assert_eq!(
        output.metadata.returned_bytes,
        pages
            .as_array()
            .unwrap()
            .iter()
            .map(|page| serde_json::to_vec(page).unwrap().len())
            .sum::<usize>()
    );
    assert!(
        read.materializations(&output.metadata.invocation_id)
            .unwrap()
            .events
            .is_empty()
    );

    let cursor = pages[0]["next_cursor"].as_str().unwrap();
    assert!(matches!(
        competing
            .session(ACTOR, Mode::Read)
            .search_text(SearchText {
                query: "retry fingerprint".into(),
                kind: Some(vault::RecordKind::Observation),
                goal_id: None,
                cursor: Some(cursor.into()),
                limit: 1,
            }),
        Err(vault::VaultError::ValidationError { field: "cursor" })
    ));
    let bad_cursor = exec(
        &mut runtime, &competing.session(ACTOR, Mode::Read),
        "import context\ncontext.search_text('retry fingerprint', kind='observation', cursor=args['cursor'])",
        json!({"cursor": cursor}),
    ).execution.result.expect_err("the search cursor is vault-bound");
    assert_eq!(bad_cursor.code, "VALIDATION_ERROR");
    assert_eq!(bad_cursor.details["field"], "cursor");
    let bad_limit = exec(
        &mut runtime,
        &read,
        "import context\ncontext.search_text('retry fingerprint', limit=201)",
        json!({}),
    )
    .execution
    .result
    .expect_err("search enforces the vault page limit");
    assert_eq!(bad_limit.code, "VALIDATION_ERROR");
    assert_eq!(bad_limit.details["field"], "limit");
}

#[test]
fn test_run_008_direct_and_virtual_reads_share_revision_identity_and_byte_accounting() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let competing = root.vault("competing");
    let work = selected.session(ACTOR, Mode::Work);
    let read = selected.session(ACTOR, Mode::Read);
    let initial = work
        .add_observation(observation("retry", "Le café a expiré\nRetry completed."))
        .unwrap()
        .item;
    let archived = work
        .set_observation_state(vault::SetObservationState {
            item_id: initial.id.clone(),
            expected_revision: initial.revision,
            state: vault::ObservationState::Archived,
            request_id: "archive".into(),
        })
        .unwrap()
        .item;
    let foreign = competing
        .session(ACTOR, Mode::Work)
        .add_observation(observation("retry", "Foreign vault body"))
        .unwrap()
        .item;
    let before = read.changes(Changes::default()).unwrap();
    let history = format!("/history/{}/{}.md", initial.id, initial.revision);
    let mut runtime = Runtime::new().unwrap();
    let output = exec(
        &mut runtime,
        &read,
        r#"
from pathlib import Path
import context
root = context.read_text('/index.md')
os_root = Path('/index.md').read_text()
text = Path(args['history']).read_text()
direct = context.read_text(path=args['history'])
excerpt = context.read_text(args['history'], 1, end_line=1)
exact = context.read_item(item_id=args['id'], revision=args['revision'])
current = context.read_item(args['id'])
assert type(exact) is dict and type(text) is str
{'root': root, 'os_root': os_root, 'text': text, 'direct': direct,
 'excerpt': excerpt, 'exact': exact, 'current': current}
"#,
        json!({"history": history, "id": initial.id, "revision": initial.revision,
    "invocation_id": "forged", "vault": root.0.join("competing")}),
    );
    let value = output
        .execution
        .result
        .expect("both retrieval paths use the selected vault")
        .value;
    assert_eq!(value["root"], value["os_root"]);
    assert!(
        value["root"]
            .as_str()
            .unwrap()
            .contains("/observations/index.md")
    );
    assert_eq!(value["text"], value["direct"]);
    let text = value["text"].as_str().unwrap();
    assert!(text.contains(&initial.body));
    assert!(text.contains(&history));
    assert_eq!(value["excerpt"], text.split_inclusive('\n').next().unwrap());
    assert_eq!(value["exact"], json!(initial));
    assert_eq!(value["current"], json!(archived));

    assert_eq!(output.metadata.host_calls, 7);
    assert_eq!(
        output.metadata.result_bytes,
        serde_json::to_vec(&value).unwrap().len()
    );
    let bytes = value
        .as_object()
        .unwrap()
        .values()
        .map(|value| {
            value
                .as_str()
                .map_or_else(|| serde_json::to_vec(value).unwrap().len(), str::len)
        })
        .sum::<usize>();
    assert_eq!(output.metadata.returned_bytes, bytes);
    assert!(!output.metadata.invocation_id.is_empty());
    assert_ne!(output.metadata.invocation_id, "forged");

    let deliveries = read
        .materializations(&output.metadata.invocation_id)
        .unwrap();
    assert_eq!(deliveries.distinct_revisions, 2);
    assert_eq!(deliveries.events.len(), 5);
    for (event, revision, bytes) in deliveries
        .events
        .iter()
        .zip([
            (initial.revision, text.len()),
            (initial.revision, text.len()),
            (initial.revision, value["excerpt"].as_str().unwrap().len()),
            (
                initial.revision,
                serde_json::to_vec(&value["exact"]).unwrap().len(),
            ),
            (
                archived.revision,
                serde_json::to_vec(&value["current"]).unwrap().len(),
            ),
        ])
        .map(|(event, (revision, bytes))| (event, revision, bytes))
    {
        assert_eq!(event.actor, ACTOR);
        assert_eq!(event.invocation_id, output.metadata.invocation_id);
        assert_eq!(event.content.item_id, initial.id);
        assert_eq!(event.content.revision, revision);
        assert_eq!(event.content.bytes, bytes);
    }
    assert_eq!(
        deliveries.events[2].content.line_range,
        Some(vault::LineRange {
            start_line: 1,
            end_line: 1
        })
    );
    assert!(read.materializations("forged").unwrap().events.is_empty());
    assert!(
        competing
            .session(ACTOR, Mode::Read)
            .materializations(&output.metadata.invocation_id)
            .unwrap()
            .events
            .is_empty()
    );
    assert_eq!(read.changes(Changes::default()).unwrap(), before);
    assert!(output.execution.receipts.is_empty());

    let discarded = exec(
        &mut runtime,
        &read,
        "from pathlib import Path\nimport context\ncontext.read_item(args['id'])\nPath(args['history']).read_text()\nNone",
        json!({"id": initial.id, "history": history}),
    );
    assert!(discarded.execution.result.unwrap().value.is_null());
    assert_eq!(discarded.metadata.result_bytes, 4);
    assert_eq!(
        discarded.metadata.returned_bytes,
        text.len() + serde_json::to_vec(&value["current"]).unwrap().len()
    );
    assert_ne!(
        discarded.metadata.invocation_id,
        output.metadata.invocation_id
    );

    let limited = runtime.execute_with_metadata(
        &read,
        "import context\nfrom pathlib import Path\ncontext.read_text('/index.md')\nPath('/index.md').read_text()",
        object(json!({})),
        Limits { max_host_calls: 1, ..Limits::default() },
    );
    let error = limited
        .execution
        .result
        .expect_err("virtual and direct reads spend the same budget");
    assert_eq!(error.code, "LIMIT_EXCEEDED");
    assert_eq!(error.details["resource"], "host_calls");
    assert_eq!(limited.metadata.host_calls, 1);
    assert_eq!(
        limited.metadata.returned_bytes,
        value["root"].as_str().unwrap().len()
    );
    assert_eq!(limited.metadata.result_bytes, 0);

    let foreign_path = format!("/observations/{}.md", foreign.id);
    for source in [
        "import context\ncontext.read_text(args['path'])",
        "from pathlib import Path\nPath(args['path']).read_text()",
    ] {
        let error = exec(&mut runtime, &read, source, json!({"path": foreign_path}))
            .execution
            .result
            .expect_err("cannot reach the competing vault");
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(error.details["item_id"], foreign.id);
    }
}

#[test]
fn test_run_008_denies_guest_os_writes_host_paths_and_unbounded_markdown() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let policy = vault.session(ACTOR, Mode::Policy);
    let host = root.0.join("host-file.md");
    fs::write(&host, "host-only contents").unwrap();
    let observation = policy
        .add_observation(observation(
            "oversized",
            &"é".repeat(views::MAX_MARKDOWN_BYTES),
        ))
        .unwrap()
        .item;
    let path = format!("/observations/{}.md", observation.id);
    let mut runtime = Runtime::new().unwrap();
    for source in [
        "import context\ncontext.read_text(args['path'])",
        "from pathlib import Path\nPath(args['path']).read_text()",
    ] {
        let oversized = exec(&mut runtime, &policy, source, json!({"path": path}));
        let error = oversized
            .execution
            .result
            .expect_err("oversized Markdown is refused");
        assert_eq!(error.code, "TEXT_LIMIT_EXCEEDED");
        assert_eq!(error.details["path"], path);
        assert_eq!(error.details["max_bytes"], views::MAX_MARKDOWN_BYTES);
        assert_eq!(oversized.metadata.returned_bytes, 0);
    }

    let bounded = exec(
        &mut runtime,
        &policy,
        "import context\ncontext.read_text(args['path'], 1, 1)",
        json!({"path": path}),
    )
    .execution
    .result
    .expect("an initial line fits")
    .value;
    assert!(bounded.as_str().unwrap().contains(&observation.title));
    let root_before = exec(
        &mut runtime,
        &policy,
        "import context\ncontext.read_text('/index.md')",
        json!({}),
    )
    .execution
    .result
    .unwrap()
    .value;
    for source in [
        "from pathlib import Path\nPath('/index.md').write_text('altered')",
        "from pathlib import Path\nPath(args['host']).read_text()",
        "from pathlib import Path\nPath('/observations/../../host-file.md').read_text()",
        "from pathlib import Path\nPath('/index.md').unlink()",
        "import context\ncontext.execute_sql('SELECT 1')",
        "import context\ncontext.read_text('/index.md', vault=args['host'])",
        "import context\ncontext.read_text('/index.md', invocation_id='forged')",
    ] {
        let denied = exec(&mut runtime, &policy, source, json!({"host": host}));
        assert!(denied.execution.result.is_err(), "{source}");
        assert!(denied.execution.receipts.is_empty());
        assert_eq!(denied.metadata.returned_bytes, 0, "{source}");
    }
    let direct_traversal = exec(
        &mut runtime,
        &policy,
        "import context\ncontext.read_text('/observations/../index.md')",
        json!({}),
    )
    .execution
    .result
    .expect_err("direct virtual paths reject traversal");
    assert_eq!(direct_traversal.code, "VALIDATION_ERROR");
    assert_eq!(direct_traversal.details["field"], "path");
    assert_eq!(fs::read_to_string(&host).unwrap(), "host-only contents");
    let root_after = exec(
        &mut runtime,
        &policy,
        "from pathlib import Path\nPath('/index.md').read_text()",
        json!({}),
    )
    .execution
    .result
    .unwrap()
    .value;
    assert_eq!(root_after, root_before);
}

#[test]
fn test_run_008_record_check_is_attributed_and_replayable_through_guest() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let target = work
        .add_observation(observation("target", "The original trace"))
        .unwrap()
        .item;
    let evidence = work
        .add_observation(observation("rerun", "The later reproduction"))
        .unwrap()
        .item;
    let source = r#"
import context
context.record_check(
    item_id=args['id'], expected_content_revision=args['revision'],
    outcome='contradicted', method='Reproduce checkout', scope='freshness',
    evidence_ids=[args['evidence']], note='The endpoint has moved', request_id='recheck')
"#;
    let args =
        json!({"id": target.id, "revision": target.content_revision, "evidence": evidence.id});
    let mut runtime = Runtime::new().unwrap();
    let forged = source.replace(
        "note=",
        "actor='forged', reported_at='2000-01-01T00:00:00Z', note=",
    );
    let err = exec(&mut runtime, &work, &forged, args.clone())
        .execution
        .result
        .expect_err("host attribution cannot be passed as guest keywords");
    assert_eq!(err.code, "GUEST_ERROR");
    let denied = exec(
        &mut runtime,
        &vault.session(ACTOR, Mode::Read),
        source,
        args.clone(),
    )
    .execution
    .result
    .expect_err("a check is a semantic write");
    assert_eq!(denied.code, "CAPABILITY_DENIED");
    assert_eq!(denied.details["operation"], "record_check");
    assert!(
        work.list_check_reports(&target.id, target.content_revision)
            .unwrap()
            .is_empty()
    );

    let first = exec(&mut runtime, &work, source, args.clone());
    let check = first.execution.result.unwrap().value;
    let stored = work
        .list_check_reports(&target.id, target.content_revision)
        .unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].actor, ACTOR);
    assert_eq!(stored[0].outcome, CheckOutcome::Contradicted);
    assert_eq!(stored[0].scope, "freshness");
    assert_eq!(stored[0].evidence_ids, [evidence.id]);
    assert!(!stored[0].reported_at.is_empty());
    assert_eq!(check, json!(stored[0]));
    assert_eq!(work.read_item(&target.id, None).unwrap(), target);
    assert_eq!(
        first.execution.receipts,
        [CommitReceipt {
            operation: "record_check",
            request_id: "recheck".into(),
            replayed: false,
        }]
    );
    let replay = exec(&mut runtime, &work, source, args);
    assert_eq!(replay.execution.result.unwrap().value, check);
    assert_eq!(
        replay.execution.receipts,
        [CommitReceipt {
            operation: "record_check",
            request_id: "recheck".into(),
            replayed: true,
        }]
    );
    assert_eq!(
        work.list_check_reports(&target.id, target.content_revision)
            .unwrap(),
        stored
    );
}

fn signatures(stub: &str) -> BTreeMap<&str, String> {
    let mut functions = BTreeMap::new();
    let mut lines = stub.lines();
    while let Some(line) = lines.next() {
        let Some(declaration) = line.strip_prefix("def ") else {
            continue;
        };
        let name = declaration.split_once('(').unwrap().0;
        let mut signature = line.to_owned();
        while !signature.contains(": ...") {
            signature.push_str(
                lines
                    .next()
                    .expect("stub declaration ends with an ellipsis body"),
            );
        }
        assert!(
            functions.insert(name, normalized(&signature)).is_none(),
            "duplicate declaration for {name}"
        );
    }
    functions
}

fn normalized(signature: &str) -> String {
    signature
        .trim()
        .trim_end_matches(": ...")
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect()
}

#[test]
fn test_run_008_describe_and_stubs_expose_the_callable_handoff_signatures() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let read = vault.session(ACTOR, Mode::Read);
    let mut runtime = Runtime::new().unwrap();
    let stubs = Runtime::guest_stubs();
    let declarations = signatures(&stubs.context);
    let handoff = fs::read_to_string("../../handoff/contracts/context_api.pyi").unwrap();
    for (name, expected) in signatures(&handoff) {
        assert_eq!(
            declarations.get(name),
            Some(&expected),
            "handoff signature for {name}"
        );
    }
    assert!(
        stubs
            .prelude
            .lines()
            .any(|line| normalized(line) == "args:dict[str,Any]")
    );

    let discovery = exec(
        &mut runtime,
        &read,
        r#"
import context
operations = context.describe()['operations']
details = {}
for name in operations:
    assert getattr(context, name) is not None
    details[name] = context.describe(topic=name)['signature']
{'operations': operations, 'details': details, 'args_injected': type(args) is dict}
"#,
        json!({"sample": true}),
    )
    .execution
    .result
    .unwrap()
    .value;
    assert_eq!(discovery["args_injected"], true);
    let operation_names = discovery["operations"].as_array().unwrap();
    assert_eq!(operation_names.len(), declarations.len());
    for (name, declaration) in declarations {
        assert!(
            operation_names.contains(&json!(name)),
            "undiscoverable stub {name}"
        );
        assert_eq!(
            normalized(discovery["details"][name].as_str().unwrap()),
            declaration
        );
    }
}
