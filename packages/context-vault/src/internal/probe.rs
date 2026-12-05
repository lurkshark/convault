use std::{collections::BTreeMap, env, path::Path, process::ExitCode};

const ROUNDTRIP: &str = include_str!("../../../../handoff/runtime/scripts/roundtrip.py");

#[tokio::main(flavor = "current_thread")]
pub(super) async fn run() -> ExitCode {
    let mut argv = env::args_os().skip(1);
    let (Some(command), Some(worker), None) = (argv.next(), argv.next(), argv.next()) else {
        return usage();
    };
    if command != "probe" {
        return usage();
    }

    let args = BTreeMap::from([(
        "body".into(),
        "## Evidence\nA synthetic observation.\n".into(),
    )]);
    match context_vault::run_fixture(Path::new(&worker), ROUNDTRIP, &args, true).await {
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

fn usage() -> ExitCode {
    eprintln!("Usage: cv probe /absolute/path/to/monty");
    ExitCode::FAILURE
}
