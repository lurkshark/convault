use std::{
    env,
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    process::ExitCode,
};

use context_vault::ExecutionFailure;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{exec_failure, parse_flags};

pub(super) fn worker_path(explicit: Option<&OsString>) -> Result<PathBuf, ExecutionFailure> {
    let override_path = explicit.cloned().or_else(|| env::var_os("MONTY_BINARY"));
    let path = if let Some(path) = override_path {
        PathBuf::from(path)
    } else {
        let executable = env::current_exe()
            .and_then(|path| path.canonicalize())
            .map_err(|error| {
                exec_failure(
                    "WORKER_ERROR",
                    format!("could not locate the installed cv: {error}"),
                )
            })?;
        executable.with_file_name(format!("monty{}", env::consts::EXE_SUFFIX))
    };
    if !path.is_absolute() {
        return Err(exec_failure(
            "WORKER_ERROR",
            "supply an absolute Monty path through --worker or MONTY_BINARY",
        ));
    }
    match path.metadata() {
        Ok(metadata) if metadata.is_file() => Ok(path),
        Ok(_) => Err(exec_failure(
            "WORKER_ERROR",
            format!("{} is not a worker file", path.display()),
        )),
        Err(error) => Err(worker_error(&path, error)),
    }
}

pub(super) async fn doctor(argv: impl Iterator<Item = OsString>) -> ExitCode {
    let result = async {
        let flags = parse_flags(argv, &["--worker"])?;
        let worker = worker_path(flags.get("--worker"))?;
        let version = context_vault::verify_worker(&worker)
            .await
            .map_err(|error| worker_error(&worker, error))?;
        let hash = hash_file(worker.as_os_str()).map_err(|error| worker_error(&worker, error))?;
        Ok::<Value, ExecutionFailure>(json!({
            "cli_version": env!("CARGO_PKG_VERSION"),
            "target": build_target(),
            "sqlite_version": context_vault::linked_sqlite_version(),
            "worker": {"path":worker.display().to_string(), "version":version, "sha256":hash},
        }))
    }
    .await;
    match result {
        Ok(details) => {
            println!("{details}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!(
                "{}",
                json!({"error":{"code":error.code,"message":error.message}})
            );
            ExitCode::FAILURE
        }
    }
}

fn worker_error(path: &Path, error: io::Error) -> ExecutionFailure {
    let code = match error.kind() {
        io::ErrorKind::NotFound => "WORKER_NOT_FOUND",
        io::ErrorKind::InvalidData => "WORKER_MISMATCH",
        _ => "WORKER_ERROR",
    };
    exec_failure(
        code,
        format!(
            "{}: {error}. Install the matching Monty worker beside cv or set an absolute --worker path.",
            path.display()
        ),
    )
}

fn hash_file(path: &OsStr) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut buffer = [0; 64 * 1024];
    let mut hash = Sha256::new();
    loop {
        let size = file.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        hash.update(&buffer[..size]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn build_target() -> String {
    let arch = env::consts::ARCH;
    match env::consts::OS {
        "macos" => format!("{arch}-apple-darwin"),
        "linux" if cfg!(target_env = "gnu") => format!("{arch}-unknown-linux-gnu"),
        "linux" if cfg!(target_env = "musl") => format!("{arch}-unknown-linux-musl"),
        os => format!("{arch}-{os}"),
    }
}
