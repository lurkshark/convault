use std::{
    env, fs,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use context_vault::{
    ExecutionFailureStatus, ExecutionFault, ExecutionOptions, FixtureLimits,
    VaultGrant::{self, Policy, Read, Work},
    VaultStore,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{process::Command, time::timeout};

#[path = "support/acquisition_links.rs"]
mod acquisition_links;
#[path = "support/atomic_batches.rs"]
mod atomic_batches;
#[path = "support/capture_identity.rs"]
mod capture_identity;
#[path = "support/changes_pagination.rs"]
mod changes_pagination;
#[path = "support/checkpoint_filtered_changes.rs"]
mod checkpoint_filtered_changes;
#[path = "support/claim_eligible_work.rs"]
mod claim_eligible_work;
#[path = "support/concern_reviews.rs"]
mod concern_reviews;
#[path = "support/coordination_brief.rs"]
mod coordination_brief;
#[path = "support/goal_coordination_context.rs"]
mod goal_coordination_context;
#[cfg(unix)]
#[path = "support/identity_race.rs"]
mod identity_race;
#[path = "support/planner_inbox.rs"]
mod planner_inbox;
#[path = "support/prior_identities.rs"]
mod prior_identities;
#[path = "support/receipt_fingerprints.rs"]
mod receipt_fingerprints;
#[path = "support/saved_scripts.rs"]
mod saved_scripts;
#[path = "support/source_scans.rs"]
mod source_scans;
#[path = "support/version_three.rs"]
mod version_three;
#[path = "support/versioned_items.rs"]
mod versioned_items;
#[path = "support/versioned_revisions.rs"]
mod versioned_revisions;
#[path = "support/virtual_file_reads.rs"]
mod virtual_file_reads;
#[path = "support/work_identity.rs"]
mod work_identity;

const ACTOR: &str = "bound-author";
const EDITOR: &str = "other-process";
const BODY: &str = "## Café\r\nOriginal exact Markdown.\n";
const EDIT: &str = "# Follow-up\nNew evidence with e\u{301}.\n";
const PROCESS_BUDGET: Duration = Duration::from_secs(20);

const CREATE: &str = r#"
ctx.create_item(
    kind=args["kind"], title=args["title"], body=args["body"], fields=args["fields"],
    request_id=args["request_id"], state=args.get("state"), work_key=args.get("work_key"),
    tags=args.get("tags"), summary=args.get("summary"), related_to=args.get("related_to"),
)
"#;
const GET: &str = "ctx.get_item(args['item_id'], revision=args.get('revision'))";
const LIST: &str = "ctx.list_items(filters=args.get('filters'))";
const LINKS: &str = "ctx.list_links(args['item_id'], direction=args['direction'])";
const LOOKUP: &str = "ctx.lookup_work(args['kind'], args['work_key'], goal_id=args.get('goal_id'))";
const REVISE: &str = r#"
ctx.revise_item(args["item_id"], expected_revision=args["expected_revision"],
                changes=args["changes"], request_id=args["request_id"])
"#;
const STATE: &str = r#"
ctx.set_state(args["item_id"], args["state"], expected_revision=args["expected_revision"],
              request_id=args["request_id"], replacement_ref=args.get("replacement_ref"))
"#;
const READ_GUIDANCE: &str = "ctx.read_guidance(revision=args.get('revision'))";
const REVISE_GUIDANCE: &str = r#"
ctx.revise_guidance(expected_revision=args["expected_revision"], body=args["body"],
                    request_id=args["request_id"])
"#;
const RECEIPT: &str = "ctx.get_receipt(args['request_id'])";
const CHANGES: &str = "ctx.changes('versioned-records-eval', filters={}, after_seq=0, limit=50)";

struct Records {
    source: Value,
    observation: Value,
    concern: Value,
    assessment: Value,
    goal: Value,
    task: Value,
}

async fn records(case: &VaultCase) -> Records {
    let source = case
        .create(
            Policy,
            "source",
            source_fields(),
            json!({"state": "paused", "summary": "A retrieval recipe"}),
        )
        .await;
    let observation = case.create(Work, "observation",
        json!({"source_ref": source["ref"], "origin": origin(), "observed_at": "2026-11-29T21:06:00Z"}),
        json!({"tags": ["triage"]})).await;
    let concern = case
        .create(
            Policy,
            "concern",
            json!({"source_ids": [id(&source)], "scope": {"product": "fixture"}}),
            json!({}),
        )
        .await;
    let assessment = case
        .create(
            Work,
            "assessment",
            json!({"basis": [observation["ref"]], "as_of": "2026-11-30T00:00:00Z"}),
            json!({}),
        )
        .await;
    let goal = case
        .create(
            Work,
            "goal",
            json!({"concern_refs": [concern["ref"]], "basis": [assessment["ref"]]}),
            json!({"work_key": "goal:fixture"}),
        )
        .await;
    let task = case
        .create(
            Work,
            "task",
            task_fields(id(&goal), json!([]), json!([observation["ref"]])),
            json!({"state": "blocked", "work_key": "task:fixture", "related_to": [id(&source)]}),
        )
        .await;
    Records {
        source,
        observation,
        concern,
        assessment,
        goal,
        task,
    }
}

fn origin() -> Value {
    json!({
        "service": "issues", "namespace": "example/team", "object_type": "ticket",
        "external_id": "TEST-42", "provider_version": "etag-1"
    })
}

fn source_fields() -> Value {
    json!({"scope": {"queue": ["triage", "alerts"]}, "capability_hints": ["issue-reader"]})
}

fn task_fields(goal_id: &str, dependencies: Value, basis: Value) -> Value {
    json!({
        "goal_id": goal_id, "dependencies": dependencies, "basis": basis,
        "required_capabilities": ["issue-reader"], "priority": 17,
        "not_before": "2026-12-01T00:00:00Z"
    })
}

fn creation(kind: &str, request_id: &str, fields: Value, options: Value) -> Value {
    let mut args = json!({
        "kind": kind, "request_id": request_id, "title": format!("{kind} title"),
        "body": BODY, "fields": fields
    });
    args.as_object_mut()
        .unwrap()
        .extend(options.as_object().unwrap().clone());
    args
}

fn edit(record: &Value, request_id: &str, changes: Value) -> Value {
    json!({"item_id": id(record), "expected_revision": record["ref"]["revision"],
        "request_id": request_id, "changes": changes})
}

fn transition(record: &Value, state: &str, request_id: &str) -> Value {
    json!({"item_id": id(record), "state": state, "expected_revision": record["ref"]["revision"],
        "request_id": request_id})
}

fn id(record: &Value) -> &str {
    record["ref"]["id"]
        .as_str()
        .expect("exact returned item ref")
}

fn exact(record: &Value, revision: u64) -> Value {
    json!({"id": id(record), "vault_id": record["ref"]["vault_id"], "revision": revision})
}

fn item_value(record: &Value) -> Value {
    json!({"item": record["item"], "ref": record["ref"]})
}

fn success(envelope: &Value) -> &Value {
    assert_eq!(envelope["ok"].as_bool(), Some(true), "{envelope}");
    envelope.get("value").expect("success value")
}

fn reject(envelope: &Value) {
    assert_eq!(envelope["ok"].as_bool(), Some(false), "{envelope}");
    assert_eq!(envelope.get("receipt"), Some(&Value::Null));
    assert!(envelope["error"]["details"].is_object(), "{envelope}");
}

fn assert_error(envelope: &Value, code: &str) {
    reject(envelope);
    assert_eq!(envelope["error"]["code"].as_str(), Some(code), "{envelope}");
}

fn assert_replay(replay: &Value, original: &Value) {
    assert_eq!(success(replay), success(original));
    let mut receipt = original["receipt"].clone();
    receipt["replayed"] = json!(true);
    assert_eq!(replay["receipt"], receipt);
}

fn assert_match(envelope: &Value, current: &Value, matched_by: &str) {
    let value = success(envelope);
    assert_eq!(value["created"], false, "{envelope}");
    assert_eq!(value["matched_by"], matched_by);
    assert_eq!(item_value(value), item_value(current));
    assert_eq!(envelope["receipt"]["operation"], "create_item");
    assert_eq!(envelope["receipt"]["replayed"], false);
}

fn assert_conflict(envelope: &Value, code: &str, existing_ref: &Value) {
    assert_error(envelope, code);
    assert_eq!(&envelope["error"]["details"]["existing_ref"], existing_ref);
}

fn direct(case: &VaultCase, actor: &str, grants: &[VaultGrant], op: &str, args: &Value) -> Value {
    VaultStore::open(&case.vault)
        .unwrap()
        .dispatch(op, args, actor, grants)
        .unwrap()
}

fn assert_utc(value: &Value) {
    let time = value.as_str().expect("host-generated timestamp");
    assert!(
        time.contains('T') && (time.ends_with('Z') || time.ends_with("+00:00")),
        "{time}"
    );
}

fn assert_guidance(guidance: &Value, revision: u64, body: &str, actor: &str) {
    assert_utc(&guidance["updated_at"]);
    assert_eq!(
        *guidance,
        json!({
            "body": body, "revision": revision, "updated_by": actor, "updated_at": guidance["updated_at"]
        })
    );
}

fn assert_ids(items: &Value, expected: &[&str]) {
    let mut actual = items
        .as_array()
        .expect("a page of items")
        .iter()
        .map(|item| item["id"].as_str().expect("listed item id"))
        .collect::<Vec<_>>();
    actual.sort_unstable();
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

fn assert_edge(
    items: &Value,
    relation: &str,
    source: &Value,
    target: &Value,
    identity: Option<&str>,
) {
    let found = items
        .as_array()
        .expect("a page of links")
        .iter()
        .any(|link| {
            link["relation"] == relation
                && link["source_ref"] == *source
                && link["target_ref"] == *target
                && identity.is_none_or(|id| link["target_id"] == id)
        });
    assert!(
        found,
        "missing {relation} from {source} to {target} in {items}"
    );
}

struct VaultCase {
    root: PathBuf,
    vault: PathBuf,
    next_file: AtomicUsize,
}

impl VaultCase {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = env::temp_dir().join(format!("cv-versioned-{}-{time}-{nonce}", process::id()));
        fs::create_dir(&root).unwrap();
        Self {
            vault: root.join("vault"),
            root,
            next_file: AtomicUsize::new(0),
        }
    }

    async fn execution(
        &self,
        actor: &str,
        grants: &[VaultGrant],
        script: &str,
        args: &Value,
    ) -> Value {
        let mut command = self.command(actor, grants, script, args, &worker());
        let output = timeout(PROCESS_BUDGET, command.output())
            .await
            .expect("bounded cv exec")
            .expect("start cv exec");
        execution_report(output)
    }

    fn command(
        &self,
        actor: &str,
        grants: &[VaultGrant],
        script: &str,
        args: &Value,
        worker: &Path,
    ) -> Command {
        let sequence = self.next_file.fetch_add(1, Ordering::Relaxed);
        let source_file = self.root.join(format!("{sequence}.py"));
        let args_file = self.root.join(format!("{sequence}.json"));
        fs::write(&source_file, format!("import ctx\n{script}")).unwrap();
        fs::write(&args_file, serde_json::to_vec(args).unwrap()).unwrap();
        let allow = grants
            .iter()
            .map(|grant| match grant {
                Read => "read",
                Work => "work",
                Policy => "policy",
                _ => panic!("unexpected test grant: {grant:?}"),
            })
            .collect::<Vec<_>>()
            .join(",");
        let mut command = Command::new(env!("CARGO_BIN_EXE_cv"));
        command
            .arg("exec")
            .arg("--vault")
            .arg(&self.vault)
            .arg("--actor")
            .arg(actor)
            .arg("--allow")
            .arg(allow)
            .arg("--worker")
            .arg(worker)
            .arg("--file")
            .arg(source_file)
            .arg("--args")
            .arg(args_file)
            .kill_on_drop(true);
        command
    }

    async fn cli(&self, actor: &str, grants: &[VaultGrant], script: &str, args: &Value) -> Value {
        let report = self.execution(actor, grants, script, args).await;
        assert_eq!(report["status"], "completed", "{script}\n{report}");
        report
    }

    async fn execute(
        &self,
        actor: &str,
        grants: &[VaultGrant],
        script: &str,
        args: &Value,
        fault: Option<ExecutionFault<'_>>,
    ) -> context_vault::ExecutionReport {
        let mut store = VaultStore::open(&self.vault).unwrap();
        timeout(
            PROCESS_BUDGET,
            store.execute(
                &worker(),
                &format!("import ctx\n{script}"),
                args,
                ExecutionOptions {
                    actor,
                    grants,
                    fault,
                    limits: FixtureLimits::default(),
                },
            ),
        )
        .await
        .expect("bounded Rust execution")
    }

    async fn call(&self, grants: &[VaultGrant], script: &str, args: &Value) -> Value {
        self.cli(ACTOR, grants, script, args).await["value"].clone()
    }

    async fn ok(&self, actor: &str, grants: &[VaultGrant], script: &str, args: &Value) -> Value {
        success(&self.cli(actor, grants, script, args).await["value"]).clone()
    }

    async fn create(&self, grant: VaultGrant, kind: &str, fields: Value, options: Value) -> Value {
        let sequence = self.next_file.fetch_add(1, Ordering::Relaxed);
        let args = creation(kind, &format!("create-{kind}-{sequence}"), fields, options);
        self.ok(ACTOR, &[grant], CREATE, &args).await
    }

    async fn transition(
        &self,
        grant: VaultGrant,
        record: &Value,
        state: &str,
        request_id: &str,
    ) -> Value {
        self.ok(
            ACTOR,
            &[grant],
            STATE,
            &transition(record, state, request_id),
        )
        .await
    }

    async fn get(&self, item_id: &str, revision: Option<u64>) -> Value {
        self.read(GET, &json!({"item_id": item_id, "revision": revision}))
            .await
    }

    async fn read(&self, script: &str, args: &Value) -> Value {
        let reply = self.call(&[Read], script, args).await;
        assert_eq!(reply.get("receipt"), Some(&Value::Null), "{reply}");
        success(&reply).clone()
    }

    async fn list(&self, filters: Value) -> Value {
        let page = self.read(LIST, &json!({"filters": filters})).await;
        assert_eq!(page.get("next_cursor"), Some(&Value::Null));
        assert_eq!(page["truncated"].as_bool(), Some(false));
        page["items"].clone()
    }

    async fn links(&self, item_id: &str, direction: &str) -> Value {
        self.read(LINKS, &json!({"item_id": item_id, "direction": direction}))
            .await["items"]
            .clone()
    }

    async fn events(&self) -> Value {
        self.read(CHANGES, &Value::Null).await["items"].clone()
    }
}

impl Drop for VaultCase {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn execution_report(output: process::Output) -> Value {
    let report: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("invalid CLI output: {error}: {output:?}"));
    assert_eq!(
        output.status.success(),
        report["status"] == "completed",
        "{report}"
    );
    report
}

fn worker() -> PathBuf {
    let path = env::var_os("MONTY_BINARY")
        .map(PathBuf::from)
        .or_else(|| {
            let executable = format!("monty{}", env::consts::EXE_SUFFIX);
            env::var_os("PATH").and_then(|path| {
                env::split_paths(&path)
                    .map(|directory| directory.join(&executable))
                    .find(|candidate| candidate.is_file())
            })
        })
        .expect("set MONTY_BINARY or put Monty on PATH");
    std::path::absolute(path).expect("absolute Monty path")
}
