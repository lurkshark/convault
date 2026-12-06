use std::{
    ffi::OsString,
    path::{Component, Path},
    process::ExitCode,
};

use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use context_vault::{ExecutionFailure, FixtureLimits, VaultStore};
use serde_json::{Value, json};

use super::{
    exec_failure, flag_value, grant_named, normalize_integer_zero, parse_flags, read_bounded,
    read_bounded_from, vault_error_code,
};

#[path = "unique_json.rs"]
mod unique_json;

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
    let mut input = read_bounded(required("--args")?, 1024 * 1024)?;
    normalize_integer_zero(&mut input);
    let args = unique_json::from_slice(&input).map_err(|error| {
        exec_failure(
            "VALIDATION_ERROR",
            format!("invalid transfer JSON args: {error}"),
        )
    })?;
    let vault = Path::new(required("--vault")?);
    let open_store = || {
        VaultStore::open(vault)
            .map_err(|error| exec_failure(vault_error_code(error.kind()), error.to_string()))
    };
    if command == "export" {
        let manifest = open_store()?.export_knowledge(
            &args,
            Path::new(required("--output")?),
            actor,
            &grants,
        )?;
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
    open_store()?.dispatch(operation, &Value::Object(args), actor, &grants)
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
    let directory = Dir::open_ambient_dir(root, ambient_authority()).map_err(io_error)?;
    // Resolve the display path for compatibility with absolute links whose
    // targets are already inside the root. Open the resulting relative path
    // through the directory handle so changes on disk cannot escape it.
    let root = root.canonicalize().map_err(io_error)?;
    let path = root.join(relative).canonicalize().map_err(io_error)?;
    let local = path
        .strip_prefix(&root)
        .map_err(|_| invalid("ingestion accepts only a regular file inside the selected root"))?;
    let regular = || invalid("ingestion accepts only a regular file inside the selected root");
    if local.as_os_str().is_empty() || !directory.metadata(local).map_err(io_error)?.is_file() {
        return Err(regular());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        // A regular input can be replaced by a FIFO before opening. Do not
        // wait on it. Check the opened object before reading any bytes.
        options.custom_flags(libc::O_NONBLOCK);
    }
    let input = directory.open_with(local, &options).map_err(io_error)?;
    if !input.metadata().map_err(io_error)?.is_file() {
        return Err(regular());
    }
    read_bounded_from(input, &path, max_bytes)
}

fn invalid(message: &str) -> ExecutionFailure {
    exec_failure("VALIDATION_ERROR", message)
}

fn io_error(error: std::io::Error) -> ExecutionFailure {
    exec_failure("IO_ERROR", error.to_string())
}
