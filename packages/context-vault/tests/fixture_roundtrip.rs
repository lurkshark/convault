use std::{
    collections::BTreeMap,
    env, fs,
    future::pending,
    path::{Path, PathBuf},
    process::{self, Command},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use context_vault::{
    FixtureError, FixtureErrorKind, FixtureLimit, FixtureLimits, run_fixture,
    run_fixture_interruptible, run_fixture_with_limits,
};
use serde_json::{Value, json};

#[path = "support/fixture_operations.rs"]
mod fixture_operations;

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

async fn assert_worker_rejected(worker: &Path) -> FixtureError {
    let invalid_source = "def";
    let error = run_fixture(worker, invalid_source, &BTreeMap::new(), true)
        .await
        .expect_err("expected worker rejection before parsing guest source");
    assert!(
        matches!(&error, FixtureError::Worker { path, .. } if path == worker),
        "expected worker rejection for {} before parsing guest source, got {:?}",
        worker.display(),
        error.kind()
    );
    error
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

#[cfg(unix)]
mod worker_version {
    use std::{
        io,
        os::unix::fs::{PermissionsExt, symlink},
    };

    use tokio::time;

    use super::*;

    #[test]
    fn test_cv_002_probe_bounds_oversized_version_diagnostic() {
        let directory = WorkerDirectory::new();
        let worker = version_worker(
            &directory,
            "printf 'synthetic worker help\\n%01048576d\\n' 0",
        );
        let output = Command::new(env!("CARGO_BIN_EXE_cv"))
            .arg("probe")
            .arg(&worker)
            .output()
            .expect("run cv probe with a help banner in place of the version");

        assert!(!output.status.success(), "cv accepted a worker help banner");
        assert_session_not_started(&worker);
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert!(diagnostic.contains(worker.to_str().unwrap()));
        assert!(
            output.stdout.len() + output.stderr.len() < 4096,
            "cv emitted {} stdout bytes and {} stderr bytes for the oversized reply",
            output.stdout.len(),
            output.stderr.len()
        );
    }

    #[tokio::test]
    async fn test_cv_002_rejects_oversized_version_even_when_it_trims_to_expected() {
        let directory = WorkerDirectory::new();
        let version_script = format!("printf '%1048576s%s\\n' '' '{WORKER_VERSION}'");
        let worker = version_worker(&directory, &version_script);

        assert_worker_rejected(&worker).await;
        assert_session_not_started(&worker);
    }

    #[tokio::test]
    async fn test_cv_002_rejects_oversized_version_before_eof_and_cleans_up() {
        let directory = WorkerDirectory::new();
        let worker = version_worker(
            &directory,
            r#"printf '%s\n' "$$" > "$0.pid"
trap '' PIPE
printf '%01048576d' 0
exec /bin/sleep 30"#,
        );

        time::timeout(Duration::from_secs(3), assert_worker_rejected(&worker))
            .await
            .expect("reject oversized stdout while the worker keeps the stream open");
        assert_session_not_started(&worker);
        assert_version_worker_exited(&worker).await;
    }

    #[tokio::test]
    async fn test_cv_002_times_out_a_stalled_version_probe_and_cleans_up() {
        let directory = WorkerDirectory::new();
        let worker = version_worker(
            &directory,
            "printf '%s\\n' \"$$\" > \"$0.pid\"\nexec /bin/sleep 30",
        );

        let error = time::timeout(Duration::from_secs(10), assert_worker_rejected(&worker))
            .await
            .expect("the worker version probe must have a startup timeout");
        assert!(
            matches!(error, FixtureError::Worker { source, .. } if source.kind() == io::ErrorKind::TimedOut),
            "expected a version probe timeout"
        );
        assert_session_not_started(&worker);
        assert_version_worker_exited(&worker).await;
    }

    #[tokio::test]
    async fn test_cv_002_accepts_matching_version_with_large_stderr() {
        let directory = WorkerDirectory::new();
        let worker = write_worker(
            &directory,
            r#"#!/bin/sh
if [ "$1" = --version ]; then
    printf 'synthetic worker stderr\n%01048576d\n' 0 >&2
fi
exec "$0.real" "$@"
"#,
        );
        symlink(matching_worker(), worker.with_extension("real")).unwrap();

        let result = run_fixture(&worker, "42", &BTreeMap::new(), true)
            .await
            .expect("run a fixture when only stderr is noisy");
        assert_eq!(result, json!(42));
    }

    fn version_worker(directory: &WorkerDirectory, version_script: &str) -> PathBuf {
        let script = format!(
            r#"#!/bin/sh
if [ "$1" = --version ]; then
    {version_script}
    exit 0
fi
: > "$0.started"
exit 1
"#
        );
        write_worker(directory, &script)
    }

    fn write_worker(directory: &WorkerDirectory, script: &str) -> PathBuf {
        let worker = directory.0.join("version-worker");
        fs::write(&worker, script).unwrap();
        fs::set_permissions(&worker, fs::Permissions::from_mode(0o700)).unwrap();
        worker
    }

    fn assert_session_not_started(worker: &Path) {
        assert!(
            !worker.with_extension("started").exists(),
            "a session started after version rejection"
        );
    }

    async fn assert_version_worker_exited(worker: &Path) {
        let pid =
            fs::read_to_string(worker.with_extension("pid")).expect("read version worker PID");
        let pid = pid.trim();
        time::timeout(Duration::from_secs(2), async {
            while signal_worker("-0", pid) {
                time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the rejected version worker must exit");
    }
}

#[cfg(unix)]
fn signal_worker(signal: &str, pid: &str) -> bool {
    assert!(pid.parse::<u32>().is_ok_and(|pid| pid > 0));
    Command::new("/bin/kill")
        .args([signal, pid])
        .output()
        .expect("signal the observed worker PID")
        .status
        .success()
}

fn assert_execution_failure(outcome: Result<Value, FixtureError>, expected: FixtureErrorKind) {
    let error = outcome.expect_err("expected the fixture invocation to fail");
    assert!(matches!(error, FixtureError::Execution(_)), "{error:?}");
    assert_eq!(error.kind(), expected, "{error:?}");
}

#[tokio::test]
async fn test_cv_003_checked_bad_argument_precedes_fixture_callbacks() {
    let source = r#"
import ctx
ctx.fixture_add_observation("valid body")
ctx.fixture_add_observation(17)
"#;
    let limits = FixtureLimits {
        max_fixture_calls: 0,
        ..FixtureLimits::default()
    };
    let worker = matching_worker();
    let args = BTreeMap::new();
    assert_execution_failure(
        run_fixture_with_limits(&worker, source, &args, true, limits).await,
        FixtureErrorKind::Typing,
    );
    assert_execution_failure(
        run_fixture_with_limits(&worker, source, &args, false, limits).await,
        FixtureErrorKind::Limit(FixtureLimit::FixtureCalls),
    );
}

#[tokio::test]
async fn test_cv_003_unchecked_bad_argument_reports_callback_type_error() {
    let worker = matching_worker();
    let args = BTreeMap::new();
    let source = "import ctx\nctx.fixture_add_observation(17)";
    assert_execution_failure(
        run_fixture(&worker, source, &args, false).await,
        FixtureErrorKind::CallbackType,
    );
}

#[tokio::test]
async fn test_cv_003_guest_type_error_has_execution_category() {
    let source = "raise TypeError('guest error')";
    assert_execution_failure(
        run_fixture(&matching_worker(), source, &BTreeMap::new(), false).await,
        FixtureErrorKind::Execution,
    );
}

#[tokio::test]
async fn test_cv_003_unchecked_bad_argument_leaves_record_absent() {
    let source = r#"
import ctx
state = "invalid call returned"
try:
    ctx.fixture_add_observation(17)
except TypeError:
    state = "record exists"
    try:
        ctx.fixture_read_record("obs_fixture")
    except KeyError:
        state = "record absent"
state
"#;
    let result = run_fixture(&matching_worker(), source, &BTreeMap::new(), false)
        .await
        .expect("inspect the same fixture after catching the callback error");
    assert_eq!(result, json!("record absent"));
}

#[tokio::test]
async fn test_cv_003_rejects_unknown_callback() {
    let source = "fixture_not_registered('body')";
    assert_execution_failure(
        run_fixture(&matching_worker(), source, &BTreeMap::new(), false).await,
        FixtureErrorKind::UnknownCallback,
    );
}

#[tokio::test]
async fn test_cv_003_denies_read_of_existing_host_file() {
    let directory = WorkerDirectory::new();
    let path = directory.0.join("host-only.txt");
    fs::write(&path, "host-only fixture content").expect("write host file");
    let args = BTreeMap::from([("path".into(), path.to_str().unwrap().into())]);
    let source = "open(args['path'], 'r').read()";
    assert_execution_failure(
        run_fixture(&matching_worker(), source, &args, false).await,
        FixtureErrorKind::HostAccessDenied,
    );
}

#[tokio::test]
async fn test_cv_004_rejects_oversized_source_before_parsing() {
    let source = "# éé\ndef";
    let limits = FixtureLimits {
        max_source_bytes: source.len() - 1,
        ..FixtureLimits::default()
    };
    assert_execution_failure(
        run_fixture_with_limits(&matching_worker(), source, &BTreeMap::new(), true, limits).await,
        FixtureErrorKind::Limit(FixtureLimit::SourceBytes),
    );
}

#[tokio::test]
async fn test_cv_004_default_source_limit_applies_to_existing_runner() {
    let source = format!(
        "#{}\n42",
        "x".repeat(FixtureLimits::default().max_source_bytes)
    );
    assert_execution_failure(
        run_fixture(&matching_worker(), &source, &BTreeMap::new(), false).await,
        FixtureErrorKind::Limit(FixtureLimit::SourceBytes),
    );
}

#[tokio::test]
async fn test_cv_004_counts_bound_arg_keys_and_values_before_parsing() {
    let args = BTreeMap::from([("é".into(), "a".into()), ("b".into(), "é".into())]);
    let limits = FixtureLimits {
        max_args_bytes: 5,
        ..FixtureLimits::default()
    };
    assert_execution_failure(
        run_fixture_with_limits(&matching_worker(), "def", &args, true, limits).await,
        FixtureErrorKind::Limit(FixtureLimit::ArgsBytes),
    );
}

#[tokio::test]
async fn test_cv_004_bounds_expanded_result_bytes() {
    let source = "item = 'é' * 5\n[item, item]";
    let limits = FixtureLimits {
        max_result_bytes: 20,
        ..FixtureLimits::default()
    };
    assert_execution_failure(
        run_fixture_with_limits(&matching_worker(), source, &BTreeMap::new(), false, limits).await,
        FixtureErrorKind::Limit(FixtureLimit::ResultBytes),
    );
}

#[tokio::test]
async fn test_cv_004_bounds_result_nesting() {
    let source = "{'entry': [[1]]}";
    let limits = FixtureLimits {
        max_result_depth: 2,
        ..FixtureLimits::default()
    };
    assert_execution_failure(
        run_fixture_with_limits(&matching_worker(), source, &BTreeMap::new(), false, limits).await,
        FixtureErrorKind::Limit(FixtureLimit::ResultDepth),
    );
}

#[tokio::test]
async fn test_cv_004_counts_discarded_print_bytes_across_callback_turns() {
    let source = r#"
import ctx
print("é")
ctx.fixture_add_observation("body")
print("é")
42
"#;
    let limits = FixtureLimits {
        max_print_bytes: 5,
        ..FixtureLimits::default()
    };
    assert_execution_failure(
        run_fixture_with_limits(&matching_worker(), source, &BTreeMap::new(), false, limits).await,
        FixtureErrorKind::Limit(FixtureLimit::PrintBytes),
    );
}

#[tokio::test]
async fn test_cv_004_bounds_fixture_call_count() {
    let source = r#"
import ctx
added = ctx.fixture_add_observation("body")
try:
    ctx.fixture_read_record(added["id"])
except Exception:
    pass
42
"#;
    let limits = FixtureLimits {
        max_fixture_calls: 1,
        ..FixtureLimits::default()
    };
    assert_execution_failure(
        run_fixture_with_limits(&matching_worker(), source, &BTreeMap::new(), false, limits).await,
        FixtureErrorKind::Limit(FixtureLimit::FixtureCalls),
    );
}

#[tokio::test]
async fn test_cv_004_bounds_guest_computation() {
    let worker = matching_worker();
    let args = BTreeMap::new();
    let outcome = tokio::time::timeout(
        Duration::from_secs(20),
        run_fixture(&worker, "while True:\n    pass", &args, false),
    )
    .await
    .expect("fixture invocation should return within the handoff runtime budgets");
    assert_execution_failure(
        outcome,
        FixtureErrorKind::Limit(FixtureLimit::GuestExecution),
    );
}

#[tokio::test]
async fn test_cv_004_returns_ordinary_result_at_host_limits() {
    let source = r#"
import ctx
print("é")
ctx.fixture_add_observation(args["é"])
print("é")
{"body": [args["é"], args["b"]]}
"#;
    let args = BTreeMap::from([("é".into(), "a".into()), ("b".into(), "é".into())]);
    let expected = json!({"body": ["a", "é"]});
    let limits = FixtureLimits {
        max_source_bytes: source.len(),
        max_args_bytes: 6,
        max_result_bytes: serde_json::to_vec(&expected).unwrap().len(),
        max_result_depth: 2,
        max_print_bytes: 6,
        max_fixture_calls: 1,
    };
    let result = run_fixture_with_limits(&matching_worker(), source, &args, true, limits)
        .await
        .expect("the configured maxima are inclusive");
    assert_eq!(result, expected);
}

#[tokio::test]
async fn test_cv_005_successive_invocations_start_with_fresh_globals() {
    let worker = matching_worker();
    let result = run_fixture_interruptible(
        &worker,
        "session_secret = 'prior session'\nsession_secret",
        &BTreeMap::new(),
        true,
        FixtureLimits::default(),
        Duration::from_secs(5),
        pending(),
    )
    .await
    .expect("seed a global in a completed session");
    assert_eq!(result, json!("prior session"));

    assert_fresh_checked_session(&worker).await;
}

async fn assert_fresh_checked_session(worker: &Path) {
    let source = r#"
import ctx

secret_visible = True
try:
    session_secret  # type: ignore
except NameError:
    secret_visible = False

record = ctx.fixture_add_observation(args["body"])
{"secret_visible": secret_visible, "record": ctx.fixture_read_record(record["id"])}
"#;
    let body = "## Fresh session\nEvidence from the new invocation.";
    let args = BTreeMap::from([("body".into(), body.into())]);
    let result = run_fixture_interruptible(
        worker,
        source,
        &args,
        true,
        FixtureLimits::default(),
        Duration::from_secs(5),
        pending(),
    )
    .await
    .expect("complete a checked callback in the next session");
    assert_eq!(result["secret_visible"].as_bool(), Some(false));
    assert_eq!(result["record"]["body"].as_str(), Some(body));
    assert_eq!(result["record"]["revision"].as_i64(), Some(1));
}

#[cfg(unix)]
mod interruption {
    use std::{
        future::poll_fn,
        os::unix::fs::{PermissionsExt, symlink},
        sync::atomic::{AtomicBool, Ordering},
        task::Poll,
        thread,
    };

    use context_vault::FixtureInterruption;
    use tokio::{sync::Notify, time};

    use super::*;

    #[tokio::test]
    async fn test_cv_005_caller_can_interrupt_a_live_worker_and_run_a_fresh_session() {
        assert_interruption(FixtureInterruption::Requested).await;
    }

    #[tokio::test]
    async fn test_cv_005_invocation_deadline_discards_a_stalled_worker() {
        assert_interruption(FixtureInterruption::Deadline).await;
    }

    #[tokio::test]
    async fn test_cv_005_zero_deadline_interrupts_before_the_first_turn() {
        let outcome = run_fixture_interruptible(
            &matching_worker(),
            "42",
            &BTreeMap::new(),
            false,
            FixtureLimits::default(),
            Duration::ZERO,
            pending(),
        )
        .await;
        assert_confirmed_interruption(outcome, FixtureInterruption::Deadline);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn test_cv_005_caller_interrupt_remains_effective_after_the_final_reply() {
        assert_interruption_after_final_reply(FixtureInterruption::Requested).await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn test_cv_005_deadline_remains_effective_after_the_final_reply() {
        assert_interruption_after_final_reply(FixtureInterruption::Deadline).await;
    }

    async fn assert_interruption_after_final_reply(reason: FixtureInterruption) {
        let directory = WorkerDirectory::new();
        let worker = worker_with_stdout_tap(&directory, r#"python3 "$0.py" "$0""#);
        fs::write(
            worker.with_extension("py"),
            include_str!("support/gate_first_worker_reply.py"),
        )
        .unwrap();

        // A small wire reply leaves the host to expand a shared value into JSON.
        let source = "row = ['cv005_final_' + 'value'] * 150\n[row] * 150";
        let invocation_timeout = Duration::from_secs(2);
        let arm_interrupt = AtomicBool::new(false);
        let mut requested = false;
        let interrupt = poll_fn(|cx| {
            if requested {
                return Poll::Ready(());
            }
            if arm_interrupt.load(Ordering::Relaxed) {
                // Make the request ready for the next poll, as it could become
                // ready while the host is handling the already delivered reply.
                requested = true;
                cx.waker().wake_by_ref();
            }
            Poll::Pending
        });
        let args = BTreeMap::new();
        let run = run_fixture_interruptible(
            &worker,
            source,
            &args,
            false,
            FixtureLimits::default(),
            invocation_timeout,
            interrupt,
        );
        tokio::pin!(run);
        let outcome = time::timeout(Duration::from_secs(10), async {
            let output = worker.with_extension("output");
            tokio::select! {
                () = wait_for_worker_file(&output) => {}
                _ = &mut run => panic!("invocation ended before the worker returned a value"),
            }
            let reply = fs::read(output).unwrap();
            let marker = b"cv005_final_value";
            assert!(reply.windows(marker.len()).any(|bytes| bytes == marker));

            // Keep the invocation parked until the entire reply is readable.
            fs::write(worker.with_extension("release"), "").unwrap();
            wait_for_worker_file(&worker.with_extension("forwarded")).await;
            time::sleep(Duration::from_millis(1)).await;
            if reason == FixtureInterruption::Requested {
                arm_interrupt.store(true, Ordering::Relaxed);
            } else {
                // Model a stalled executor after the reply arrived. The clock
                // advances while the current-thread runtime cannot service timers.
                thread::sleep(invocation_timeout);
            }
            run.await
        })
        .await
        .expect("interruption and worker cleanup must return within the test bound");

        assert_confirmed_interruption(outcome, reason);
        assert_worker_exited(&worker);
    }

    async fn assert_interruption(reason: FixtureInterruption) {
        let directory = WorkerDirectory::new();
        let worker = observed_worker(&directory);
        let source = r#"
session_secret = 'interrupted session'
print('cv005_guest_' + 'running')
while True:
    pass
"#;
        let args = BTreeMap::new();
        let interrupt = Notify::new();
        let deadline = if reason == FixtureInterruption::Requested {
            Duration::from_secs(5)
        } else {
            // Let the invocation deadline expire before the worker request limit.
            Duration::from_millis(1_500)
        };
        let run = run_fixture_interruptible(
            &worker,
            source,
            &args,
            false,
            FixtureLimits::default(),
            deadline,
            interrupt.notified(),
        );
        let observe = async {
            let pid = wait_for_guest_print(&worker).await;
            assert!(
                signal_worker("-0", &pid),
                "guest worker must still be alive"
            );
            if reason == FixtureInterruption::Requested {
                interrupt.notify_one();
            } else {
                // Hold the live turn so the guest cannot reach its own computation
                // limit before the host deadline expires.
                assert!(signal_worker("-STOP", &pid), "stall the live worker");
            }
            pid
        };
        let (outcome, pid) =
            time::timeout(Duration::from_secs(8), async { tokio::join!(run, observe) })
                .await
                .expect("interruption and worker cleanup must return within the test bound");
        assert_confirmed_interruption(outcome, reason);
        assert!(!signal_worker("-0", &pid), "worker {pid} must have exited");

        assert_fresh_checked_session(&worker).await;
    }

    fn observed_worker(directory: &WorkerDirectory) -> PathBuf {
        worker_with_stdout_tap(directory, r#"/usr/bin/tee "$0.output""#)
    }

    fn worker_with_stdout_tap(directory: &WorkerDirectory, tap: &str) -> PathBuf {
        let worker = directory.0.join("observed-monty");
        symlink(matching_worker(), worker.with_extension("real")).unwrap();
        assert!(
            Command::new("mkfifo")
                .arg(worker.with_extension("pipe"))
                .status()
                .expect("create a pipe for observing worker output")
                .success()
        );
        // Keep Monty as the direct child. The tap copies its stdout while leaving
        // version validation and the Monty protocol unchanged.
        let wrapper = format!(
            r#"#!/bin/sh
if [ "$1" = --version ]; then
    exec "$0.real" "$@"
fi
printf '%s\n' "$$" > "$0.pid"
{tap} < "$0.pipe" &
exec "$0.real" "$@" > "$0.pipe"
"#
        );
        fs::write(&worker, wrapper).unwrap();
        fs::set_permissions(&worker, fs::Permissions::from_mode(0o700)).unwrap();
        worker
    }

    fn assert_confirmed_interruption(
        outcome: Result<Value, FixtureError>,
        reason: FixtureInterruption,
    ) {
        let Err(error) = outcome else {
            panic!("invocation returned a value after {reason:?}");
        };
        assert_eq!(
            error.kind(),
            FixtureErrorKind::Interrupted {
                reason,
                worker_exit_confirmed: true,
            },
            "{error:?}"
        );
    }

    fn assert_worker_exited(worker: &Path) {
        let pid = fs::read_to_string(worker.with_extension("pid")).expect("read worker PID");
        assert!(
            !signal_worker("-0", pid.trim()),
            "worker {pid} must have exited"
        );
    }

    async fn wait_for_worker_file(path: &Path) {
        while !path.try_exists().expect("check for worker tap signal") {
            time::sleep(Duration::from_millis(5)).await;
        }
    }

    async fn wait_for_guest_print(worker: &Path) -> String {
        let output = worker.with_extension("output");
        let marker = b"cv005_guest_running";
        loop {
            match fs::read(&output) {
                Ok(bytes) if bytes.windows(marker.len()).any(|window| window == marker) => {
                    return fs::read_to_string(worker.with_extension("pid"))
                        .expect("read the observed worker PID")
                        .trim()
                        .to_owned();
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => panic!("read the worker output: {error}"),
            }
            time::sleep(Duration::from_millis(5)).await;
        }
    }
}
