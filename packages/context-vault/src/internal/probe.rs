use std::{
    collections::BTreeMap,
    env,
    ffi::{OsStr, OsString},
    fs::File,
    io::Read,
    path::{self, Path},
    process::{self, ExitCode},
    time::{SystemTime, UNIX_EPOCH},
};

use context_vault::{
    ExecutionFailure, ExecutionFailureStatus, ExecutionOptions, ExecutionReport, FixtureLimits,
    VaultErrorKind, VaultGrant, VaultStore,
};
use serde_json::{Value, json};

#[path = "execute/script_schema.rs"]
mod script_schema;

#[path = "probe/admin.rs"]
mod admin;
#[path = "probe/brief_args.rs"]
mod brief_args;
#[path = "probe/delivery.rs"]
mod delivery;
#[path = "probe/transfer.rs"]
mod transfer;

const ROUNDTRIP: &str = include_str!("../../../../handoff/runtime/scripts/roundtrip.py");

#[tokio::main(flavor = "current_thread")]
pub(super) async fn run() -> ExitCode {
    let mut argv = env::args_os().skip(1);
    match argv.next().as_deref().and_then(OsStr::to_str) {
        Some("doctor") => delivery::doctor(argv).await,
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
        Some(command @ ("backup" | "restore")) => admin::run(command, argv),
        Some(command @ ("export" | "ingest")) => transfer::run(command, argv),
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

async fn exec(argv: impl Iterator<Item = OsString>, named: bool) -> ExitCode {
    let mut resolved = None;
    let report = match execute(argv, named, &mut resolved).await {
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
    if let Some((alias, revision)) = resolved {
        output["alias"] = json!(alias);
        output["revision"] = json!(revision);
    }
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
    named: bool,
    resolved: &mut Option<(String, i64)>,
) -> Result<ExecutionReport, ExecutionFailure> {
    let invalid = |message: &str| exec_failure("VALIDATION_ERROR", message);
    let mut flags = BTreeMap::new();
    let mut alias = None;
    while let Some(flag) = argv.next() {
        let key = match flag.to_str() {
            Some("--vault") => "vault",
            Some("--actor") => "actor",
            Some("--allow") => "allow",
            Some("--file") if !named => "file",
            Some("--revision") if named => "revision",
            Some("--args") => "args",
            Some("--worker") => "worker",
            Some(name) if named && alias.is_none() && !name.starts_with('-') => {
                alias = Some(name.to_owned());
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
    if named && alias.is_none() {
        return Err(invalid("cv run requires a script alias"));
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
        .map(|grant| grant_named(grant).ok_or_else(|| invalid("unknown grant in --allow")))
        .collect::<Result<Vec<_>, _>>()?;
    let vault = path::absolute(required("vault")?)
        .map_err(|error| exec_failure("IO_ERROR", error.to_string()))?;
    let open_store = || {
        VaultStore::open(&vault)
            .map_err(|error| exec_failure(vault_error_code(error.kind()), error.to_string()))
    };

    let mut limits = FixtureLimits::default();
    let args_file = || required("args").and_then(|file| read_args(file));
    let worker_path = || {
        delivery::worker_path(flags.get("worker")).map_err(|mut error| {
            // Keep the execution envelope's startup code stable. Doctor
            // exposes the finer distinction for installation diagnostics.
            error.code = "WORKER_ERROR".into();
            error
        })
    };

    let (mut store, worker, source, args) = if let Some(alias) = alias {
        let revision = flags
            .get("revision")
            .map(|value| {
                value
                    .to_str()
                    .and_then(|value| value.parse::<i64>().ok())
                    .filter(|revision| *revision > 0)
                    .ok_or_else(|| invalid("--revision must be a positive integer"))
            })
            .transpose()?;
        let mut store = open_store()?;
        let definition = resolve_script(&mut store, actor, &alias, revision)?;
        let resolved_revision = definition["revision"].as_i64().expect("script revision");
        *resolved = Some((alias.clone(), resolved_revision));
        let ceiling = definition["max_capabilities"]
            .as_array()
            .expect("script capability ceiling");
        grants.retain(|grant| {
            ceiling
                .iter()
                .any(|name| name.as_str().and_then(grant_named).as_ref() == Some(grant))
        });

        let args = args_file()?;
        if !script_schema::validate(&definition["args_schema"], Some(&args)) {
            return Err(invalid("bound args do not match the saved script schema"));
        }
        validate_builtin_args(&alias, resolved_revision, &args)?;
        // Builtins combine several independently bounded callback replies.
        match alias.as_str() {
            "worker.next" => limits.max_result_bytes = 3 * limits.max_result_bytes + 1024,
            "planner.inbox" => limits.max_result_bytes = 4 * limits.max_result_bytes + 1024,
            _ => {}
        }
        let source = definition["code"]
            .as_str()
            .expect("script source")
            .to_owned();
        (store, worker_path()?, source, args)
    } else {
        let worker = worker_path()?;
        let bytes = read_bounded(required("file")?, limits.max_source_bytes)?;
        let source = String::from_utf8(bytes).map_err(|_| invalid("guest source must be UTF-8"))?;
        let args = args_file()?;
        (open_store()?, worker, source, args)
    };

    Ok(store
        .execute(
            Path::new(&worker),
            &source,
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

fn grant_named(name: &str) -> Option<VaultGrant> {
    match name {
        "read" => Some(VaultGrant::Read),
        "work" => Some(VaultGrant::Work),
        "policy" => Some(VaultGrant::Policy),
        _ => None,
    }
}

fn resolve_script(
    store: &mut VaultStore,
    actor: &str,
    alias: &str,
    revision: Option<i64>,
) -> Result<Value, ExecutionFailure> {
    // This host lookup selects the program. Guest callbacks use the caller's
    // grants intersected with the resolved ceiling.
    let mut reply = store.dispatch(
        "read_script",
        &json!({"alias": alias, "revision": revision}),
        actor,
        &[VaultGrant::Read],
    )?;
    if reply["ok"] == true {
        Ok(reply["value"].take())
    } else {
        let error = &reply["error"];
        Err(exec_failure(
            error["code"].as_str().expect("domain error code"),
            error["message"].as_str().expect("domain error message"),
        ))
    }
}

fn read_args(file: &OsStr) -> Result<Value, ExecutionFailure> {
    // Leave space for whitespace in a formatted JSON file. The runner limits the compact value.
    let mut args = read_bounded(file, 1024 * 1024)?;
    normalize_integer_zero(&mut args);
    serde_json::from_slice(&args)
        .map_err(|error| exec_failure("VALIDATION_ERROR", format!("invalid JSON args: {error}")))
}

fn validate_builtin_args(alias: &str, revision: i64, args: &Value) -> Result<(), ExecutionFailure> {
    let message = match alias {
        "coordinator.brief" => {
            return brief_args::validate(args)
                .map_err(|message| exec_failure("VALIDATION_ERROR", message));
        }
        "worker.next"
            if args.as_object().is_none_or(|args| {
                args.keys().any(|key| match key.as_str() {
                    "capabilities" | "request_id" | "max_bytes" => false,
                    "task_ref" => revision < 2,
                    _ => true,
                })
            }) =>
        {
            if revision == 1 {
                "worker.next expects an object with capabilities, request_id, and optional max_bytes"
            } else {
                "worker.next expects an object with capabilities, request_id, and optional max_bytes and task_ref"
            }
        }
        "planner.inbox"
            if args.as_object().is_none_or(|args| {
                let fields = ["consumer", "processor_version", "filters", "concern_id"];
                args.len() != fields.len() || !fields.iter().all(|key| args.contains_key(*key))
            }) =>
        {
            "planner.inbox expects an object with consumer, processor_version, filters, and concern_id"
        }
        _ => return Ok(()),
    };
    Err(exec_failure("VALIDATION_ERROR", message))
}

fn parse_flags<'a>(
    mut argv: impl Iterator<Item = OsString>,
    allowed: &'a [&'a str],
) -> Result<BTreeMap<&'a str, OsString>, ExecutionFailure> {
    let mut flags = BTreeMap::new();
    while let Some(flag) = argv.next() {
        let key = allowed
            .iter()
            .copied()
            .find(|key| flag == *key)
            .ok_or_else(|| exec_failure("VALIDATION_ERROR", "unexpected command option"))?;
        let value = argv
            .next()
            .ok_or_else(|| exec_failure("VALIDATION_ERROR", format!("missing value for {key}")))?;
        if flags.insert(key, value).is_some() {
            return Err(exec_failure(
                "VALIDATION_ERROR",
                format!("duplicate {key} option"),
            ));
        }
    }
    Ok(flags)
}

fn flag_value<'a>(
    flags: &'a BTreeMap<&str, OsString>,
    name: &str,
) -> Result<&'a OsStr, ExecutionFailure> {
    flags
        .get(name)
        .map(OsString::as_os_str)
        .ok_or_else(|| exec_failure("VALIDATION_ERROR", format!("missing {name} option")))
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
    let input = File::open(file)
        .map_err(|error| exec_failure("IO_ERROR", format!("{}: {error}", file.display())))?;
    read_bounded_from(input, file, max_bytes)
}

fn read_bounded_from(
    input: impl Read,
    path: &Path,
    max_bytes: usize,
) -> Result<Vec<u8>, ExecutionFailure> {
    let mut bytes = Vec::new();
    input
        .take((max_bytes + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| exec_failure("IO_ERROR", format!("{}: {error}", path.display())))?;
    if bytes.len() > max_bytes {
        return Err(exec_failure(
            "BUDGET_EXCEEDED",
            format!("{} exceeds its byte budget", path.display()),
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
        "Usage: cv doctor [--worker /absolute/path]\n       cv backup --vault DIR --output FILE\n       cv restore --vault NEW_DIR --from FILE\n       cv export --vault DIR --actor ACTOR --allow read --args JSON --output NEW_DIR\n       cv ingest --vault DIR --actor ACTOR --allow GRANTS --root DIR --file RELATIVE --operation MODE --args JSON\n       cv probe /absolute/path/to/monty\n       cv init --vault DIR\n       cv info --vault DIR\n       cv exec --vault DIR --actor ACTOR --allow GRANTS --file FILE --args JSON_FILE [--worker /absolute/path]\n       cv run ALIAS --vault DIR --actor ACTOR --allow GRANTS --args JSON_FILE [--revision REVISION] [--worker /absolute/path]"
    );
    ExitCode::FAILURE
}
