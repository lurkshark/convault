#![cfg(unix)]

use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use serde_json::Value;
use sha2::{Digest, Sha256};

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let root = env::temp_dir().join(format!(
                "cv-installed-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&root) {
                Ok(()) => return Self(root),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("{error}"),
            }
        }
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn worker_fixture() -> PathBuf {
    env::var_os("MONTY_BINARY")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("PATH").and_then(|path| {
                env::split_paths(&path)
                    .map(|dir| dir.join("monty"))
                    .find(|candidate| candidate.is_file())
            })
        })
        .expect("matching Monty fixture path")
        .canonicalize()
        .unwrap()
}

fn installed(cv: &Path, cwd: &Path) -> Command {
    let mut command = Command::new(cv);
    command
        .current_dir(cwd)
        .env_clear()
        .env("PATH", cv.parent().unwrap());
    command
}

fn run(command: &mut Command, succeeds: bool) -> Value {
    let output = command.output().unwrap();
    assert_eq!(output.status.success(), succeeds, "{command:?}: {output:?}");
    let report = if output.stdout.is_empty() {
        &output.stderr
    } else {
        &output.stdout
    };
    serde_json::from_slice(report).unwrap()
}

#[test]
fn test_cv_041_finds_matching_colocated_worker_from_outside_checkout() {
    let tmp = Temp::new();
    let bin = tmp.0.join("install").join("bin");
    fs::create_dir_all(&bin).unwrap();
    let cv = bin.join("cv");
    let worker = bin.join("monty");
    fs::copy(env!("CARGO_BIN_EXE_cv"), &cv).unwrap();
    fs::copy(worker_fixture(), &worker).unwrap();
    let caller = tmp.0.join("caller");
    fs::create_dir(&caller).unwrap();
    let doctor = run(installed(&cv, &caller).arg("doctor"), true);
    assert_eq!(doctor["sqlite_version"], rusqlite::version());
    assert_eq!(doctor["worker"]["version"], "monty-runtime 1.7.0");
    assert_eq!(
        doctor["worker"]["path"],
        worker.canonicalize().unwrap().to_str().unwrap()
    );
    assert_eq!(
        doctor["worker"]["sha256"],
        format!("{:x}", Sha256::digest(fs::read(&worker).unwrap()))
    );

    let vault = caller.join("vault");
    run(
        installed(&cv, &caller)
            .arg("init")
            .arg("--vault")
            .arg(vault),
        true,
    );
    fs::write(caller.join("read.py"), "import ctx\nctx.read_guidance()\n").unwrap();
    fs::write(caller.join("args.json"), "{}").unwrap();
    let report = run(
        installed(&cv, &caller).args([
            "exec",
            "--vault",
            "vault",
            "--actor",
            "reader",
            "--allow",
            "read",
            "--file",
            "read.py",
            "--args",
            "args.json",
        ]),
        true,
    );
    assert_eq!(report["value"]["ok"], true);
    assert_eq!(report["value"]["value"]["revision"], 1);
}

#[test]
fn test_cv_041_distinguishes_missing_and_mismatched_worker_and_honors_precedence() {
    let tmp = Temp::new();
    let root = tmp.0.canonicalize().unwrap();
    let cv = root.join("cv");
    fs::copy(env!("CARGO_BIN_EXE_cv"), &cv).unwrap();
    let missing = run(installed(&cv, &root).arg("doctor"), false);
    assert_eq!(missing["error"]["code"], "WORKER_NOT_FOUND");
    assert!(
        missing["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--worker")
    );
    let wrong = root.join("monty");
    fs::write(&wrong, "#!/bin/sh\nprintf '%s\\n' 'monty-runtime 0.0.0'\n").unwrap();
    fs::set_permissions(&wrong, fs::Permissions::from_mode(0o700)).unwrap();
    let mismatch = run(installed(&cv, &root).arg("doctor"), false);
    assert_eq!(mismatch["error"]["code"], "WORKER_MISMATCH");
    let hint = mismatch["error"]["message"].as_str().unwrap();
    assert!(
        hint.contains("0.0.0") && hint.contains("1.7.0"),
        "{mismatch}"
    );

    let real = worker_fixture();
    let env_worker = run(
        installed(&cv, &root)
            .arg("doctor")
            .env("MONTY_BINARY", &real),
        true,
    );
    assert_eq!(env_worker["worker"]["path"], real.to_str().unwrap());
    let explicit = run(
        installed(&cv, &root)
            .arg("doctor")
            .arg("--worker")
            .arg(&real)
            .env("MONTY_BINARY", &wrong),
        true,
    );
    assert_eq!(explicit, env_worker);
    let relative = run(
        installed(&cv, &root)
            .args(["doctor", "--worker", "./monty"])
            .env("MONTY_BINARY", real),
        false,
    );
    assert!(
        relative["error"]["message"]
            .as_str()
            .unwrap()
            .contains("absolute")
    );
}

fn help(cv: &Path, cwd: &Path, args: &[&str]) -> String {
    let output = installed(cv, cwd)
        .env("MONTY_BINARY", cwd.join("missing-worker"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{args:?}: {output:?}"
    );
    let page = String::from_utf8(output.stdout).unwrap();
    assert!(!page.trim().is_empty(), "{args:?} returned an empty page");
    page
}

#[test]
fn test_cv_051_help_is_available_without_a_worker_or_vault() {
    let tmp = Temp::new();
    let cv = tmp.0.join("cv");
    fs::copy(env!("CARGO_BIN_EXE_cv"), &cv).unwrap();
    let cwd = tmp.0.join("caller");
    fs::create_dir(&cwd).unwrap();

    let overview = help(&cv, &cwd, &["--help"]);
    assert_eq!(overview, help(&cv, &cwd, &["-h"]));
    assert_eq!(overview, help(&cv, &cwd, &["help"]));
    for term in ["Context Vault", "help setup", "help ctx"] {
        assert!(overview.contains(term), "{overview}");
    }
    for (command, option) in [
        ("doctor", "--worker"),
        ("probe", "monty"),
        ("init", "--vault"),
        ("info", "--vault"),
        ("backup", "--output"),
        ("restore", "--from"),
        ("export", "--output"),
        ("ingest", "--operation"),
        ("exec", "--file"),
        ("run", "--revision"),
    ] {
        assert!(overview.contains(command), "{overview}");
        let page = help(&cv, &cwd, &[command, "--help"]);
        assert!(page.contains(command) && page.contains(option), "{page}");
        assert_eq!(page, help(&cv, &cwd, &[command, "-h"]));
        assert_eq!(page, help(&cv, &cwd, &["help", command]));
    }

    let setup = help(&cv, &cwd, &["help", "setup"]);
    for term in [
        "--vault",
        "--actor",
        "--allow",
        "read",
        "work",
        "policy",
        "planner.inbox",
        "worker.next",
        "coordinator.brief",
        "help ctx",
    ] {
        assert!(setup.contains(term), "missing {term}: {setup}");
    }
    assert!(
        setup.contains("persistent") && setup.contains("stable"),
        "{setup}"
    );
    let ctx = help(&cv, &cwd, &["help", "ctx"]);
    for term in [
        "def read_guidance(",
        "def read_text(",
        "def claim_next_task(",
        "ok",
        "value",
        "error",
    ] {
        assert!(ctx.contains(term), "missing {term}: {ctx}");
    }

    let unknown = installed(&cv, &cwd)
        .args(["help", "no-such-topic"])
        .output()
        .unwrap();
    let error = String::from_utf8(unknown.stderr).unwrap();
    assert!(
        !unknown.status.success() && unknown.stdout.is_empty(),
        "{error}"
    );
    assert!(
        error.contains("no-such-topic") && error.contains("--help"),
        "{error}"
    );
    assert!(fs::read_dir(&cwd).unwrap().next().is_none());
}

#[test]
fn test_cv_051_installed_cli_runs_the_printed_setup_example() {
    let tmp = Temp::new();
    let root = tmp.0.canonicalize().unwrap();
    let bin = root.join("bin");
    fs::create_dir(&bin).unwrap();
    let cv = bin.join("cv");
    fs::copy(env!("CARGO_BIN_EXE_cv"), &cv).unwrap();
    fs::copy(worker_fixture(), bin.join("monty")).unwrap();
    let caller = root.join("caller");
    fs::create_dir(&caller).unwrap();
    let setup = help(&cv, &caller, &["help", "setup"]);
    let (_, fenced) = setup.split_once("```sh\n").expect("missing shell example");
    let (example, _) = fenced
        .split_once("\n```")
        .expect("unterminated shell example");

    let path = env::join_paths([bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")]).unwrap();
    let output = Command::new("/bin/sh")
        .args(["-ex", "-c", example])
        .current_dir(&caller)
        .env_clear()
        .env("PATH", path)
        .env("HOME", &caller)
        .env("TMPDIR", &caller)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "printed setup example failed: {output:?}"
    );
    let trace = String::from_utf8(output.stderr).unwrap();
    assert!(
        trace.lines().any(|line| {
            let words: Vec<_> = line.split_whitespace().collect();
            words.contains(&"exec") && words.windows(2).any(|pair| pair == ["--allow", "read"])
        }),
        "{trace}"
    );

    let stdout = String::from_utf8(output.stdout).unwrap();
    let reports: Vec<Value> = stdout
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let doctor = reports
        .iter()
        .find(|report| report.get("worker").is_some())
        .expect("missing doctor report");
    assert_eq!(
        doctor["worker"]["path"],
        bin.join("monty").to_str().unwrap()
    );
    assert_eq!(doctor["worker"]["version"], "monty-runtime 1.7.0");
    assert!(
        reports.iter().any(|report| report["vault_id"].is_string()),
        "{stdout}"
    );
    let report = reports
        .iter()
        .find(|report| report.get("execution_id").is_some())
        .expect("missing execution report");
    assert_eq!(report["status"], "completed");
    assert_eq!(report["value"]["ok"], true);
    assert_eq!(report["value"]["value"]["revision"], 1);
    assert_eq!(report["value"]["value"]["body"], "");
    assert_eq!(report["receipts"], serde_json::json!([]));
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a macOS host that permits applying a child network sandbox"]
fn test_cv_051_help_succeeds_with_network_access_denied() {
    let tmp = Temp::new();
    for args in [
        ["--help"].as_slice(),
        &["exec", "--help"],
        &["help", "setup"],
        &["help", "ctx"],
    ] {
        let output = Command::new("/usr/bin/sandbox-exec")
            .args(["-p", "(version 1) (allow default) (deny network*)"])
            .arg(env!("CARGO_BIN_EXE_cv"))
            .args(args)
            .current_dir(&tmp.0)
            .env_clear()
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert!(!output.stdout.is_empty() && output.stderr.is_empty());
    }
}
