use std::ffi::OsString;
use std::process::ExitCode;

pub(super) fn run(_args: impl Iterator<Item = OsString>) -> ExitCode {
    eprintln!("context-vault CLI is unimplemented");
    ExitCode::FAILURE
}
