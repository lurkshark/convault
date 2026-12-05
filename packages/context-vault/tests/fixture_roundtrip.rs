use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::{self, Command},
    time::{SystemTime, UNIX_EPOCH},
};

use context_vault::{FixtureError, run_fixture};
use serde_json::json;

const WORKER_VERSION: &str = "monty-runtime 1.7.0";

fn matching_worker() -> PathBuf {
    let path = match env::var_os("MONTY_BINARY") {
        Some(path) => PathBuf::from(path),
        None => {
            let executable = format!("monty{}", env::consts::EXE_SUFFIX);
            env::var_os("PATH")
                .and_then(|path| {
                    env::split_paths(&path)
                        .map(|directory| directory.join(&executable))
                        .find(|candidate| candidate.is_file())
                })
                .expect("Monty worker unavailable. Set MONTY_BINARY or install monty on PATH")
        }
    };
    let path = std::path::absolute(path).expect("resolve the Monty worker path");
    let version = Command::new(&path)
        .arg("--version")
        .output()
        .unwrap_or_else(|error| panic!("cannot run Monty worker {}: {error}", path.display()));
    assert!(
        version.status.success()
            && String::from_utf8_lossy(&version.stdout).trim() == WORKER_VERSION,
        "worker {} must report {WORKER_VERSION}: {version:?}",
        path.display()
    );
    path
}

#[tokio::test]
async fn test_cv_001_checked_fixture_roundtrip() {
    let worker = matching_worker();
    let body = "## Bound evidence\nCafé observations from the caller.\n";
    let args = BTreeMap::from([
        ("body".into(), body.into()),
        ("label".into(), "caller label".into()),
    ]);
    let source = r#"
import ctx

added = ctx.fixture_add_observation(args["body"])
read = ctx.fixture_read_record(added["id"])
{"added": added, "read": read, "label": args["label"]}
"#;

    let result = run_fixture(&worker, source, &args, true)
        .await
        .expect("checked ctx round trip");
    let record = json!({
        "id": "obs_fixture",
        "kind": "observation",
        "body": body,
        "revision": 1,
        "created_at": "2000-01-01T00:00:00Z",
        "tags": ["smoke"],
        "provenance": {"source": {"id": "src_fixture", "revision": 1}},
    });
    assert_eq!(result["added"]["revision"].as_i64(), Some(1));
    assert_eq!(
        result["read"]["provenance"]["source"]["revision"].as_i64(),
        Some(1)
    );
    assert_eq!(
        result,
        json!({"added": record, "read": record, "label": "caller label"})
    );

    let read_first = "import ctx\nctx.fixture_read_record('obs_fixture')";
    assert!(matches!(
        run_fixture(&worker, read_first, &args, true).await,
        Err(FixtureError::Execution(_))
    ));
}

#[tokio::test]
async fn test_cv_001_type_checking_uses_fixture_stub() {
    let worker = matching_worker();
    let source = r#"
import ctx

def never_called() -> None:
    ctx.fixture_add_observation(17)

"unchecked-ok"
"#;
    let args = BTreeMap::new();

    let unchecked = run_fixture(&worker, source, &args, false)
        .await
        .expect("unchecked program with an unused function");
    assert_eq!(unchecked, json!("unchecked-ok"));
    assert!(matches!(
        run_fixture(&worker, source, &args, true).await,
        Err(FixtureError::Execution(_))
    ));
}

#[test]
fn test_cv_001_cv_probe_reports_roundtrip_result() {
    let worker = matching_worker();
    let output = Command::new(env!("CARGO_BIN_EXE_cv"))
        .env("MONTY_BINARY", worker.join("missing-worker"))
        .arg("probe")
        .arg(worker)
        .output()
        .expect("run cv probe");

    assert!(output.status.success(), "cv probe failed: {output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("roundtrip-ok"),
        "cv probe did not report the guest result: {output:?}"
    );
}

struct WorkerDirectory(PathBuf);

impl WorkerDirectory {
    fn new() -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = env::temp_dir().join(format!("cv-worker-{}-{timestamp}", process::id()));
        fs::create_dir(&directory).expect("create worker test directory");
        Self(directory)
    }
}

impl Drop for WorkerDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn assert_worker_rejected(worker: &Path) {
    let invalid_source = "def";
    let outcome = run_fixture(worker, invalid_source, &BTreeMap::new(), true).await;
    assert!(
        matches!(&outcome, Err(FixtureError::Worker { path, .. }) if path == worker),
        "expected worker rejection for {} before parsing guest source, got {outcome:?}",
        worker.display()
    );
}

#[tokio::test]
async fn test_cv_002_rejects_invalid_worker_paths() {
    let directory = WorkerDirectory::new();
    let non_executable = directory.0.join("ordinary-file");
    fs::write(&non_executable, "not an executable").unwrap();

    assert_worker_rejected(&directory.0.join("missing-worker")).await;
    assert_worker_rejected(&directory.0).await;
    assert_worker_rejected(&non_executable).await;
    assert_worker_rejected(Path::new("monty")).await;
}

#[test]
fn test_cv_002_probe_rejects_existing_relative_worker() {
    let worker = matching_worker();
    let relative_worker = Path::new(".").join(worker.file_name().unwrap());
    let output = Command::new(env!("CARGO_BIN_EXE_cv"))
        .current_dir(worker.parent().unwrap())
        .arg("probe")
        .arg(relative_worker)
        .output()
        .expect("run cv probe with a relative worker path");

    assert!(
        !output.status.success(),
        "cv accepted a relative worker: {output:?}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn test_cv_002_requires_a_successful_exact_worker_version() {
    use std::os::unix::fs::PermissionsExt;

    let directory = WorkerDirectory::new();
    for (name, version, status) in [
        ("wrong-version", "monty-runtime 1.7.0-extra", 0),
        ("failed-version", WORKER_VERSION, 1),
    ] {
        let worker = directory.0.join(name);
        let started = worker.with_extension("started");
        let script = format!(
            "#!/bin/sh\n\
             if [ \"$1\" = --version ]; then\n\
                 printf '%s\\n' '{version}'\n\
                 exit {status}\n\
             fi\n\
             : > \"$0.started\"\n\
             exit 1\n"
        );
        fs::write(&worker, script).unwrap();
        fs::set_permissions(&worker, fs::Permissions::from_mode(0o700)).unwrap();

        assert_worker_rejected(&worker).await;
        assert!(
            !started.exists(),
            "{} was started after version rejection",
            worker.display()
        );
    }
}
