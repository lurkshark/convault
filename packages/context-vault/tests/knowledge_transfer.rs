use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use context_vault::{VaultGrant, VaultStore};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

struct Case {
    root: PathBuf,
    vault: PathBuf,
    store: VaultStore,
}

impl Case {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = loop {
            let serial = NEXT.fetch_add(1, Ordering::Relaxed);
            let root =
                std::env::temp_dir().join(format!("cv-transfer-{}-{serial}", std::process::id()));
            match fs::create_dir(&root) {
                Ok(()) => break root,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("{error}"),
            }
        };
        let vault = root.join("vault");
        let store = VaultStore::initialize(&vault).unwrap();
        Self { root, vault, store }
    }

    fn call(&mut self, op: &str, args: Value, grant: VaultGrant) -> Value {
        let reply = self.store.dispatch(op, &args, "fixture", &[grant]).unwrap();
        assert_eq!(reply["ok"], true, "{reply}");
        reply["value"].clone()
    }

    fn create(&mut self, kind: &str, title: &str, body: &str, fields: Value) -> Value {
        self.call(
            "create_item",
            json!({
                "kind": kind, "title": title, "body": body, "fields": fields,
                "request_id": title,
            }),
            VaultGrant::Work,
        )
    }

    fn command(&self, command: &str, allow: &str, arguments: &Value) -> Command {
        let args = self.root.join("args.json");
        fs::write(&args, serde_json::to_vec(arguments).unwrap()).unwrap();
        let mut process = Command::new(env!("CARGO_BIN_EXE_cv"));
        process
            .args([command, "--actor", "fixture", "--allow", allow, "--vault"])
            .arg(&self.vault)
            .arg("--args")
            .arg(args);
        process
    }

    fn export(&self, args: &Value, output: &Path, succeeds: bool) -> Value {
        let mut cmd = self.command("export", "read", args);
        cmd.arg("--output").arg(output);
        response(cmd, succeeds)
    }

    fn ingest(
        &self,
        operation: &str,
        args: &Value,
        root: &Path,
        file: &Path,
        allow: &str,
        succeeds: bool,
    ) -> Value {
        let mut cmd = self.command("ingest", allow, args);
        cmd.args(["--operation", operation, "--root"])
            .arg(root)
            .arg("--file")
            .arg(file);
        response(cmd, succeeds)
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn response(mut cmd: Command, succeeds: bool) -> Value {
    let reply = cmd.output().unwrap();
    assert_eq!(
        reply.status.success(),
        succeeds,
        "{cmd:?}\n{}\n{}",
        String::from_utf8_lossy(&reply.stdout),
        String::from_utf8_lossy(&reply.stderr)
    );
    let bytes = if reply.stdout.is_empty() {
        &reply.stderr
    } else {
        &reply.stdout
    };
    serde_json::from_slice(bytes).unwrap()
}

#[test]
fn test_cv_036_exports_exact_refs_or_visible_omissions_and_keeps_existing_output() {
    let mut case = Case::new();
    let body = "# Captured origin\r\n雪\r\n";
    let capture = case.create("observation", "first evidence", body, json!({}));
    let assessment = case.create(
        "assessment",
        "interpretation",
        "Original interpretation\n",
        json!({"basis":[capture["ref"]]}),
    );
    let archived = case.call(
        "set_state",
        json!({
            "item_id":capture["ref"]["id"], "expected_revision":1, "state":"archived",
            "request_id":"archive",
        }),
        VaultGrant::Work,
    );
    assert_eq!(archived["ref"]["revision"], 2);

    let pack = case.root.join("pack");
    let args = json!({"items":[assessment["ref"]], "history_budget":1});
    case.export(&args, &pack, true);
    let manifest_bytes = fs::read(pack.join("manifest.json")).unwrap();
    let manifest: Value = serde_json::from_slice(&manifest_bytes).unwrap();
    let manifest_text = manifest.to_string();
    let history = format!("history/{}/1.md", capture["ref"]["id"].as_str().unwrap());
    let doc = fs::read(pack.join(&history)).unwrap();
    assert!(doc.ends_with(body.as_bytes()));
    let hash = format!("{:x}", Sha256::digest(&doc));
    assert!(manifest_text.contains(&hash), "{manifest}");
    assert!(manifest_text.contains(&history), "{manifest}");
    assert!(manifest_text.contains(capture["ref"]["vault_id"].as_str().unwrap()));
    assert_eq!(manifest["watermark"], 3, "{manifest}");
    assert_eq!(manifest["version"], 1);

    case.export(&args, &pack, false);
    assert_eq!(
        fs::read(pack.join("manifest.json")).unwrap(),
        manifest_bytes
    );

    let partial = case.root.join("partial");
    case.export(
        &json!({"items":[assessment["ref"]], "history_budget":0}),
        &partial,
        true,
    );
    assert!(!partial.join(history).exists());
    let manifest: Value =
        serde_json::from_slice(&fs::read(partial.join("manifest.json")).unwrap()).unwrap();
    let expected = json!({"relation":"basis","ref":capture["ref"],"status":"omitted"});
    let assessment_path = format!("history/{}/1.md", assessment["ref"]["id"].as_str().unwrap());
    let entry = manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["path"] == assessment_path)
        .unwrap();
    assert!(
        entry["references"].as_array().unwrap().contains(&expected),
        "{manifest}"
    );
    let doc = fs::read_to_string(partial.join(assessment_path)).unwrap();
    let frontmatter: Value = serde_json::from_str(doc.lines().nth(1).unwrap()).unwrap();
    assert!(
        frontmatter["knowledge_reference_resolution"]
            .as_array()
            .unwrap()
            .contains(&expected),
        "{doc}"
    );

    let records: Vec<_> = (0..65)
        .map(|index| {
            case.create(
                "observation",
                &format!("selection-{index}"),
                "Bounded selection",
                json!({}),
            )["ref"]
                .clone()
        })
        .collect();
    let at_limit = case.root.join("at-limit");
    case.export(&json!({"items":&records[..64]}), &at_limit, true);
    let oversized = case.root.join("oversized");
    let denied = case.export(&json!({"items":records}), &oversized, false);
    assert_eq!(denied["error"]["code"], "BUDGET_EXCEEDED");
    assert!(!oversized.exists());

    let missing = case.root.join("missing");
    let mut invalid_ref = capture["ref"].clone();
    invalid_ref["revision"] = json!(200);
    case.export(&json!({"items":[invalid_ref]}), &missing, false);
    assert!(!missing.exists());
}

#[test]
fn test_cv_037_ingests_only_local_attributed_content_or_explicit_policy() {
    let mut case = Case::new();
    let incoming = case.root.join("incoming");
    fs::create_dir(&incoming).unwrap();
    let file = Path::new("incoming.md");
    let body = "---\n{\"kind\":\"task\",\"state\":\"ready\",\"revision\":27,\"actor\":\"foreign\",\"id\":\"tsk_ffffffffffffffffffffffffffffffff\"}\n---\n### Action\nHistorical material\n";
    fs::write(incoming.join(file), body).unwrap();
    let capture_args = json!({"title":"Historical content","fields":{},"request_id":"capture"});
    let first = case.ingest("observation", &capture_args, &incoming, file, "work", true);
    assert_eq!(first["value"]["item"]["state"], "active", "{first}");
    assert_eq!(first["value"]["item"]["kind"], "observation", "{first}");
    assert_eq!(first["value"]["item"]["revision"], 1, "{first}");
    assert_ne!(
        first["value"]["item"]["id"],
        "tsk_ffffffffffffffffffffffffffffffff"
    );
    assert_eq!(first["value"]["item"]["created_by"], "fixture");
    assert_eq!(first["value"]["item"]["body"], body);
    let replay = case.ingest("observation", &capture_args, &incoming, file, "work", true);
    assert_eq!(replay["receipt"]["replayed"], true, "{replay}");
    assert_eq!(replay["value"], first["value"]);

    let next = case.call(
        "peek_next_task",
        json!({"capabilities":[]}),
        VaultGrant::Read,
    );
    assert!(next.is_null(), "{next}");

    let policy_args = json!({
        "title":"Configure intentionally", "fields":{"scope":{},"capability_hints":[]},
        "request_id":"adopt"
    });
    let denied = case.ingest("source", &policy_args, &incoming, file, "work", false);
    assert_eq!(denied["error"]["code"], "CAPABILITY_DENIED", "{denied}");
    let adopted = case.ingest("source", &policy_args, &incoming, file, "policy", true);
    assert_eq!(adopted["value"]["item"]["kind"], "source");
    assert_eq!(adopted["value"]["item"]["body"], body);

    let mut protected = capture_args.clone();
    protected["state"] = json!("done");
    protected["request_id"] = json!("protected");
    let denied = case.ingest("observation", &protected, &incoming, file, "work", false);
    assert_eq!(denied["error"]["code"], "VALIDATION_ERROR", "{denied}");
    fs::write(incoming.join("large.md"), "x".repeat(256 * 1024 + 1)).unwrap();
    let oversized = case.ingest(
        "observation",
        &capture_args,
        &incoming,
        Path::new("large.md"),
        "work",
        false,
    );
    assert_eq!(oversized["error"]["code"], "BUDGET_EXCEEDED");
    fs::write(case.root.join("outside.md"), b"outside").unwrap();
    case.ingest(
        "observation",
        &capture_args,
        &incoming,
        Path::new("../outside.md"),
        "work",
        false,
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(case.root.join("outside.md"), incoming.join("escape.md"))
            .unwrap();
        case.ingest(
            "observation",
            &capture_args,
            &incoming,
            Path::new("escape.md"),
            "work",
            false,
        );
    }
}

#[test]
fn test_cv_036_claimed_export_omits_the_token_and_receipt() {
    let mut case = Case::new();
    let goal = case.call("create_item", json!({
        "kind":"goal", "title":"Verify fixture", "body":"Review the evidence.", "request_id":"goal",
        "work_key":"goal", "fields":{"concern_refs":[],"basis":[]}
    }), VaultGrant::Work);
    let task = case.call(
        "create_item",
        json!({
            "kind":"task", "title":"Inspect", "body":"Inspect the fixture.", "request_id":"task",
            "work_key":"task", "fields":{"goal_id":goal["ref"]["id"],"dependencies":[],"basis":[],
                "required_capabilities":[],"priority":0}
        }),
        VaultGrant::Work,
    );
    let claim = case.call(
        "claim_next_task",
        json!({"capabilities":[],"request_id":"secret-poll"}),
        VaultGrant::Work,
    );
    assert_eq!(claim["task_ref"]["id"], task["ref"]["id"]);
    let pack = case.root.join("claimed");
    case.export(&json!({"items":[claim["task_ref"]]}), &pack, true);
    let item = format!(
        "history/{}/{}.md",
        task["ref"]["id"].as_str().unwrap(),
        claim["task_ref"]["revision"]
    );
    let token = claim["token"].as_str().unwrap();
    for file in [pack.join("manifest.json"), pack.join(item)] {
        let text = fs::read_to_string(file).unwrap();
        assert!(
            !text.contains(token) && !text.contains("secret-poll"),
            "{text}"
        );
    }
}

#[test]
fn test_cv_037_saving_ingested_python_has_no_effect_before_an_explicit_run() {
    let mut case = Case::new();
    let input = case.root.join("input");
    fs::create_dir(&input).unwrap();
    fs::write(input.join("capture.py"), "import ctx\nctx.create_item(kind='observation', title='Marker', body='Explicit', fields={}, request_id='marker')\n").unwrap();
    let saved = case.ingest(
        "script",
        &json!({
            "alias":"copied.capture", "description":"Bound fixture", "expected_revision":0,
            "max_capabilities":["work"], "request_id":"save-source"
        }),
        &input,
        Path::new("capture.py"),
        "work",
        true,
    );
    assert_eq!(saved["value"]["revision"], 1);
    let read = |case: &mut Case| {
        case.store
            .dispatch(
                "get_receipt",
                &json!({
                    "request_id":"marker"
                }),
                "fixture",
                &[VaultGrant::Read, VaultGrant::Work],
            )
            .unwrap()
    };
    assert_eq!(read(&mut case)["error"]["code"], "NOT_FOUND");
    let mut run = case.command("run", "work", &json!({}));
    run.arg("copied.capture");
    assert_eq!(response(run, true)["value"]["ok"], true);
    assert_eq!(read(&mut case)["ok"], true);
}

#[test]
fn test_cv_042_rejects_duplicate_export_arguments_before_publication() {
    let mut case = Case::new();
    let capture = case.create("observation", "Original", "Original body", json!({}));
    let output = case.root.join("pack");
    let mut export = case.command("export", "read", &json!({}));
    fs::write(
        case.root.join("args.json"),
        format!(r#"{{"items":[],"items":[{}]}}"#, capture["ref"]),
    )
    .unwrap();
    export.arg("--output").arg(&output);
    let failed = response(export, false);
    assert_eq!(failed["error"]["code"], "VALIDATION_ERROR");
    assert!(!output.exists());
}

#[test]
fn test_cv_042_rejects_nested_duplicate_ingest_arguments_before_mutation() {
    let mut case = Case::new();
    case.create("observation", "Original", "Original body", json!({}));
    fs::write(case.root.join("excerpt.md"), "Selected body").unwrap();
    let mut ingest = case.command("ingest", "work", &json!({}));
    fs::write(
        case.root.join("args.json"),
        r#"{"title":"Ambiguous","request_id":"duplicate","fields":{"capture_key":"a","capture_key":"b"}}"#,
    )
    .unwrap();
    ingest
        .args(["--operation", "observation", "--root"])
        .arg(&case.root)
        .args(["--file", "excerpt.md"]);
    let failed = response(ingest, false);
    assert_eq!(failed["error"]["code"], "VALIDATION_ERROR");
    let receipt = case
        .store
        .dispatch(
            "get_receipt",
            &json!({"request_id":"duplicate"}),
            "fixture",
            &[VaultGrant::Read, VaultGrant::Work],
        )
        .unwrap();
    assert_eq!(receipt["error"]["code"], "NOT_FOUND");
    let items = case.call("list_items", json!({}), VaultGrant::Read);
    assert_eq!(items["items"].as_array().unwrap().len(), 1);
}

#[cfg(unix)]
#[test]
fn test_cv_042_keeps_contained_links_and_rejects_other_input_targets() {
    use std::os::unix::fs::symlink;

    let case = Case::new();
    let input = case.root.join("input");
    fs::create_dir(&input).unwrap();
    fs::write(input.join("entry.md"), "Contained body").unwrap();
    symlink("entry.md", input.join("relative.md")).unwrap();
    symlink(input.join("entry.md"), input.join("absolute.md")).unwrap();
    let outside = case.root.join("outside.md");
    fs::write(&outside, "Outside body").unwrap();
    symlink(&outside, input.join("external.md")).unwrap();
    fs::create_dir(input.join("directory")).unwrap();

    for path in ["relative.md", "absolute.md"] {
        let reply = case.ingest(
            "observation",
            &json!({"title":path,"request_id":path,"fields":{}}),
            &input,
            Path::new(path),
            "work",
            true,
        );
        assert_eq!(reply["value"]["item"]["body"], "Contained body");
    }
    for path in ["external.md", "directory"] {
        let reply = case.ingest(
            "observation",
            &json!({"title":path,"request_id":path,"fields":{}}),
            &input,
            Path::new(path),
            "work",
            false,
        );
        assert_eq!(reply["error"]["code"], "VALIDATION_ERROR");
    }
}

#[cfg(unix)]
#[test]
fn test_cv_042_keeps_reads_bounded_while_the_selected_entry_changes() {
    use std::{
        os::unix::fs::symlink,
        sync::{Barrier, atomic::AtomicBool},
        thread,
        time::Duration,
    };

    let case = Case::new();
    let input = case.root.join("changing-root");
    fs::create_dir(&input).unwrap();
    fs::create_dir(input.join("directory")).unwrap();
    fs::write(input.join("first.md"), "First local excerpt").unwrap();
    fs::write(input.join("second.md"), "Second local excerpt").unwrap();
    let selected = input.join("selected.md");
    symlink("first.md", &selected).unwrap();

    let start = Barrier::new(2);
    let done = AtomicBool::new(false);
    let changes = AtomicU64::new(0);
    let replies = thread::scope(|threads| {
        let writer = threads.spawn(|| {
            start.wait();
            for target in ["second.md", "directory", "first.md"].into_iter().cycle() {
                if done.load(Ordering::Relaxed) {
                    break;
                }
                let staging = input.join("next");
                symlink(target, &staging).unwrap();
                fs::rename(staging, &selected).unwrap();
                changes.fetch_add(1, Ordering::Relaxed);
                thread::sleep(Duration::from_millis(1));
            }
        });
        start.wait();
        let replies: Vec<_> = (0..12).map(|request| {
            case.command("ingest", "work",
                &json!({"title":"Changing input", "request_id":format!("changing-{request}"), "fields":{}}))
                .args(["--operation", "observation", "--root"])
                .arg(&input)
                .args(["--file", "selected.md"])
                .output()
        }).collect();
        done.store(true, Ordering::Relaxed);
        writer.join().unwrap();
        replies
    });

    assert!(changes.load(Ordering::Relaxed) > 1);
    for reply in replies {
        let reply = reply.unwrap();
        if reply.status.success() {
            let value: Value = serde_json::from_slice(&reply.stdout).unwrap();
            assert_eq!(value["ok"], true);
            assert!(
                matches!(
                    value["value"]["item"]["body"].as_str(),
                    Some("First local excerpt" | "Second local excerpt")
                ),
                "{value}"
            );
        } else {
            let rejected: Value = serde_json::from_slice(&reply.stderr).unwrap();
            assert!(
                matches!(
                    rejected["error"]["code"].as_str(),
                    Some("VALIDATION_ERROR" | "IO_ERROR")
                ),
                "{rejected}"
            );
        }
    }
}
