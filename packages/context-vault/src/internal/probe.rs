use std::{
    collections::BTreeMap,
    env,
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read},
    path::{self, Path},
    process::{self, ExitCode},
    time::{SystemTime, UNIX_EPOCH},
};

use context_vault::{
    ExecutionFailure, ExecutionFailureStatus, ExecutionOptions, ExecutionReport, FixtureLimits,
    VaultErrorKind, VaultGrant, VaultStore,
};
use serde_json::{Value, json};

const ROUNDTRIP: &str = include_str!("../../../../handoff/runtime/scripts/roundtrip.py");

#[derive(Clone, Copy)]
enum Builtin {
    WorkerNext,
    PlannerInbox,
}

impl Builtin {
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "worker.next" => Some(Self::WorkerNext),
            "planner.inbox" => Some(Self::PlannerInbox),
            _ => None,
        }
    }

    fn allows(self, grant: VaultGrant) -> bool {
        match self {
            Self::WorkerNext => matches!(grant, VaultGrant::Read | VaultGrant::Work),
            Self::PlannerInbox => grant == VaultGrant::Read,
        }
    }
}

#[tokio::main(flavor = "current_thread")]
pub(super) async fn run() -> ExitCode {
    let mut argv = env::args_os().skip(1);
    match argv.next().as_deref().and_then(OsStr::to_str) {
        Some("probe") => match (argv.next(), argv.next()) {
            (Some(worker), None) => probe(Path::new(&worker)).await,
            _ => usage(),
        },
        Some(command @ ("init" | "info")) => match (argv.next(), argv.next(), argv.next()) {
            (Some(option), Some(vault), None) if option == "--vault" => {
                vault_info(Path::new(&vault), command == "init")
            }
            _ => usage(),
        },
        Some("exec") => exec(argv, false).await,
        Some("run") => exec(argv, true).await,
        _ => usage(),
    }
}

async fn probe(worker: &Path) -> ExitCode {
    let args = BTreeMap::from([(
        "body".into(),
        "## Evidence\nA synthetic observation.\n".into(),
    )]);
    match context_vault::run_fixture(worker, ROUNDTRIP, &args, true).await {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn vault_info(vault: &Path, initialize: bool) -> ExitCode {
    let store = if initialize {
        VaultStore::initialize(vault)
    } else {
        VaultStore::open(vault)
    };
    match store.and_then(|store| store.info()) {
        Ok(info) => {
            println!(
                "{}",
                json!({
                    "schema_version": info.schema_version,
                    "vault_id": info.vault_id,
                    "instance_epoch": info.instance_epoch,
                    "sqlite_version": info.sqlite_version,
                    "connection": {
                        "journal_mode": info.connection.journal_mode,
                        "synchronous": info.connection.synchronous,
                        "foreign_keys": info.connection.foreign_keys,
                        "busy_timeout_ms": info.connection.busy_timeout_ms,
                    },
                })
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            let code = vault_error_code(error.kind());
            eprintln!(
                "{}",
                json!({ "error": { "code": code, "message": error.to_string() } })
            );
            ExitCode::FAILURE
        }
    }
}

fn vault_error_code(kind: VaultErrorKind) -> &'static str {
    match kind {
        VaultErrorKind::NotInitialized => "NOT_INITIALIZED",
        VaultErrorKind::UnrelatedDatabase => "UNRELATED_DATABASE",
        VaultErrorKind::UnsupportedSchema => "UNSUPPORTED_SCHEMA",
        VaultErrorKind::Busy => "BUSY",
        _ => "OTHER",
    }
}

async fn exec(argv: impl Iterator<Item = OsString>, builtin: bool) -> ExitCode {
    let report = match execute(argv, builtin).await {
        Ok(report) => report,
        Err(error) => ExecutionReport {
            execution_id: format!(
                "exec-{}-{}-0",
                process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ),
            prints: String::new(),
            receipts: Vec::new(),
            unresolved_request_ids: Vec::new(),
            outcome: Err(error),
        },
    };

    let mut output = json!({
        "execution_id": report.execution_id,
        "prints": report.prints,
        "receipts": report.receipts.into_iter().map(|receipt| {
            let mut value = json!({
                "request_id": receipt.request_id, "operation": receipt.operation,
                "replayed": receipt.replayed, "changed": receipt.changed, "commit_seq": receipt.commit_seq,
            });
            if let Some(range) = receipt.seq_range() {
                value["seq_range"] = json!({"first": range.first, "last": range.last});
            }
            value
        }).collect::<Vec<_>>(),
        "unresolved_request_ids": report.unresolved_request_ids,
    });
    let status = match report.outcome {
        Ok(value) => {
            output["status"] = json!("completed");
            output["value"] = value;
            ExitCode::SUCCESS
        }
        Err(error) => {
            output["status"] = json!(match error.status {
                ExecutionFailureStatus::NotCommitted => "not_committed",
                ExecutionFailureStatus::Unknown => "unknown",
                _ => "failed",
            });
            output["error"] = json!({ "code": error.code, "message": error.message });
            ExitCode::FAILURE
        }
    };
    println!("{output}");
    status
}

async fn execute(
    mut argv: impl Iterator<Item = OsString>,
    builtin: bool,
) -> Result<ExecutionReport, ExecutionFailure> {
    let invalid = |message: &str| exec_failure("VALIDATION_ERROR", message);
    let mut flags = BTreeMap::new();
    let mut program = None;
    while let Some(flag) = argv.next() {
        let key = match flag.to_str() {
            Some("--vault") => "vault",
            Some("--actor") => "actor",
            Some("--allow") => "allow",
            Some("--file") if !builtin => "file",
            Some("--args") => "args",
            Some("--worker") => "worker",
            Some(name) if builtin && program.is_none() => {
                program = Some(
                    Builtin::from_name(name)
                        .ok_or_else(|| invalid("unexpected execution option or program name"))?,
                );
                continue;
            }
            _ => return Err(invalid("unexpected execution option or program name")),
        };
        let value = argv
            .next()
            .ok_or_else(|| invalid(&format!("missing value for --{key}")))?;
        if flags.insert(key, value).is_some() {
            return Err(invalid(&format!("duplicate --{key} option")));
        }
    }
    if builtin && program.is_none() {
        return Err(invalid("cv run requires a builtin name"));
    }
    let required = |key: &str| {
        flags
            .get(key)
            .ok_or_else(|| invalid(&format!("missing --{key} option")))
    };
    let actor = required("actor")?
        .to_str()
        .filter(|actor| !actor.trim().is_empty())
        .ok_or_else(|| invalid("actor must be a nonblank UTF-8 string"))?;
    let allow = required("allow")?
        .to_str()
        .ok_or_else(|| invalid("grants must be UTF-8"))?;
    let mut grants = allow
        .split(',')
        .filter(|_| !allow.is_empty())
        .map(|grant| match grant {
            "read" => Ok(VaultGrant::Read),
            "work" => Ok(VaultGrant::Work),
            "policy" => Ok(VaultGrant::Policy),
            _ => Err(invalid("unknown grant in --allow")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    grants.retain(|&grant| program.is_none_or(|program| program.allows(grant)));
    let vault = path::absolute(required("vault")?)
        .map_err(|error| exec_failure("IO_ERROR", error.to_string()))?;
    let worker = flags
        .get("worker")
        .cloned()
        .or_else(|| env::var_os("MONTY_BINARY"))
        .ok_or_else(|| exec_failure("WORKER_ERROR", "set MONTY_BINARY or pass --worker"))?;

    let mut limits = FixtureLimits::default();
    let file_source;
    let source = match program {
        // Each builtin returns several independently bounded callback replies.
        Some(Builtin::WorkerNext) => {
            limits.max_result_bytes = 3 * limits.max_result_bytes + 1024;
            include_str!("execute/worker_next.py")
        }
        Some(Builtin::PlannerInbox) => {
            limits.max_result_bytes = 4 * limits.max_result_bytes + 1024;
            include_str!("execute/planner_inbox.py")
        }
        None => {
            let bytes = read_bounded(required("file")?, limits.max_source_bytes)?;
            file_source =
                String::from_utf8(bytes).map_err(|_| invalid("guest source must be UTF-8"))?;
            &file_source
        }
    };
    // Leave space for whitespace in a formatted JSON file. The runner limits the compact value.
    let mut args = read_bounded(required("args")?, 1024 * 1024)?;
    normalize_integer_zero(&mut args);
    let args: Value = serde_json::from_slice(&args)
        .map_err(|error| invalid(&format!("invalid JSON args: {error}")))?;
    match program {
        Some(Builtin::WorkerNext)
            if args.as_object().is_none_or(|args| {
                args.keys()
                    .any(|key| !matches!(key.as_str(), "capabilities" | "request_id" | "max_bytes"))
            }) =>
        {
            return Err(invalid(
                "worker.next expects an object with capabilities, request_id, and optional max_bytes",
            ));
        }
        Some(Builtin::PlannerInbox)
            if args.as_object().is_none_or(|args| {
                let fields = ["consumer", "processor_version", "filters", "concern_id"];
                args.len() != fields.len() || !fields.iter().all(|key| args.contains_key(*key))
            }) =>
        {
            return Err(invalid(
                "planner.inbox expects an object with consumer, processor_version, filters, and concern_id",
            ));
        }
        _ => {}
    }

    let mut store = VaultStore::open(&vault)
        .map_err(|error| exec_failure(vault_error_code(error.kind()), error.to_string()))?;
    Ok(store
        .execute(
            Path::new(&worker),
            source,
            &args,
            ExecutionOptions {
                actor,
                grants: &grants,
                limits,
                fault: None,
            },
        )
        .await)
}

fn normalize_integer_zero(json: &mut [u8]) {
    // serde_json represents bare -0 as a float. Keep it an integer and preserve
    // byte offsets for parse errors. Decimal and exponent forms stay floats.
    let mut in_string = false;
    let mut escaped = false;
    for index in 0..json.len() {
        match json[index] {
            _ if escaped => escaped = false,
            b'\\' if in_string => escaped = true,
            b'"' => in_string = !in_string,
            b'-' if !in_string
                && json.get(index + 1) == Some(&b'0')
                && (index == 0
                    || matches!(
                        json[index - 1],
                        b' ' | b'\t' | b'\r' | b'\n' | b':' | b'[' | b','
                    ))
                && json.get(index + 2).is_none_or(|byte| {
                    matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | b']' | b'}' | b',')
                }) =>
            {
                json[index] = b' ';
            }
            _ => {}
        }
    }
}

fn read_bounded(file: &OsStr, max_bytes: usize) -> Result<Vec<u8>, ExecutionFailure> {
    let file = Path::new(file);
    let read = || -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        File::open(file)?
            .take((max_bytes + 1) as u64)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let bytes =
        read().map_err(|error| exec_failure("IO_ERROR", format!("{}: {error}", file.display())))?;
    if bytes.len() > max_bytes {
        return Err(exec_failure(
            "BUDGET_EXCEEDED",
            format!("{} exceeds its byte budget", file.display()),
        ));
    }
    Ok(bytes)
}

fn exec_failure(code: &str, message: impl Into<String>) -> ExecutionFailure {
    ExecutionFailure {
        status: ExecutionFailureStatus::Failed,
        code: code.into(),
        message: message.into(),
    }
}

fn usage() -> ExitCode {
    eprintln!(
        "Usage: cv probe /absolute/path/to/monty\n       cv init --vault DIR\n       cv info --vault DIR\n       cv exec --vault DIR --actor ACTOR --allow GRANTS --file FILE --args JSON_FILE [--worker /absolute/path]\n       cv run --vault DIR --actor ACTOR --allow read,work worker.next --args JSON_FILE [--worker /absolute/path]\n       cv run --vault DIR --actor ACTOR --allow read planner.inbox --args JSON_FILE [--worker /absolute/path]"
    );
    ExitCode::FAILURE
}
