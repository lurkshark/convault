use std::{ffi::OsString, path::Path, process::ExitCode};

use context_vault::{ExecutionFailure, VaultStore};
use serde_json::json;

use super::{exec_failure, flag_value, parse_flags, vault_error_code};

pub(super) fn run(command: &str, argv: impl Iterator<Item = OsString>) -> ExitCode {
    match execute(command, argv) {
        Ok(()) => {
            println!("{}", json!({"ok":true}));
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

fn execute(command: &str, argv: impl Iterator<Item = OsString>) -> Result<(), ExecutionFailure> {
    let option = if command == "backup" {
        "--output"
    } else {
        "--from"
    };
    let allowed = ["--vault", option];
    let flags = parse_flags(argv, &allowed)?;
    let vault = Path::new(flag_value(&flags, "--vault")?);
    let path = Path::new(flag_value(&flags, option)?);
    let result = if command == "backup" {
        VaultStore::open(vault).and_then(|store| store.backup(path))
    } else {
        VaultStore::restore(vault, path).map(|_| ())
    };
    result.map_err(|error| exec_failure(vault_error_code(error.kind()), error.to_string()))
}
