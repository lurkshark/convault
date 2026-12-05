#![cfg(unix)]

mod support;

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use runtime::{Limits, Runtime};
use serde_json::json;
use support::{TestDirectory, object};
use vault::Mode;

const PROBE: &str = "RUNTIME_EVAL_WORKER_SELECTION_CHILD";

fn installed_worker() -> PathBuf {
    if let Some(binary) = env::var_os("MONTY_BINARY") {
        return fs::canonicalize(binary).expect("resolve configured Monty fixture");
    }
    env::split_paths(&env::var_os("PATH").expect("PATH is set"))
        .map(|directory| directory.join("monty"))
        .find(|path| path.is_file())
        .expect("install Monty 1.7.0 or set MONTY_BINARY")
        .canonicalize()
        .expect("resolve Monty fixture from PATH")
}

fn check_worker(
    directory: &Path,
    path: &str,
    configured: Option<&OsStr>,
    expected: &str,
) -> Result<(), String> {
    let mut command = Command::new(env::current_exe().expect("find eval executable"));
    command
        .args(["--exact", "test_run_002_selects_and_checks_the_worker"])
        .current_dir(directory)
        .env(PROBE, expected)
        .env("PATH", path)
        .env_remove("MONTY_BINARY");
    if let Some(binary) = configured {
        command.env("MONTY_BINARY", binary);
    }
    let output = command.output().expect("start worker selection probe");
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "PATH={path:?}, MONTY_BINARY={configured:?}, expected {expected}:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

#[test]
fn test_run_002_selects_and_checks_the_worker() {
    if let Ok(expected) = env::var(PROBE) {
        let runtime = Runtime::new();
        if expected == "ready" {
            let root = TestDirectory::new();
            let vault = root.vault("selected");
            let value = runtime
                .expect("open the selected worker")
                .execute(
                    &vault.session("worker-probe", Mode::Read),
                    "args['value'] + 1",
                    object(json!({"value": 41})),
                    Limits::default(),
                )
                .expect("execute in the selected worker")
                .value;
            assert_eq!(value, 42);
        } else {
            let error = match runtime {
                Ok(_) => panic!("worker selection unexpectedly succeeded: expected {expected}"),
                Err(error) => error,
            };
            assert_eq!(error.code, expected, "{error:?}");
        }
        return;
    }

    let installed = installed_worker();
    let version = Command::new(&installed)
        .arg("--version")
        .output()
        .expect("check Monty fixture");
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        "monty-runtime 1.7.0"
    );

    let root = TestDirectory::new();
    for directory in ["compatible", "mismatched", "empty"] {
        fs::create_dir(root.0.join(directory)).expect("create PATH entry");
    }
    symlink(&installed, root.0.join("compatible/monty")).expect("link the actual Monty worker");
    let mismatch = root.0.join("mismatched/monty");
    fs::write(
        &mismatch,
        "#!/bin/sh\nprintf '%s\\n' 'monty-runtime 1.7.1'\n",
    )
    .unwrap();
    fs::set_permissions(&mismatch, fs::Permissions::from_mode(0o755)).unwrap();

    let cases = [
        ("compatible", None, "ready"),
        ("mismatched", Some(installed.as_os_str()), "ready"),
        ("mismatched", Some(OsStr::new("compatible/monty")), "ready"),
        ("empty", None, "WORKER_MISSING"),
        (
            "compatible",
            Some(OsStr::new("empty/monty")),
            "WORKER_MISSING",
        ),
        ("mismatched", None, "WORKER_VERSION_MISMATCH"),
        (
            "compatible",
            Some(mismatch.as_os_str()),
            "WORKER_VERSION_MISMATCH",
        ),
    ];
    let failures: Vec<_> = cases
        .into_iter()
        .filter_map(|(path, configured, expected)| {
            check_worker(&root.0, path, configured, expected).err()
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
