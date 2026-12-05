use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use runtime::{CommitStatus, ExecutionError, ExecutionReport, Limits, Runtime};
use serde_json::{Map, Value, json};
use vault::{Mode, Vault, VaultError};

const MAX_SOURCE_BYTES: usize = 256 * 1024;
const USAGE: &str = "Usage: context-vault init DIRECTORY\n\
    context-vault --vault DIRECTORY --actor LABEL --mode read|work|policy exec \
    (--file FILE | -c SOURCE) [--args-file FILE]";

pub(super) fn run(args: impl Iterator<Item = OsString>) -> ExitCode {
    let mut args = args.peekable();
    if args.next_if(|arg| arg == "init").is_some() {
        return initialize(args);
    }

    let invocation_id = invocation_id();
    let command = match Exec::parse(args) {
        Ok(command) => command,
        Err(error) => return report(&invocation_id, None, Err(error)),
    };
    let vault = match Vault::open(&command.vault) {
        Ok(vault) => vault,
        Err(error) => {
            let code = match error {
                VaultError::MissingVault => "VAULT_NOT_INITIALIZED",
                _ => "VAULT_OPEN_FAILED",
            };
            return report(&invocation_id, None, Err(failure(code, error.to_string())));
        }
    };
    report(
        &invocation_id,
        Some(vault.id().as_str()),
        command.execute(&vault),
    )
}

fn initialize(mut args: impl Iterator<Item = OsString>) -> ExitCode {
    let Some(directory) = args.next().filter(|path| !path.is_empty()) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if args.next().is_some() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    match Vault::initialize(Path::new(&directory)) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("VAULT_INIT_FAILED: {error}");
            ExitCode::FAILURE
        }
    }
}

struct Exec {
    vault: PathBuf,
    actor: String,
    mode: Mode,
    source: Source,
    args_file: Option<PathBuf>,
}

enum Source {
    Inline(OsString),
    File(PathBuf),
}

impl Exec {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self, ExecutionError> {
        let (mut vault, mut actor, mut mode) = (None, None, None);
        loop {
            match args.next().as_deref().and_then(OsStr::to_str) {
                Some("--vault") => read_option(&mut vault, "--vault", &mut args)?,
                Some("--actor") => read_option(&mut actor, "--actor", &mut args)?,
                Some("--mode") => read_option(&mut mode, "--mode", &mut args)?,
                Some("exec") => break,
                _ => return Err(invalid_arguments("expected vault options followed by exec")),
            }
        }
        let vault = vault
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| invalid_arguments("--vault requires a directory"))?;
        let actor = actor
            .and_then(|label| label.into_string().ok())
            .filter(|label| !label.trim().is_empty())
            .ok_or_else(|| invalid_arguments("--actor requires a nonempty UTF-8 label"))?;
        let mode = match mode.as_deref().and_then(OsStr::to_str) {
            Some("read") => Mode::Read,
            Some("work") => Mode::Work,
            Some("policy") => Mode::Policy,
            _ => return Err(invalid_arguments("--mode must be read, work, or policy")),
        };

        let (mut file, mut inline, mut args_file) = (None, None, None);
        while let Some(flag) = args.next() {
            match flag.to_str() {
                Some("--file") => read_option(&mut file, "--file", &mut args)?,
                Some("-c") => read_option(&mut inline, "-c", &mut args)?,
                Some("--args-file") => read_option(&mut args_file, "--args-file", &mut args)?,
                _ => return Err(invalid_arguments(format!("unexpected option {flag:?}"))),
            }
        }
        let source = match (file, inline) {
            (Some(file), None) => Source::File(file.into()),
            (None, Some(inline)) => Source::Inline(inline),
            _ => return Err(invalid_arguments("specify exactly one of --file and -c")),
        };
        Ok(Self {
            vault,
            actor,
            mode,
            source,
            args_file: args_file.map(PathBuf::from),
        })
    }

    fn execute(self, vault: &Vault) -> Result<ExecutionReport, ExecutionError> {
        let limits = Limits::default();
        let source = self.source.read()?;
        let args = match self.args_file {
            Some(path) => {
                let bytes = read_input(open_input(&path)?, "args file", limits.max_memory_bytes)?;
                serde_json::from_slice(&bytes).map_err(|error| {
                    failure(
                        "INPUT_ERROR",
                        format!("expected a JSON object in --args-file: {error}"),
                    )
                })?
            }
            None => Map::new(),
        };
        let session = vault.session(&self.actor, self.mode);
        Ok(Runtime::new()?.execute_with_receipts(&session, &source, args, limits))
    }
}

impl Source {
    fn read(self) -> Result<String, ExecutionError> {
        let bytes = match self {
            Self::Inline(source) => {
                let source = source
                    .into_string()
                    .map_err(|_| invalid_source_encoding())?;
                check_size(source.len(), "source", MAX_SOURCE_BYTES)?;
                return Ok(source);
            }
            Self::File(path) if path.as_os_str() == "-" => {
                read_input(io::stdin().lock(), "source", MAX_SOURCE_BYTES)?
            }
            Self::File(path) => read_input(open_input(&path)?, "source", MAX_SOURCE_BYTES)?,
        };
        String::from_utf8(bytes).map_err(|_| invalid_source_encoding())
    }
}

fn read_option(
    slot: &mut Option<OsString>,
    flag: &str,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<(), ExecutionError> {
    if slot.is_some() {
        return Err(invalid_arguments(format!(
            "{flag} may only be supplied once"
        )));
    }
    let value = args
        .next()
        .ok_or_else(|| invalid_arguments(format!("{flag} requires a value")))?;
    *slot = Some(value);
    Ok(())
}

fn open_input(path: &Path) -> Result<File, ExecutionError> {
    File::open(path)
        .map_err(|error| failure("INPUT_ERROR", format!("could not open {path:?}: {error}")))
}

fn read_input(input: impl Read, name: &str, max_bytes: usize) -> Result<Vec<u8>, ExecutionError> {
    let mut bytes = Vec::new();
    input
        .take(max_bytes as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| failure("INPUT_ERROR", format!("could not read {name}: {error}")))?;
    check_size(bytes.len(), name, max_bytes)?;
    Ok(bytes)
}

fn check_size(size: usize, name: &str, max_bytes: usize) -> Result<(), ExecutionError> {
    if size > max_bytes {
        let mut error = failure(
            "LIMIT_EXCEEDED",
            format!("{name} exceeds {max_bytes} bytes"),
        );
        error.details.insert("resource".into(), json!(name));
        return Err(error);
    }
    Ok(())
}

fn invalid_source_encoding() -> ExecutionError {
    failure("INPUT_ERROR", "Python source must be UTF-8".into())
}

fn invalid_arguments(message: impl std::fmt::Display) -> ExecutionError {
    failure("INVALID_ARGUMENTS", format!("{message}\n{USAGE}"))
}

fn failure(code: &'static str, message: String) -> ExecutionError {
    ExecutionError {
        code,
        message,
        details: Map::new(),
        stdout: String::new(),
    }
}

fn invocation_id() -> String {
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("inv_{timestamp:x}_{:x}_{sequence:x}", process::id())
}

fn report(
    invocation_id: &str,
    vault_id: Option<&str>,
    execution: Result<ExecutionReport, ExecutionError>,
) -> ExitCode {
    let report = execution.unwrap_or_else(|error| ExecutionReport {
        result: Err(error),
        receipts: Vec::new(),
        commit_status: CommitStatus::None,
    });
    let commit_status = match report.commit_status {
        CommitStatus::None => "none",
        CommitStatus::Committed => "committed",
        CommitStatus::Partial => "partial",
    };
    let receipts: Vec<_> = report
        .receipts
        .into_iter()
        .map(|receipt| {
            json!({
                "request_id": receipt.request_id,
                "operation": receipt.operation,
                "committed": true,
                "replayed": receipt.replayed,
            })
        })
        .collect();
    let (status, exit, result, stdout, error) = match report.result {
        Ok(execution) => (
            "succeeded",
            0,
            execution.value,
            execution.stdout,
            Value::Null,
        ),
        Err(error) => {
            let (status, exit) = match error.code {
                "INVALID_ARGUMENTS" | "INPUT_ERROR" => ("failed", 2),
                "LIMIT_EXCEEDED"
                    if error.details.get("resource").and_then(Value::as_str) == Some("time") =>
                {
                    ("timed_out", 124)
                }
                _ => ("failed", 1),
            };
            let diagnostic = json!({
                "code": error.code,
                "message": error.message,
                "details": error.details,
            });
            (status, exit, Value::Null, error.stdout, diagnostic)
        }
    };
    let envelope = json!({
        "api_version": "context-vault/0.2",
        "vault_id": vault_id,
        "invocation_id": invocation_id,
        "execution_status": status,
        "commit_status": commit_status,
        "receipts": receipts,
        "result": result,
        "stdout": stdout,
        "error": error,
    });
    let mut output = io::stdout().lock();
    if let Err(error) = writeln!(output, "{envelope}").and_then(|()| output.flush()) {
        eprintln!("could not write execution envelope: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::from(exit)
}
