use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use interchange::{InterchangeError, OkfImportPlan};
use runtime::{CommitStatus, ExecutionError, InvocationReport, Limits};
use serde_json::{Map, Value, json};
use vault::{SnapshotLimits, Vault, VaultError, VaultSession};

use super::{
    failure, invalid_arguments, invocation_id, local_success, open_input, read_input, read_option,
    report,
};

pub(super) enum Operation {
    Export(PathBuf),
    ImportPlan {
        directory: PathBuf,
        output: PathBuf,
        adopt_policy: bool,
    },
    ImportApply(PathBuf),
    Backup(PathBuf),
}

impl Operation {
    pub(super) fn parse(
        name: &str,
        mut args: impl Iterator<Item = OsString>,
    ) -> Result<Self, ExecutionError> {
        let action = match name {
            "export" => Self::Export(path_argument(args.next(), "export DIRECTORY")?),
            "backup" => Self::Backup(path_argument(args.next(), "backup FILE")?),
            "import-apply" => {
                if !args.next().is_some_and(|arg| arg == "--plan") {
                    return Err(invalid_arguments("import-apply requires --plan FILE"));
                }
                Self::ImportApply(path_argument(args.next(), "--plan FILE")?)
            }
            "import-plan" => {
                let directory = path_argument(args.next(), "import-plan DIRECTORY")?;
                let mut output = None;
                let mut adopt_policy = false;
                while let Some(flag) = args.next() {
                    match flag.to_str() {
                        Some("--output") => read_option(&mut output, "--output", &mut args)?,
                        Some("--adopt-policy") if !adopt_policy => adopt_policy = true,
                        _ => return Err(invalid_arguments(format!("unexpected option {flag:?}"))),
                    }
                }
                Self::ImportPlan {
                    directory,
                    output: path_argument(output, "--output FILE")?,
                    adopt_policy,
                }
            }
            _ => return Err(invalid_arguments(format!("unknown command {name:?}"))),
        };
        require_end(&mut args, name)?;
        Ok(action)
    }

    pub(super) fn execute(
        self,
        vault: &Vault,
        session: &VaultSession<'_>,
    ) -> Result<InvocationReport, ExecutionError> {
        let value = match self {
            Self::Export(directory) => {
                interchange::export(session, &directory, SnapshotLimits::default())
                    .map_err(interchange_error)?;
                json!({"directory": directory.to_string_lossy()})
            }
            Self::ImportPlan {
                directory,
                output,
                adopt_policy,
            } => plan_import(session, &directory, &output, adopt_policy)?,
            Self::ImportApply(path) => return apply_import(session, &path),
            Self::Backup(path) => {
                vault
                    .backup(&path)
                    .map_err(|error| recovery_error("BACKUP_FAILED", error, &path))?;
                json!({"path": path.to_string_lossy(), "change_log_epoch": vault.change_log_epoch().as_str()})
            }
        };
        Ok(local_success(value, CommitStatus::None, Vec::new()))
    }
}

pub(super) fn restore(mut args: impl Iterator<Item = OsString>) -> std::process::ExitCode {
    let restored = (|| {
        let backup = path_argument(args.next(), "restore BACKUP")?;
        let directory = path_argument(args.next(), "restore BACKUP DIRECTORY")?;
        require_end(&mut args, "restore")?;
        let vault = Vault::restore(&backup, &directory)
            .map_err(|error| recovery_error("RESTORE_FAILED", error, &directory))?;
        Ok((vault, directory))
    })();
    match restored {
        Ok((vault, directory)) => report(
            Some(vault.id().as_str()),
            Ok(local_success(
                json!({"directory": directory.to_string_lossy(), "change_log_epoch": vault.change_log_epoch().as_str()}),
                CommitStatus::Committed,
                Vec::new(),
            )),
        ),
        Err(error) => report(None, Err(error)),
    }
}

fn path_argument(value: Option<OsString>, name: &str) -> Result<PathBuf, ExecutionError> {
    value
        .filter(|path| !path.is_empty() && !path.as_encoded_bytes().starts_with(b"--"))
        .map(PathBuf::from)
        .ok_or_else(|| invalid_arguments(format!("expected {name}")))
}

fn require_end(
    args: &mut impl Iterator<Item = OsString>,
    name: &str,
) -> Result<(), ExecutionError> {
    if let Some(extra) = args.next() {
        return Err(invalid_arguments(format!(
            "unexpected argument to {name}: {extra:?}"
        )));
    }
    Ok(())
}

fn plan_import(
    session: &VaultSession<'_>,
    directory: &Path,
    output: &Path,
    adopt_policy: bool,
) -> Result<Value, ExecutionError> {
    let directory = std::path::absolute(directory)
        .map_err(|error| file_error("INPUT_ERROR", directory, error))?;
    let directory_text = directory
        .to_str()
        .ok_or_else(|| file_error("INPUT_ERROR", &directory, "bundle directory must be UTF-8"))?;
    let plan =
        interchange::plan_import(session, &directory, adopt_policy).map_err(interchange_error)?;
    let request_id = invocation_id();
    let document = json!({"directory": directory_text, "request_id": request_id, "plan": plan});
    save_plan(output, &request_id, &document)
        .map_err(|error| file_error("PLAN_WRITE_FAILED", output, error))?;
    Ok(json!({"path": output.to_string_lossy(), "conflicts": plan.vault_plan.conflicts}))
}

fn save_plan(output: &Path, request_id: &str, document: &Value) -> io::Result<()> {
    let staging = output.with_file_name(format!(".context-vault-plan-{request_id}"));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&staging)?;
    let result = (|| {
        serde_json::to_writer_pretty(&mut file, document)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::hard_link(&staging, output)
    })();
    drop(file);
    let _ = fs::remove_file(staging);
    result
}

fn apply_import(
    session: &VaultSession<'_>,
    path: &Path,
) -> Result<InvocationReport, ExecutionError> {
    let bytes = read_input(
        open_input(path)?,
        "import plan",
        Limits::default().max_memory_bytes,
    )?;
    let mut document: Map<String, Value> =
        serde_json::from_slice(&bytes).map_err(|error| file_error("INPUT_ERROR", path, error))?;
    let plan: OkfImportPlan =
        serde_json::from_value(document.remove("plan").unwrap_or(Value::Null))
            .map_err(|error| file_error("INPUT_ERROR", path, error))?;
    let directory = document
        .get("directory")
        .and_then(Value::as_str)
        .map(Path::new)
        .filter(|directory| directory.is_absolute())
        .ok_or_else(|| file_error("INPUT_ERROR", path, "expected an absolute bundle directory"))?;
    let request_id = document
        .get("request_id")
        .and_then(Value::as_str)
        .ok_or_else(|| file_error("INPUT_ERROR", path, "expected a request_id"))?;

    let receipts = Mutex::new(Vec::new());
    let on_commit = |receipt| receipts.lock().unwrap().push(receipt);
    let session = session.with_invocation(Instant::now() + Duration::from_secs(30), &on_commit);
    let result = interchange::apply_import(&session, directory, &plan, request_id)
        .map_err(interchange_error)?;
    Ok(local_success(
        json!(result),
        CommitStatus::Committed,
        receipts.into_inner().unwrap(),
    ))
}

fn interchange_error(error: InterchangeError) -> ExecutionError {
    match error {
        InterchangeError::InputChanged { path } => file_error(
            "IMPORT_INPUT_CHANGED",
            &path,
            "reviewed bundle input changed",
        ),
        InterchangeError::Io { path, source } => file_error("INTERCHANGE_IO_ERROR", &path, source),
        InterchangeError::InvalidInput { path, reason } => {
            file_error("INVALID_BUNDLE", &path, reason)
        }
        InterchangeError::UnsafePath { path } => {
            file_error("UNSAFE_BUNDLE_PATH", &path, "unsafe bundle path")
        }
        InterchangeError::UnsupportedPlanVersion { version } => failure(
            "UNSUPPORTED_PLAN_VERSION",
            format!("unsupported import plan version {version}"),
        ),
        InterchangeError::Vault(error) => vault_error("INTERCHANGE_FAILED", error),
        _ => failure("INTERCHANGE_FAILED", "interchange operation failed".into()),
    }
}

fn vault_error(fallback: &'static str, error: VaultError) -> ExecutionError {
    let message = error.to_string();
    let (code, detail) = match error {
        VaultError::ImportRejected { conflicts } => {
            ("IMPORT_REJECTED", Some(("conflicts", json!(conflicts))))
        }
        VaultError::CapabilityDenied { operation } => {
            ("CAPABILITY_DENIED", Some(("operation", json!(operation))))
        }
        VaultError::ValidationError { field } => {
            ("VALIDATION_ERROR", Some(("field", json!(field))))
        }
        VaultError::IdempotencyConflict { request_id } => (
            "IDEMPOTENCY_CONFLICT",
            Some(("request_id", json!(request_id))),
        ),
        VaultError::Busy => ("BUSY", None),
        VaultError::DeadlineExceeded => ("LIMIT_EXCEEDED", Some(("resource", json!("time")))),
        _ => (fallback, None),
    };
    let mut error = failure(code, message);
    if let Some((key, value)) = detail {
        error.details.insert(key.into(), value);
    }
    error
}

fn recovery_error(code: &'static str, error: VaultError, path: &Path) -> ExecutionError {
    let mut error = vault_error(code, error);
    error
        .details
        .insert("path".into(), json!(path.to_string_lossy()));
    error
}

fn file_error(code: &'static str, path: &Path, reason: impl std::fmt::Display) -> ExecutionError {
    let mut error = failure(code, format!("{}: {reason}", path.display()));
    error
        .details
        .insert("path".into(), json!(path.to_string_lossy()));
    error
}
