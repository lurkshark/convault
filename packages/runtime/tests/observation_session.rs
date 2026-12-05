mod support;

use runtime::{Execution, ExecutionError, Limits, Runtime};
use serde_json::{Value, json};
use support::{TestDirectory, object};
use vault::{AddObservation, Mode, SourceRef, VaultSession};

const ACTOR: &str = "planner:checkout";
const TITLE: &str = "Sentry checkout timeout";
const BODY: &str = "Le paiement a expiré\n  at the payment gateway";
const REQUEST: &str = "capture-checkout-timeout";
const CAPTURE: &str = r#"
import context
context.add_observation(
    title=args['title'], body=args['body'], source=args['source'],
    source_version=args['version'], request_id=args['request_id'],
)
"#;

fn capture(request_id: &str) -> AddObservation {
    AddObservation {
        title: TITLE.into(),
        body: BODY.into(),
        source: SourceRef {
            service: "sentry".into(),
            namespace: "acme/checkout".into(),
            object_type: "event".into(),
            object_id: "CHECKOUT-42".into(),
        },
        source_version: Some("event-456".into()),
        capture_selector: "full".into(),
        captured_at: None,
        source_occurred_at: None,
        source_url: None,
        is_partial: false,
        request_id: request_id.into(),
    }
}

fn capture_args(input: &AddObservation) -> Value {
    json!({"title": input.title, "body": input.body, "source": input.source,
           "version": input.source_version, "request_id": input.request_id})
}

fn run(
    runtime: &mut Runtime,
    session: &VaultSession<'_>,
    source: &str,
    args: Value,
) -> Result<Execution, ExecutionError> {
    runtime.execute(session, source, object(args), Limits::default())
}

#[test]
fn test_run_001_guest_captures_and_reads_using_v0_2_signatures() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let mut runtime = Runtime::new().expect("open Monty 1.7.0 pool");
    let input = AddObservation {
        capture_selector: "stack-trace".into(),
        captured_at: Some("2026-12-04T10:02:00Z".into()),
        source_occurred_at: Some("2026-12-04T10:01:00Z".into()),
        source_url: Some("https://sentry.example.invalid/events/CHECKOUT-42".into()),
        is_partial: true,
        ..capture(REQUEST)
    };
    let result = run(
        &mut runtime,
        &work,
        r#"
import context
added = context.add_observation(
    request_id=args['request_id'], source=args['source'], title=args['title'],
    source_url=args['source_url'], body=args['body'], is_partial=args['is_partial'],
    captured_at=args['captured_at'], capture_selector=args['capture_selector'],
    source_occurred_at=args['source_occurred_at'], source_version=args['version'],
)
item_id = added['item']['id']
current = context.read_item(item_id)
exact = context.read_item(item_id, 1)
mixed = context.read_item(item_id, revision=1)
keywords = context.read_item(revision=None, item_id=item_id)
receipt = context.get_receipt(args['request_id'])
{
    'added': added, 'exact': exact, 'receipt': receipt,
    'reads_match': current == exact == mixed == keywords == added['item'],
    'plain': [type(added) is dict, type(added['created']) is bool,
              type(current['revision']) is int, type(current['payload']['source']) is dict,
              type(current['links']) is list, type(receipt) is dict],
    'empty_receipt': context.get_receipt(request_id='never-written') is None,
}
"#,
        json!({"title": input.title, "body": input.body, "source": input.source,
               "version": input.source_version, "request_id": input.request_id,
               "source_url": input.source_url, "captured_at": input.captured_at,
               "source_occurred_at": input.source_occurred_at, "is_partial": input.is_partial,
               "capture_selector": input.capture_selector}),
    )
    .expect("capture and read through context");

    let receipt = work
        .get_receipt(REQUEST)
        .unwrap()
        .expect("committed receipt");
    let item = work.read_item(&receipt.result.item.id, Some(1)).unwrap();
    assert!(receipt.result.created);
    assert_eq!(item.created_by, ACTOR);
    assert_eq!(item.title, input.title);
    assert_eq!(item.body, input.body);
    assert_eq!(item.payload.source, input.source);
    assert_eq!(item.payload.source_version, "event-456");
    assert_eq!(item.payload.capture_selector, input.capture_selector);
    assert_eq!(item.payload.captured_at, input.captured_at);
    assert_eq!(item.payload.source_occurred_at, input.source_occurred_at);
    assert_eq!(item.payload.source_url, input.source_url);
    assert!(item.payload.is_partial);
    assert_eq!(
        result.value,
        json!({
            "added": receipt.result,
            "exact": item,
            "receipt": receipt,
            "reads_match": true,
            "plain": [true, true, true, true, true, true],
            "empty_receipt": true,
        })
    );
}

#[test]
fn test_run_001_rejects_invalid_arguments_before_capture() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let mut runtime = Runtime::new().expect("open Monty 1.7.0 pool");
    let invalid_calls = [
        ("unknown keyword", "**fields, unexpected=True"),
        ("duplicate keyword", "title='duplicate', **fields"),
        (
            "missing title",
            "body=args['body'], source=args['source'], request_id=args['request_id'], source_version=args['version']",
        ),
        (
            "missing request ID",
            "title=args['title'], body=args['body'], source=args['source'], source_version=args['version']",
        ),
        (
            "positional title",
            "args['title'], body=args['body'], source=args['source'], request_id=args['request_id'], source_version=args['version']",
        ),
        ("forged actor", "**fields, actor='imposter'"),
        (
            "forged timestamp",
            "**fields, created_at='2000-01-01T00:00:00Z'",
        ),
        ("forged revision", "**fields, revision=99"),
        ("vault override", "**fields, vault=args['vault']"),
    ];
    let other = root.vault("other");
    for (index, (reason, arguments)) in invalid_calls.into_iter().enumerate() {
        let input = AddObservation {
            source_version: Some(format!("event-{index}")),
            ..capture(&format!("invalid-{index}"))
        };
        let source = format!(
            "import context\nfields = {{'title': args['title'], 'body': args['body'], \
             'source': args['source'], 'request_id': args['request_id'], \
             'source_version': args['version']}}\ncontext.add_observation({arguments})"
        );
        let mut args = capture_args(&input);
        args["vault"] = json!(root.0.join("other"));
        let error = run(&mut runtime, &work, &source, args).expect_err(reason);
        assert_eq!(error.code, "GUEST_ERROR", "{reason}: {error:?}");
        assert!(
            work.get_receipt(&input.request_id).unwrap().is_none(),
            "{reason}"
        );
        assert!(
            other
                .session(ACTOR, Mode::Read)
                .get_receipt(&input.request_id)
                .unwrap()
                .is_none(),
            "{reason}"
        );
        assert!(
            work.add_observation(input).unwrap().created,
            "{reason} committed a capture"
        );
    }

    for call in [
        "context.read_item()",
        "context.read_item('x', item_id='x')",
        "context.read_item('x', unexpected=True)",
        "context.get_receipt()",
        "context.get_receipt('x', request_id='x')",
        "context.get_receipt('x', unexpected=True)",
    ] {
        let error = run(
            &mut runtime,
            &work,
            &format!("import context\n{call}"),
            json!({}),
        )
        .expect_err(call);
        assert_eq!(error.code, "GUEST_ERROR", "{call}: {error:?}");
    }
}

#[test]
fn test_run_001_vault_actor_and_authority_come_from_the_host() {
    let root = TestDirectory::new();
    let selected = root.vault("selected");
    let other = root.vault("other");
    let mut runtime = Runtime::new().expect("open Monty 1.7.0 pool");
    let input = capture(REQUEST);
    let competing = other
        .session(ACTOR, Mode::Policy)
        .add_observation(input.clone())
        .unwrap();
    let work = selected.session(ACTOR, Mode::Work);
    let mut arguments = capture_args(&input);
    arguments["vault"] = json!(root.0.join("other"));
    arguments["actor"] = json!("imposter");
    arguments["mode"] = json!("policy");

    let read = selected.session(ACTOR, Mode::Read);
    let denied =
        run(&mut runtime, &read, CAPTURE, arguments.clone()).expect_err("read mode cannot write");
    assert_eq!(denied.code, "CAPABILITY_DENIED");
    assert_eq!(denied.details["operation"], "add_observation");
    assert!(work.get_receipt(REQUEST).unwrap().is_none());

    let created = run(&mut runtime, &work, CAPTURE, arguments).expect("capture in selected vault");
    let receipt = work.get_receipt(REQUEST).unwrap().unwrap();
    assert_eq!(created.value, json!(receipt.result));
    assert!(receipt.result.created);
    assert_eq!(receipt.actor, ACTOR);
    assert_eq!(receipt.result.item.created_by, ACTOR);
    assert_ne!(receipt.result.item.id, competing.item.id);
    assert!(
        selected
            .session("imposter", Mode::Read)
            .get_receipt(REQUEST)
            .unwrap()
            .is_none()
    );
    let blank = run(
        &mut runtime,
        &selected.session("another-planner", Mode::Read),
        "import context\ncontext.get_receipt(request_id=args['key'])",
        json!({"key": REQUEST}),
    )
    .expect("check another actor's receipt namespace");
    assert_eq!(blank.value, Value::Null);

    let missing = run(
        &mut runtime,
        &read,
        "import context\ncontext.read_item(args['id'])",
        json!({"id": competing.item.id, "vault": root.0.join("other")}),
    )
    .expect_err("cannot read the competing vault's item");
    assert_eq!(missing.code, "NOT_FOUND");
    assert_eq!(missing.details["item_id"], competing.item.id);
}

#[test]
fn test_run_001_preserves_vault_error_codes_and_subjects() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let input = capture(REQUEST);
    let first = work
        .add_observation(input.clone())
        .expect("seed an observation");
    let mut runtime = Runtime::new().expect("open Monty 1.7.0 pool");

    let error = run(
        &mut runtime,
        &work,
        "import context\ncontext.read_item(args['id'], 2)",
        json!({"id": first.item.id}),
    )
    .expect_err("missing revision");
    assert_eq!(error.code, "NOT_FOUND");
    assert_eq!(error.details["item_id"], first.item.id);
    assert_eq!(error.details["revision"], 2);

    let mut invalid_source = capture("invalid-source");
    invalid_source.source.namespace.clear();
    let error = run(&mut runtime, &work, CAPTURE, capture_args(&invalid_source))
        .expect_err("empty source namespace");
    assert_eq!(error.code, "VALIDATION_ERROR");
    assert_eq!(error.details["field"], "source.namespace");

    let source_conflict = AddObservation {
        body: "Contradictory evidence at the same source version".into(),
        ..capture("conflict")
    };
    let error = run(&mut runtime, &work, CAPTURE, capture_args(&source_conflict))
        .expect_err("same capture identity with a different body");
    assert_eq!(error.code, "SOURCE_VERSION_CONFLICT");
    assert_eq!(error.details["item_id"], first.item.id);
    assert!(work.get_receipt("conflict").unwrap().is_none());

    let request_conflict = AddObservation {
        title: "Changed request".into(),
        ..input
    };
    let error = run(
        &mut runtime,
        &work,
        CAPTURE,
        capture_args(&request_conflict),
    )
    .expect_err("successful request key reused with different arguments");
    assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
    assert_eq!(error.details["request_id"], REQUEST);
    assert_eq!(work.get_receipt(REQUEST).unwrap().unwrap().result, first);

    let caught = run(
        &mut runtime,
        &work,
        r#"
import context
diagnostic = None
try:
    context.read_item(args['id'], 2)
except RuntimeError as error:
    diagnostic = str(error)
diagnostic
"#,
        json!({"id": first.item.id}),
    )
    .expect("guest can catch a structured vault failure");
    let diagnostic: Value = serde_json::from_str(caught.value.as_str().expect("exception message"))
        .expect("guest exception carries a JSON diagnostic");
    assert_eq!(diagnostic["code"], "NOT_FOUND");
    assert_eq!(diagnostic["details"]["item_id"], first.item.id);
    assert_eq!(diagnostic["details"]["revision"], 2);
    assert!(
        diagnostic["message"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
}

#[test]
fn test_run_002_fresh_globals_plain_json_prints_and_durable_data() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let work = vault.session(ACTOR, Mode::Work);
    let mut runtime = Runtime::new().expect("open Monty 1.7.0 pool");
    let saved = run(
        &mut runtime,
        &work,
        r#"
import context
saved = context.add_observation(title=args['title'], body=args['body'],
                                source=args['source'], request_id=args['request_id'])
print('captured', saved['item']['title'])
print('done', end='!')
saved
"#,
        capture_args(&capture(REQUEST)),
    )
    .expect("persist guest capture and collect prints");
    assert_eq!(saved.stdout, format!("captured {TITLE}\ndone!"));
    assert_eq!(saved.value["created"], true);
    assert_eq!(saved.value["item"]["payload"]["capture_selector"], "full");
    assert_eq!(saved.value["item"]["payload"]["is_partial"], false);
    assert_eq!(saved.value["item"]["payload"]["captured_at"], Value::Null);
    assert_eq!(
        saved.value["item"]["payload"]["source_version"],
        saved.value["item"]["payload"]["content_hash"]
    );

    let read = vault.session(ACTOR, Mode::Read);
    let values = json!([null, false, true, -7, 1.0, 1.25, 9007199254740993_i64, u64::MAX, "café",
                        [null, 0], {"nested": [true, "", {}]}]);
    let second = run(
        &mut runtime,
        &read,
        r#"
try:
    saved
except NameError:
    fresh = True
else:
    fresh = False
import context
item = context.read_item(args['id'])
{'fresh': fresh and 'title' not in args, 'item': item, 'values': args['values'],
 'types': [type(args['values'][1]) is bool, type(args['values'][3]) is int,
           type(args['values'][4]) is float, type(args['values'][7]) is int]}
"#,
        json!({"id": saved.value["item"]["id"], "values": values}),
    )
    .expect("a fresh invocation can recover the original capture");
    assert!(second.stdout.is_empty());
    assert_eq!(
        second.value,
        json!({"fresh": true, "item": saved.value["item"],
        "values": values, "types": [true, true, true, true]})
    );
    assert!(second.value["values"][4].is_f64());
    assert_eq!(second.value["values"][7].as_u64(), Some(u64::MAX));
}

#[test]
fn test_run_002_denies_unsupplied_host_operations() {
    let root = TestDirectory::new();
    let vault = root.vault("selected");
    let session = vault.session(ACTOR, Mode::Policy);
    let host_file = root.0.join("host-only.txt");
    std::fs::write(&host_file, "outside the guest").expect("write host file");
    let mut runtime = Runtime::new().expect("open Monty 1.7.0 pool");
    for source in [
        "import context\nprint('before failure')\ncontext.execute_sql('SELECT 1')",
        "from pathlib import Path\nprint('before failure')\nPath(args['path']).read_text()",
    ] {
        let error = run(&mut runtime, &session, source, json!({"path": host_file}))
            .expect_err("guest cannot invoke an unbound host operation");
        assert_eq!(error.code, "GUEST_ERROR");
        assert_eq!(error.stdout, "before failure\n");
    }
}
