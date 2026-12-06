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
