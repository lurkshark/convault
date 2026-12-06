use std::{
    ffi::OsString,
    fs,
    path::{Component, Path},
    process::ExitCode,
};

use context_vault::{ExecutionFailure, FixtureLimits, VaultStore};
use serde_json::{Value, json};

use super::{
    exec_failure, flag_value, grant_named, parse_flags, read_args, read_bounded, vault_error_code,
};

pub(super) fn run(command: &str, argv: impl Iterator<Item = OsString>) -> ExitCode {
    match transfer(command, argv) {
        Ok(reply) if reply["ok"] == true => {
            println!("{reply}");
            ExitCode::SUCCESS
        }
        Ok(reply) => {
            eprintln!("{reply}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!(
                "{}",
                json!({"ok":false, "error":{"code":error.code,"message":error.message}})
            );
            ExitCode::FAILURE
        }
    }
}

fn transfer(
    command: &str,
    argv: impl Iterator<Item = OsString>,
) -> Result<Value, ExecutionFailure> {
    let options: &[_] = if command == "export" {
        &["--vault", "--actor", "--allow", "--args", "--output"]
    } else {
        &[
            "--vault",
            "--actor",
            "--allow",
            "--args",
            "--root",
            "--file",
            "--operation",
        ]
    };
    let flags = parse_flags(argv, options)?;
    let required = |name| flag_value(&flags, name);
    let actor = required("--actor")?
        .to_str()
        .ok_or_else(|| invalid("actor must be UTF-8"))?;
    let allow = required("--allow")?
        .to_str()
        .ok_or_else(|| invalid("grants must be UTF-8"))?;
    let grants = allow
        .split(',')
        .filter(|_| !allow.is_empty())
        .map(|value| grant_named(value).ok_or_else(|| invalid("unknown capability")))
        .collect::<Result<Vec<_>, _>>()?;
    let args = read_args(required("--args")?)?;
    let mut store = VaultStore::open(Path::new(required("--vault")?))
        .map_err(|error| exec_failure(vault_error_code(error.kind()), error.to_string()))?;
    if command == "export" {
        let manifest =
            store.export_knowledge(&args, Path::new(required("--output")?), actor, &grants)?;
        return Ok(json!({"ok":true,"value":manifest}));
    }

    let mode = required("--operation")?
        .to_str()
        .ok_or_else(|| invalid("expected an ingest operation"))?;
    let fields = args
        .as_object()
        .ok_or_else(|| invalid("ingestion arguments must be an object"))?;
    let mut args = fields.clone();
    if ["kind", "body", "code", "state", "work_key"]
        .iter()
        .any(|key| args.contains_key(*key))
    {
        return Err(invalid(
            "ingestion supplies kind or text and uses the local creation defaults",
        ));
    }
    let (operation, key, max_bytes) = match mode {
        "observation" | "assessment" | "source" | "concern" => {
            args.insert("kind".into(), json!(mode));
            ("create_item", "body", 256 * 1024)
        }
        "guidance" => ("revise_guidance", "body", 32 * 1024),
        "script" => (
            "save_script",
            "code",
            FixtureLimits::default().max_source_bytes,
        ),
        _ => return Err(invalid("unknown ingest operation")),
    };

    let root = Path::new(required("--root")?);
    let relative = Path::new(required("--file")?);
    let bytes = read_input(root, relative, max_bytes)?;
    let text = String::from_utf8(bytes).map_err(|_| invalid("selected content must be UTF-8"))?;
    args.insert(key.into(), json!(text));
    store.dispatch(operation, &Value::Object(args), actor, &grants)
}

fn read_input(root: &Path, relative: &Path, max_bytes: usize) -> Result<Vec<u8>, ExecutionFailure> {
    if relative.as_os_str().is_empty()
        || !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(invalid(
            "ingest --file must be relative and may not contain traversal",
        ));
    }
    let root = root.canonicalize().map_err(io_error)?;
    let path = root.join(relative).canonicalize().map_err(io_error)?;
    if !path.starts_with(&root) || !fs::metadata(&path).map_err(io_error)?.is_file() {
        return Err(invalid(
            "ingestion accepts only a regular file inside the selected root",
        ));
    }
    read_bounded(path.as_os_str(), max_bytes)
}

fn invalid(message: &str) -> ExecutionFailure {
    exec_failure("VALIDATION_ERROR", message)
}

fn io_error(error: std::io::Error) -> ExecutionFailure {
    exec_failure("IO_ERROR", error.to_string())
}
