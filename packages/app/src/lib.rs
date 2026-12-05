//! Public API for app.

use std::ffi::OsString;
use std::process::ExitCode;

mod internal;

/// Runs a CLI invocation with arguments following the executable name.
pub fn run(args: impl IntoIterator<Item = OsString>) -> ExitCode {
    internal::run(args.into_iter())
}
