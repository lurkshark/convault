use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use runtime::{
    CommitStatus, ExecutionError, ExecutionReport, InvocationMetadata, InvocationReport, Limits,
    Runtime,
};
use serde_json::{Map, Value, json};
use vault::{CommitReceipt, Mode, Vault, VaultError};

mod operations;

const MAX_SOURCE_BYTES: usize = 256 * 1024;
const USAGE: &str = "Usage: context-vault init DIRECTORY\n\
    context-vault --vault DIRECTORY --actor LABEL --mode read|work|policy exec \
    (--file FILE | -c SOURCE) [--args-file FILE]\n\
    context-vault --vault DIRECTORY --actor LABEL --mode read|work|policy run ALIAS \
    [--args-file FILE] [--expected-revision REVISION]\n\
    context-vault --vault DIRECTORY describe [TOPIC]\n\
    context-vault --vault DIRECTORY procedures list\n\
    context-vault --vault DIRECTORY --actor LABEL --mode read|work|policy export DIRECTORY\n\
    context-vault --vault DIRECTORY --actor LABEL --mode read|work|policy import-plan DIRECTORY \
    --output FILE [--adopt-policy]\n\
    context-vault --vault DIRECTORY --actor LABEL --mode work|policy import-apply --plan FILE\n\
    context-vault --vault DIRECTORY --actor LABEL --mode read|work|policy backup FILE\n\
    context-vault restore BACKUP DIRECTORY";

pub(super) fn run(args: impl Iterator<Item = OsString>) -> ExitCode {
    let mut args = args.peekable();
    if args.next_if(|arg| arg == "init").is_some() {
        return initialize(args);
    }
    if args.next_if(|arg| arg == "restore").is_some() {
        return operations::restore(args);
    }

    let command = match Command::parse(args) {
        Ok(command) => command,
        Err(error) => return report(None, Err(error)),
    };
    let vault = match Vault::open(&command.vault) {
        Ok(vault) => vault,
        Err(error) => {
            let code = match error {
                VaultError::MissingVault => "VAULT_NOT_INITIALIZED",
                _ => "VAULT_OPEN_FAILED",
            };
            return report(None, Err(failure(code, error.to_string())));
        }
    };
    report(Some(vault.id().as_str()), command.execute(&vault))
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

struct Command {
    vault: PathBuf,
    actor: String,
    mode: Mode,
    action: Action,
}

enum Action {
    Exec {
        source: Source,
        args_file: Option<PathBuf>,
    },
    Run {
        alias: String,
        args_file: Option<PathBuf>,
        expected_revision: Option<u64>,
    },
    Describe(Option<String>),
    ListProcedures,
    Portability(operations::Operation),
}

enum Source {
    Inline(OsString),
    File(PathBuf),
}

impl Command {
    fn parse(args: impl Iterator<Item = OsString>) -> Result<Self, ExecutionError> {
        let mut args = args.peekable();
        let (mut vault, mut actor, mut mode) = (None, None, None);
        while let Some(flag) = args.peek().and_then(|arg| arg.to_str()) {
            let (slot, name) = match flag {
                "--vault" => (&mut vault, "--vault"),
                "--actor" => (&mut actor, "--actor"),
                "--mode" => (&mut mode, "--mode"),
                _ => break,
            };
            args.next();
            read_option(slot, name, &mut args)?;
        }
        let vault = vault
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| invalid_arguments("--vault requires a directory"))?;
        let action = match args.next().as_deref().and_then(OsStr::to_str) {
            Some("exec") => Action::parse_exec(args)?,
            Some("run") => Action::parse_run(args)?,
            Some("describe") => {
                let topic = args
                    .next()
                    .map(|value| positional_text(value, "TOPIC"))
                    .transpose()?;
                if args.next().is_some() {
                    return Err(invalid_arguments("describe accepts at most one topic"));
                }
                Action::Describe(topic)
            }
            Some("procedures") => {
                if !args.next().is_some_and(|arg| arg == "list") || args.next().is_some() {
                    return Err(invalid_arguments("expected procedures list"));
                }
                Action::ListProcedures
            }
            Some(name) => Action::Portability(operations::Operation::parse(name, args)?),
            None => return Err(invalid_arguments("expected a vault command")),
        };
        let (actor, mode) = match action {
            Action::Describe(_) | Action::ListProcedures => {
                let (actor, _) = explicit_authority(
                    actor.or_else(|| Some("cli".into())),
                    mode.or_else(|| Some("read".into())),
                )?;
                (actor, Mode::Read)
            }
            _ => explicit_authority(actor, mode)?,
        };
        Ok(Self {
            vault,
            actor,
            mode,
            action,
        })
    }

    fn execute(self, vault: &Vault) -> Result<InvocationReport, ExecutionError> {
        let limits = Limits::default();
        let session = vault.session(&self.actor, self.mode);
        Ok(match self.action {
            Action::Exec { source, args_file } => {
                let source = source.read()?;
                let args = read_args(args_file, limits)?;
                Runtime::new()?.execute_with_metadata(&session, &source, args, limits)
            }
            Action::Run {
                alias,
                args_file,
                expected_revision,
            } => {
                let args = read_args(args_file, limits)?;
                Runtime::new()?.run(&session, &alias, args, expected_revision, limits)
            }
            Action::Describe(topic) => Runtime::new()?.execute_with_metadata(
                &session,
                "import context\ncontext.describe(args['topic'])",
                Map::from_iter([("topic".into(), json!(topic))]),
                limits,
            ),
            Action::ListProcedures => Runtime::new()?.execute_with_metadata(
                &session,
                "import context\ncontext.list_procedures()",
                Map::new(),
                limits,
            ),
            Action::Portability(operation) => return operation.execute(vault, &session),
        })
    }
}

impl Action {
    fn parse_exec(mut args: impl Iterator<Item = OsString>) -> Result<Self, ExecutionError> {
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
        Ok(Self::Exec {
            source,
            args_file: args_file.map(PathBuf::from),
        })
    }

    fn parse_run(mut args: impl Iterator<Item = OsString>) -> Result<Self, ExecutionError> {
        let alias = args
            .next()
            .ok_or_else(|| invalid_arguments("run requires an alias"))?;
        let alias = positional_text(alias, "ALIAS")?;
        let (mut args_file, mut revision) = (None, None);
        while let Some(flag) = args.next() {
            match flag.to_str() {
                Some("--args-file") => read_option(&mut args_file, "--args-file", &mut args)?,
                Some("--expected-revision") => {
                    read_option(&mut revision, "--expected-revision", &mut args)?
                }
                _ => return Err(invalid_arguments(format!("unexpected option {flag:?}"))),
            }
        }
        let expected_revision = revision
            .map(|value| {
                value
                    .to_str()
                    .and_then(|text| text.parse().ok())
                    .ok_or_else(|| {
                        invalid_arguments("--expected-revision requires a nonnegative integer")
                    })
            })
            .transpose()?;
        Ok(Self::Run {
            alias,
            args_file: args_file.map(PathBuf::from),
            expected_revision,
        })
    }
}

fn explicit_authority(
    actor: Option<OsString>,
    mode: Option<OsString>,
) -> Result<(String, Mode), ExecutionError> {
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
    Ok((actor, mode))
}

fn positional_text(value: OsString, name: &str) -> Result<String, ExecutionError> {
    value
        .into_string()
        .ok()
        .filter(|text| !text.trim().is_empty() && !text.starts_with('-'))
        .ok_or_else(|| invalid_arguments(format!("expected a nonempty UTF-8 {name}")))
}

fn read_args(path: Option<PathBuf>, limits: Limits) -> Result<Map<String, Value>, ExecutionError> {
    let Some(path) = path else {
        return Ok(Map::new());
    };
    let bytes = read_input(open_input(&path)?, "args file", limits.max_memory_bytes)?;
    serde_json::from_slice(&bytes).map_err(|error| {
        failure(
            "INPUT_ERROR",
            format!("expected a JSON object in --args-file: {error}"),
        )
    })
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

fn local_metadata(result_bytes: usize) -> InvocationMetadata {
    InvocationMetadata {
        invocation_id: invocation_id(),
        procedures: Vec::new(),
        host_calls: 0,
        returned_bytes: 0,
        result_bytes,
    }
}

fn local_success(
    value: Value,
    commit_status: CommitStatus,
    receipts: Vec<CommitReceipt>,
) -> InvocationReport {
    let result_bytes = value.to_string().len();
    InvocationReport {
        execution: ExecutionReport {
            result: Ok(runtime::Execution {
                stdout: String::new(),
                value,
            }),
            receipts,
            commit_status,
        },
        metadata: local_metadata(result_bytes),
    }
}

fn report(
    vault_id: Option<&str>,
    invocation: Result<InvocationReport, ExecutionError>,
) -> ExitCode {
    let InvocationReport {
        execution,
        metadata,
    } = invocation.unwrap_or_else(|error| InvocationReport {
        execution: ExecutionReport {
            result: Err(error),
            receipts: Vec::new(),
            commit_status: CommitStatus::None,
        },
        metadata: local_metadata(0),
    });
    let commit_status = match execution.commit_status {
        CommitStatus::None => "none",
        CommitStatus::Committed => "committed",
        CommitStatus::Partial => "partial",
    };
    let receipts: Vec<_> = execution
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
    let procedures: Vec<_> = metadata
        .procedures
        .into_iter()
        .map(|procedure| {
            json!({
                "alias": procedure.alias,
                "revision": procedure.revision,
                "source_hash": procedure.source_hash,
            })
        })
        .collect();
    let (status, exit, result, stdout, error) = match execution.result {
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
        "invocation_id": metadata.invocation_id,
        "execution_status": status,
        "metadata": {
            "procedures": procedures,
            "host_calls": metadata.host_calls,
            "returned_bytes": metadata.returned_bytes,
            "result_bytes": metadata.result_bytes,
        },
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
