use std::{collections::BTreeMap, env, ffi::OsStr, path::Path, process::ExitCode};

use context_vault::{VaultErrorKind, VaultStore};
use serde_json::json;

const ROUNDTRIP: &str = include_str!("../../../../handoff/runtime/scripts/roundtrip.py");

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
            let code = match error.kind() {
                VaultErrorKind::NotInitialized => "NOT_INITIALIZED",
                VaultErrorKind::UnrelatedDatabase => "UNRELATED_DATABASE",
                VaultErrorKind::UnsupportedSchema => "UNSUPPORTED_SCHEMA",
                VaultErrorKind::Busy => "BUSY",
                _ => "OTHER",
            };
            eprintln!(
                "{}",
                json!({ "error": { "code": code, "message": error.to_string() } })
            );
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!(
        "Usage: cv probe /absolute/path/to/monty\n       cv init --vault DIR\n       cv info --vault DIR"
    );
    ExitCode::FAILURE
}
