#[path = "../internal/probe.rs"]
mod probe;

fn main() -> std::process::ExitCode {
    probe::run()
}
