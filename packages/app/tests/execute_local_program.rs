use std::env;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{self, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use vault::{Mode, Vault, VaultError};

const ACTOR: &str = "planner:checkout";
const TITLE: &str = "Checkout timeout";
const BODY: &str = "Le paiement a expiré\n  at the payment gateway";
const REQUEST_ID: &str = "checkout:first-capture";
const CAPTURE: &str = r#"
import context
print(args['title'])
context.add_observation(
    title=args['title'], body=args['body'], source=args['source'],
    source_version=args['version'], request_id=args['request_id'],
)
"#;
const READ: &str = "import context\ncontext.read_item(args['id'], revision=1)";

#[test]
fn test_app_001_initializes_captures_from_a_file_and_reads_from_stdin() {
    let root = TestDirectory::new();
    let working_directory = root.0.join("competing vault");
    let competing = Vault::initialize(&working_directory).unwrap();
    let mut init = cli(&working_directory);
    let initialized = init.args(["init", "../selected vault"]).output().unwrap();
    assert!(initialized.status.success(), "{initialized:#?}");
    let selected = Vault::open(&root.0.join("selected vault")).unwrap();
    assert_ne!(selected.id(), competing.id());

    fs::write(working_directory.join("capture program.py"), CAPTURE).unwrap();
    write_json(
        &working_directory.join("capture args.json"),
        &capture_args(&working_directory),
    );
    let captured = exec(&working_directory, "../selected vault", ACTOR, "work")
        .args([
            "--file",
            "capture program.py",
            "--args-file",
            "capture args.json",
        ])
        .output()
        .unwrap();
    let captured = success(&captured, &selected);
    assert_eq!(captured["stdout"], format!("{TITLE}\n"));
    assert_eq!(captured["result"]["created"], true);
    let observation = &captured["result"]["item"];
    let item_id = required_string(&observation["id"]);
    assert_eq!(observation["kind"], "observation");
    assert_eq!(observation["revision"], 1);
    assert_eq!(observation["created_by"], ACTOR);
    assert_eq!(observation["title"], TITLE);
    assert_eq!(observation["body"], BODY);
    assert_eq!(observation["payload"]["source"]["object_id"], "CHECKOUT-42");
    assert_eq!(observation["payload"]["source_version"], "event-456");
    let stored = selected
        .session("reviewer", Mode::Read)
        .read_item(item_id, Some(1))
        .expect("capture is stored in the explicitly selected vault");
    assert_eq!(stored.body, BODY);
    assert!(matches!(
        competing.session("reviewer", Mode::Read).read_item(item_id, None),
        Err(VaultError::MissingItem { item_id: missing }) if missing == item_id
    ));

    write_json(
        &working_directory.join("read args.json"),
        &json!({"id": item_id, "vault": working_directory}),
    );
    let mut reader = exec(&working_directory, "../selected vault", "reviewer", "read")
        .args(["--file", "-", "--args-file", "read args.json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin_result = reader.stdin.take().unwrap().write_all(READ.as_bytes());
    let output = reader.wait_with_output().unwrap();
    let recovered = success(&output, &selected);
    stdin_result.expect("write program to CLI stdin");
    assert_ne!(recovered["invocation_id"], captured["invocation_id"]);
    assert_eq!(recovered["stdout"], "");
    assert_eq!(&recovered["result"], observation);
}

#[test]
fn test_app_001_read_mode_rejects_capture_even_with_policy_in_args() {
    let root = TestDirectory::new();
    let selected = Vault::initialize(&root.0).unwrap();
    write_json(&root.0.join("args.json"), &capture_args(&root.0));
    let denied = exec(&root.0, ".", ACTOR, "read")
        .args(["-c", CAPTURE, "--args-file", "args.json"])
        .output()
        .unwrap();
    let denied = failure(&denied);
    assert_eq!(denied["vault_id"], selected.id().as_str());
    assert_eq!(denied["stdout"], format!("{TITLE}\n"));
    assert_eq!(denied["error"]["code"], "CAPABILITY_DENIED");
    assert_eq!(denied["error"]["details"]["operation"], "add_observation");
    assert!(
        selected
            .session(ACTOR, Mode::Read)
            .get_receipt(REQUEST_ID)
            .unwrap()
            .is_none()
    );
}

#[test]
fn test_app_001_policy_can_capture_inline_and_another_vault_cannot_read_it() {
    let root = TestDirectory::new();
    let selected_path = root.0.join("selected");
    let selected = Vault::initialize(&selected_path).unwrap();
    let other = Vault::initialize(&root.0.join("other")).unwrap();
    let captured = exec(&root.0, "selected", "policy:checkout", "policy")
        .args([
            "-c",
            r#"
import context
context.add_observation(
    title='Policy evidence', body='Checkout timed out',
    source={'service': 'sentry', 'namespace': 'checkout', 'object_type': 'event', 'object_id': '42'},
    request_id='policy:first-capture',
)
"#,
        ])
        .output()
        .unwrap();
    let captured = success(&captured, &selected);
    assert_eq!(captured["result"]["created"], true);
    assert_eq!(captured["result"]["item"]["created_by"], "policy:checkout");
    let item_id = required_string(&captured["result"]["item"]["id"]);
    selected
        .session(ACTOR, Mode::Read)
        .read_item(item_id, Some(1))
        .expect("policy capture is stored in the selected vault");

    write_json(
        &selected_path.join("read.json"),
        &json!({"id": item_id, "vault": selected_path}),
    );
    let missing = exec(&selected_path, "../other", ACTOR, "read")
        .args(["-c", READ, "--args-file", "read.json"])
        .output()
        .unwrap();
    let missing = failure(&missing);
    assert_eq!(missing["vault_id"], other.id().as_str());
    assert_eq!(missing["error"]["code"], "NOT_FOUND");
    assert_eq!(missing["error"]["details"]["item_id"], item_id);
}

#[test]
fn test_app_001_exec_requires_an_initialized_vault() {
    let root = TestDirectory::new();
    let current_directory = root.0.join("initialized");
    Vault::initialize(&current_directory).unwrap();
    let uninitialized = root.0.join("uninitialized");
    fs::create_dir(&uninitialized).unwrap();

    let missing = exec(&current_directory, "../uninitialized", ACTOR, "read")
        .args(["-c", "print('guest ran')\n42"])
        .output()
        .unwrap();
    let missing = failure(&missing);
    assert_eq!(missing["vault_id"], Value::Null);
    assert_eq!(missing["stdout"], "");
    assert_eq!(missing["error"]["code"], "VAULT_NOT_INITIALIZED");
    assert!(matches!(
        Vault::open(&uninitialized),
        Err(VaultError::MissingVault)
    ));
}

fn cli(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_context-vault"));
    command.current_dir(directory);
    command
}

fn exec(directory: &Path, vault: &str, actor: &str, mode: &str) -> Command {
    let mut command = cli(directory);
    command.args(["--vault", vault, "--actor", actor, "--mode", mode, "exec"]);
    command
}

fn capture_args(competing_vault: &Path) -> Value {
    json!({
        "title": TITLE,
        "body": BODY,
        "source": {
            "service": "sentry",
            "namespace": "checkout",
            "object_type": "event",
            "object_id": "CHECKOUT-42",
        },
        "version": "event-456",
        "request_id": REQUEST_ID,
        "vault": competing_vault,
        "actor": "guest:imposter",
        "mode": "policy",
    })
}

fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn success(output: &Output, vault: &Vault) -> Value {
    assert!(output.status.success(), "{output:#?}");
    let envelope = envelope(output);
    assert_eq!(envelope["vault_id"], vault.id().as_str());
    assert_eq!(envelope["execution_status"], "succeeded");
    assert_eq!(envelope["error"], Value::Null);
    envelope
}

fn failure(output: &Output) -> Value {
    assert!(
        output.status.code().is_some_and(|code| code != 0),
        "{output:#?}"
    );
    let envelope = envelope(output);
    assert_eq!(envelope["execution_status"], "failed");
    assert_eq!(envelope["result"], Value::Null);
    let error = &envelope["error"];
    required_string(&error["code"]);
    required_string(&error["message"]);
    envelope
}

fn envelope(output: &Output) -> Value {
    let envelope: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("expected one JSON envelope: {error}\n{output:#?}"));
    let object = envelope
        .as_object()
        .expect("execution envelope is an object");
    for field in [
        "vault_id",
        "invocation_id",
        "execution_status",
        "result",
        "stdout",
        "error",
    ] {
        assert!(object.contains_key(field), "missing {field} in {envelope}");
    }
    required_string(&envelope["invocation_id"]);
    envelope
}

fn required_string(value: &Value) -> &str {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| panic!("expected a nonempty string, got {value}"))
}

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);
        loop {
            let number = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!("app-eval-{}-{number}", process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create eval directory {path:?}: {error}"),
            }
        }
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
